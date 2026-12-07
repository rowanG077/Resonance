//! Enemy model references keep native component slots and explicit shared bodies.
use super::*;
use crate::model_preview::ModelPreview;

/// Resolving the model key and named joints changes the bindings, never the
/// inventory of independently animated components, carried models or trails.
#[symphonia_script::asset(sparse, strict)]
#[serde(bound(
    deserialize = "B: Deserialize<'de> + Default, P: Deserialize<'de>, M: Deserialize<'de>, T: Deserialize<'de>"
))]
pub struct Definition<
    B = BTreeMap<u8, String>,
    P = crate::model_preview::Key,
    M = Model,
    T = TrailDefinition,
> {
    #[serde(default, rename = "attachment_nodes")]
    pub body: B,
    #[serde(rename = "model")]
    pub preview: P,
    /// An independent body component sharing the actor's action clock.
    pub secondary_body: Option<Secondary<M>>,
    /// Formation-selected vertical atlas rows on the primary body.
    pub body_variant: Option<crate::AtlasChannel>,
    pub attached_models: Vec<AttachedModel>,
    pub attachments: BTreeMap<u8, M>,
    pub uv_animation: BTreeMap<u8, AttachmentAnimation>,
    /// Encounter overrides for carried slot zero.
    pub weapon_variants: BTreeMap<u8, Variant<M, T>>,
    pub trails: BTreeMap<u8, T>,
}

#[symphonia_script::asset(strict)]
pub struct Secondary<M = Model> {
    pub model_slot: u8,
    pub motion_offset: u16,
    pub model: M,
}

#[symphonia_script::asset(omit_none, strict)]
#[serde(bound(deserialize = "M: Deserialize<'de>, T: Deserialize<'de>"))]
pub struct Variant<M = Model, T = TrailDefinition> {
    pub model: M,
    pub trail: Option<T>,
    pub animation: Option<AttachmentAnimation>,
}

pub type Captured = Definition<Rig, ModelPreview, ModelPart, Trail>;

pub fn capture(
    snapshot: &mut Snapshot,
    path: &str,
    definition: Definition,
    null_motions: &BTreeSet<u16>,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Captured>> {
    ensure!(!cancelled(), "enemy model preparation cancelled");
    let mut preview: ModelPreview = snapshot.capture_resource(&definition.preview)?;
    let model_path = definition.preview.entry_path();
    let mut loader = ModelLoader::new(snapshot, diagnostics, cancelled);
    for part in &mut preview.parts {
        // A failed preview mesh can be omitted. Once decoded, the declared
        // rig and its attachment nodes must agree with the actual model.
        let mesh = diagnostics.preload(&model_path, cancelled, || {
            loader.mesh(&model_path, &mut part.scene)
        })?;
        if mesh.is_none() {
            return Ok(None);
        }
        loader.assets(&model_path, &mut part.scene)?;
    }
    preview.validate()?;
    let primary = &preview.parts[0].scene;
    let body = Rig::from_glb(
        &snapshot.read(&primary.mesh, ASSET_LIMIT)?,
        &definition.body,
    )
    .with_context(|| path.to_owned())?;
    requirements!("enemy motion is both empty and populated in {path}" =>
        primary
            .clips
            .iter()
            .all(|clip| !null_motions.contains(&clip.resource_slot))
    );
    for binding in &definition.attached_models {
        binding.transform.validate()?;
        if let AttachmentPlacement::Bone(bone) = binding.placement {
            ensure!(
                usize::from(bone) < body.skeleton.bones.len(),
                "invalid attached-model bone in {path}"
            );
        }
    }
    let model = |mut document: Model, snapshot: &mut Snapshot| -> Result<ModelPart> {
        ensure!(!cancelled(), "enemy model preparation cancelled");
        let mut loader = ModelLoader::new(snapshot, diagnostics, cancelled);
        for layer in &mut document.layers {
            loader.scene(path, &mut layer.scene)?;
            layer.selected_clip()?;
        }
        let model = document
            .assemble(snapshot.reader(cancelled))
            .with_context(|| path.to_owned())?;
        for layer in &model.layers {
            let skeleton = model
                .layer_skeletons
                .get(&layer.scene.resource)
                .unwrap_or(&model.rig.skeleton);
            ensure!(
                layer.scene.matches_skeleton(skeleton),
                "enemy component rig differs from model in {path}"
            );
        }
        Ok(model)
    };
    let secondary_body = definition
        .secondary_body
        .map(|secondary| -> Result<_> {
            requirements!("empty secondary motion offset in {path}" =>
                secondary.motion_offset != 0
            );
            Ok(SecondaryBody {
                model_slot: secondary.model_slot,
                motion_offset: secondary.motion_offset,
                model: model(secondary.model, snapshot)?,
            })
        })
        .transpose()?;
    let attachments = definition
        .attachments
        .into_iter()
        .map(|(slot, document)| Ok((slot, model(document, snapshot)?)))
        .collect::<Result<_>>()?;
    let mut weapon_variants = BTreeMap::new();
    for (slot, variant) in definition.weapon_variants {
        let model = model(variant.model, snapshot)?;
        let trail = variant
            .trail
            .map(|definition| {
                diagnostics.attempt(
                    "battle weapon trail",
                    definition.prepare(&model.rig.skeleton, |path| snapshot.read(path, JSON_LIMIT)),
                )
            })
            .transpose()?
            .flatten();
        weapon_variants.insert(
            slot,
            WeaponVariant {
                model,
                trail,
                animation: variant.animation,
            },
        );
    }
    let trails = trails::prepare_trails(definition.trails, &attachments, diagnostics, |path| {
        snapshot.read(path, JSON_LIMIT)
    })?;
    ensure!(!cancelled(), "enemy model preparation cancelled");
    Ok(Some(Captured {
        preview,
        body,
        secondary_body,
        body_variant: definition.body_variant,
        attached_models: definition.attached_models,
        attachments,
        uv_animation: definition.uv_animation,
        weapon_variants,
        trails,
    }))
}
