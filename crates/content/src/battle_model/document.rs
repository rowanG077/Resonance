//! Named battle bodies and their context-specific motion banks.
use super::*;
use crate::{
    diagnostics::Diagnostics,
    library::Snapshot,
    media::Reader,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use anyhow::{Context, Result, ensure};

pub mod enemy;
pub mod trails;
pub use trails::{TrailDefinition, TrailStyle};
#[cfg(test)]
mod tests;

#[symphonia_script::asset(sparse, strict)]
pub struct Model {
    pub attachment_nodes: BTreeMap<u8, String>,
    /// Layers with their own motion clock and rig; all others use the first layer.
    pub independent_layers: BTreeSet<u16>,
    #[required]
    pub layers: Vec<crate::model_preview::PreviewPart>,
}

impl TryFrom<ModelPart> for Model {
    type Error = anyhow::Error;
    fn try_from(model: ModelPart) -> Result<Self> {
        Ok(Self {
            attachment_nodes: model.rig.attachment_names()?,
            independent_layers: model.layer_skeletons.into_keys().collect(),
            layers: model.layers,
        })
    }
}

impl Model {
    pub fn prepare(mut self, mut read: impl Reader) -> Result<ModelPart> {
        for layer in &mut self.layers {
            prepare_part(layer, &mut read)?;
        }
        self.assemble(read)
    }

    /// Assemble only the rigs needed by these prepared layers. Geometry, rest
    /// transforms and attachment sampling have one editable owner: the GLB.
    fn assemble(self, mut read: impl Reader) -> Result<ModelPart> {
        ensure!(!self.layers.is_empty(), "empty battle model");
        let primary = &self.layers[0].scene;
        ensure!(
            !self.independent_layers.contains(&primary.resource),
            "primary layer cannot be independent"
        );
        let rig = Rig::from_glb(&read.read(&primary.mesh)?, &self.attachment_nodes)?;
        let mut layer_skeletons = BTreeMap::new();
        for resource in self.independent_layers {
            let mut matching = self
                .layers
                .iter()
                .filter(|layer| layer.scene.resource == resource);
            let layer = matching.next().context("independent layer is absent")?;
            ensure!(matching.next().is_none(), "independent layer is ambiguous");
            layer_skeletons.insert(
                resource,
                Skeleton::from_glb(&read.read(&layer.scene.mesh)?)?,
            );
        }
        Ok(ModelPart {
            rig,
            layer_skeletons,
            layers: self.layers,
        })
    }
}

#[symphonia_script::asset(sparse(trails, uv_animation), strict)]
#[serde(bound(deserialize = "M: Deserialize<'de>, T: Deserialize<'de>"))]
pub struct WeaponDefinition<M = Model, T = TrailDefinition> {
    pub parts: BTreeMap<u8, M>,
    pub trails: BTreeMap<u8, T>,
    pub uv_animation: BTreeMap<u8, AttachmentAnimation>,
}

pub type EquipmentKey = crate::resources::Key<WeaponDefinition>;

impl crate::resources::Resource for WeaponDefinition {
    const FAMILY: &'static str = "equipment_model";
    const ROOT: &'static str = "meshes/equipment";
    const ENTRY: &'static str = "equipment.jsonc";
}

/// Capture the actual selected model. Item emptiness and physical equipment kind
/// belong to the caller's declared Item metadata, not to this model resource.
pub fn capture_equipment(
    snapshot: &mut Snapshot,
    key: &EquipmentKey,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Weapon> {
    ensure!(!cancelled(), "equipment preparation cancelled");
    let definition = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    let weapon = read_weapon(definition, diagnostics, snapshot.reader(cancelled))
        .with_context(|| path.clone())?;
    ModelLoader::new(snapshot, diagnostics, cancelled).textures(
        &path,
        weapon.parts.values(),
        "equipment",
    )?;
    Ok(weapon)
}

/// A model load has one capture and one diagnostic policy. The mesh is
/// mandatory except for optional previews. Recover texture and motion failures
/// separately, keeping clip declarations for runtime admission diagnostics.
pub(crate) struct ModelLoader<'a> {
    snapshot: &'a mut Snapshot,
    diagnostics: &'a Diagnostics,
    cancelled: &'a dyn Fn() -> bool,
}

impl<'a> ModelLoader<'a> {
    pub(crate) fn new(
        snapshot: &'a mut Snapshot,
        diagnostics: &'a Diagnostics,
        cancelled: &'a dyn Fn() -> bool,
    ) -> Self {
        Self {
            snapshot,
            diagnostics,
            cancelled,
        }
    }
    /// Effect banks, equipment, and scene weapons share traversal order.
    pub(crate) fn textures<'m>(
        &mut self,
        path: &str,
        models: impl Iterator<Item = &'m ModelPart>,
        scope: &str,
    ) -> Result<()> {
        let textures = models
            .flat_map(|model| &model.layers)
            .flat_map(|layer| &layer.scene.textures);
        self.images(path, textures, scope)?;
        ensure!(!(self.cancelled)(), "{scope} preparation cancelled");
        Ok(())
    }

    fn images<'m>(
        &mut self,
        path: &str,
        textures: impl IntoIterator<Item = &'m String>,
        scope: &str,
    ) -> Result<()> {
        for texture in textures {
            ensure!(!(self.cancelled)(), "{scope} preparation cancelled");
            self.diagnostics
                .attempt(path, self.snapshot.read(texture, ASSET_LIMIT))?;
        }
        Ok(())
    }

    pub(crate) fn scene(&mut self, path: &str, part: &mut crate::ScenePart) -> Result<()> {
        self.mesh(path, part)?;
        self.assets(path, part)
    }
    fn mesh(&mut self, path: &str, part: &mut crate::ScenePart) -> Result<()> {
        ensure!(!(self.cancelled)(), "battle model preparation cancelled");
        let mesh = self
            .snapshot
            .read(&part.mesh, ASSET_LIMIT)
            .with_context(|| format!("{path} mesh {}", part.mesh))?;
        part.prepare_bones(&mesh).with_context(|| path.to_owned())
    }
    fn assets(&mut self, path: &str, part: &mut crate::ScenePart) -> Result<()> {
        let cancelled = self.cancelled;
        part.validate_textures(self.snapshot.reader(&cancelled))
            .and_then(|_| part.validate(|_| true))
            .with_context(|| path.to_owned())?;
        self.images(path, &part.textures, "battle model")?;
        let mut slots = BTreeSet::new();
        let mut sources = crate::MotionSources::new();
        let mut motions = Vec::with_capacity(part.clips.len());
        for clip in &part.clips {
            requirements! {
                "duplicate battle motion slot in {path}" =>
                    slots.insert((clip.animation_resource, clip.resource_slot));
                "battle motion preparation cancelled" => !cancelled();
            }
            let bound = clip
                .capture(self.snapshot.reader(&cancelled))
                .and_then(|input| clip.bind_captured(input, &part.bone_names, &mut sources));
            motions.push(self.diagnostics.attempt(&clip.motion, bound)?);
        }
        part.retain_motions(motions);
        ensure!(!cancelled(), "battle model preparation cancelled");
        Ok(())
    }

    fn parts(&mut self, path: &str, parts: &mut [crate::ScenePart]) -> Result<()> {
        parts.iter_mut().try_for_each(|part| self.scene(path, part))
    }
}

/// A scene-owned temporary weapon uses the same editable model bindings as an
/// equipment weapon, without inventing an equipment item ID.
pub fn read_weapon(
    definition: WeaponDefinition,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<Weapon> {
    let parts = definition
        .parts
        .into_iter()
        .map(|(slot, model)| Ok((slot, model.prepare(&mut read)?)))
        .collect::<Result<_>>()?;
    let trails = trails::prepare_trails(definition.trails, &parts, diagnostics, |path| {
        read.read(path)
    })?;
    Ok(Weapon {
        parts,
        trails,
        uv_animation: definition.uv_animation,
    })
}

/// Derive timing from current clips; runtime admission checks indexed rig and
/// attachment compatibility. Image payload errors remain independently optional.
pub fn prepare_part(
    part: &mut crate::model_preview::PreviewPart,
    mut read: impl Reader,
) -> Result<()> {
    part.prepare_mesh(&mut read)?;
    part.scene.prepare_motions(read, "decode battle motion")?;
    part.scene.validate(|_| true)?;
    part.selected_clip()?;
    Ok(())
}

#[symphonia_script::asset(sparse(null_motions), omit_none, strict)]
#[serde(bound(deserialize = "B: Deserialize<'de> + Default, W: Deserialize<'de>"))]
pub struct PartyDefinition<B = BTreeMap<u8, String>, W = crate::field::document::ModelKey> {
    #[serde(default, rename = "attachment_nodes")]
    pub body: B,
    pub parts: Vec<crate::ScenePart>,
    pub null_motions: BTreeSet<u16>,
    pub wings: Option<W>,
    pub weapon_prop: Option<WeaponProp>,
    pub victory: crate::battle_victory::document::Selection,
}

/// Costume-owned visual replacement selected at encounter entry. Combat
/// attributes and inventory continue to use the equipped item.
#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct WeaponProp<I = EquipmentKey> {
    pub equipment: I,
    pub minimum_game_clears: u8,
    pub one_in: std::num::NonZeroU16,
}

pub type PartyKey = crate::resources::Key<PartyDefinition>;

impl crate::resources::Resource for PartyDefinition {
    const FAMILY: &'static str = "party_model";
    const ROOT: &'static str = "battle/party";
    const ENTRY: &'static str = "party.jsonc";

    fn validate(&self) -> Result<()> {
        if let Some(prop) = &self.weapon_prop {
            requirements!("invalid costume weapon prop clear count" =>
                prop.minimum_game_clears <= 100
            );
        }
        ensure!(
            !self.parts.is_empty(),
            "party model needs at least one GLB part"
        );
        for part in &self.parts {
            crate::library::validate_path(&part.mesh)?;
        }
        Ok(())
    }
}

pub fn capture_party(
    snapshot: &mut Snapshot,
    key: &PartyKey,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Party> {
    ensure!(!cancelled(), "party preparation cancelled");
    let path = key.entry_path();
    let definition = snapshot.capture_resource(key)?;
    crate::library::validate_path(&definition.victory.file)?;
    ensure!(
        !definition.victory.costume.is_empty(),
        "empty victory costume in {path}"
    );
    let mut parts = definition.parts;
    ensure!(!parts.is_empty(), "party has no model parts in {path}");
    let mut loader = ModelLoader::new(snapshot, diagnostics, cancelled);
    loader.parts(&path, &mut parts)?;
    let body = Rig::from_glb(
        &loader.snapshot.read(&parts[0].mesh, ASSET_LIMIT)?,
        &definition.body,
    )
    .with_context(|| path.clone())?;
    requirements!("party motion is both empty and populated in {path}" =>
        parts
            .iter()
            .flat_map(|part| &part.clips)
            .all(|clip| !definition.null_motions.contains(&clip.resource_slot))
    );
    let wings = if let Some(key) = &definition.wings {
        let path = key.entry_path();
        let result = (|| {
            ensure!(!cancelled(), "party model preparation cancelled");
            let mut parts = loader.snapshot.capture_resource(key)?.parts;
            ensure!(!parts.is_empty(), "invalid party model in {path}");
            loader.parts(&path, &mut parts)?;
            ensure!(parts.len() == 1, "party wings need one model in {path}");
            Ok(parts.remove(0))
        })();
        ensure!(!cancelled(), "party preparation cancelled");
        diagnostics.attempt(&path, result)?
    } else {
        None
    };
    ensure!(!cancelled(), "party preparation cancelled");
    Ok(Party {
        victory: definition.victory,
        body,
        parts,
        wings,
        null_motions: definition.null_motions,
        weapon_prop: definition.weapon_prop,
    })
}
