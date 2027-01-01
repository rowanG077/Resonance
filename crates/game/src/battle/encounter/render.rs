//! Presentation inputs share resource handles with the prepared simulation.
use super::preparation::Artwork;
use crate::prelude::*;
use resonance_battle::{EffectDefinition, ResourceId};
use resonance_content::{
    animation::Skeleton,
    battle_effect::{EffectImage, ParticleBlend, SourceBank, Tints},
    battle_model::{Trail, TrailMaterial, TrailTexture},
    model_preview::PreviewPart,
    texture::Sampler,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderInstances {
    Fixed(usize),
    /// Bone offsets for each visual layer in the particle's sampled pose.
    Particles(Vec<usize>),
}

pub struct RenderModel {
    pub resource: ResourceId,
    pub skeleton: Skeleton,
    pub parts: Vec<PreviewPart>,
    pub instances: RenderInstances,
    pub lit: bool,
    pub texture_channels: Vec<resonance_content::AtlasChannel>,
    pub weapon_style: Option<resonance_content::battle_profile::WeaponStyle>,
    /// Hide only the named mesh, preserving its transform.
    pub suppressed_nodes: BTreeSet<usize>,
    pub target_anchor: Option<TargetAnchor>,
}

impl RenderModel {
    pub(super) fn new(resource: ResourceId, skeleton: &Skeleton, parts: Vec<PreviewPart>) -> Self {
        Self {
            resource,
            skeleton: skeleton.clone(),
            parts,
            instances: RenderInstances::Fixed(1),
            lit: true,
            texture_channels: vec![],
            weapon_style: None,
            suppressed_nodes: BTreeSet::new(),
            target_anchor: None,
        }
    }

    pub(super) fn body(
        resource: ResourceId,
        skeleton: &Skeleton,
        parts: Vec<PreviewPart>,
        primary: &resonance_content::ScenePart,
        profile: &resonance_content::battle_profile::ProfileBody,
    ) -> Result<Self> {
        Ok(Self {
            texture_channels: texture_channels(&profile.expressions, primary)?,
            target_anchor: Some(TargetAnchor::prepare(
                &profile.target_anchor,
                &profile.head_anchor,
                skeleton,
            )?),
            suppressed_nodes: suppressed_body_nodes(skeleton, profile.traits.show_body_attachments),
            ..Self::new(resource, skeleton, parts)
        })
    }
}

#[derive(Clone, Copy)]
pub struct TargetAnchor {
    pub bone: Option<u16>,
    pub offset: [f32; 3],
}

impl TargetAnchor {
    pub(super) fn prepare(
        target: &resonance_content::battle_profile::TargetAnchor,
        head: &resonance_content::battle_profile::HeadAnchor,
        skeleton: &Skeleton,
    ) -> Result<Self> {
        match target.joint(head) {
            Some(anchor) => Ok(Self {
                bone: Some(
                    skeleton
                        .bone(&anchor.bone)
                        .with_context(|| format!("target joint {:?} is missing", anchor.bone))?,
                ),
                offset: anchor.offset,
            }),
            None => Ok(Self {
                bone: None,
                offset: [0.; 3],
            }),
        }
    }
}

/// Persistent attached artwork shares the ordinary sampled-model renderer.
pub struct ModelAccessory {
    pub owner: resonance_battle::ActorId,
    pub resource: ResourceId,
    pub attachment: Option<usize>,
    pub transform: resonance_content::animation::Transform,
    pub skeleton: Skeleton,
    pub motion: Option<resonance_content::animation::Motion>,
    pub style: AccessoryStyle,
    pub visible: bool,
    pub inherit_tint: bool,
    pub depth_write: bool,
}

pub enum AccessoryStyle {
    Colette {
        sparkle_texture: resonance_content::battle_effect::EffectTexture,
    },
    EnemyWings,
    Ordinary,
}

impl AccessoryStyle {
    pub fn is_wing(&self) -> bool {
        match self {
            Self::Colette { .. } | Self::EnemyWings => true,
            Self::Ordinary => false,
        }
    }

    /// Delay in authored frames and opacity, starting with the current pose.
    /// The upload and the pose sampler must agree on every pass.
    pub fn layers(&self) -> &'static [(f32, u8)] {
        if self.is_wing() {
            &[(0., 111), (5., 191), (10., 111)]
        } else {
            &[(0., 255)]
        }
    }
}

impl ModelAccessory {
    pub const SPARKLE_PALETTES: [u8; 5] = [27, 28, 29, 30, 31];

    pub fn sparkle_texture(&self) -> Option<&resonance_content::battle_effect::EffectTexture> {
        match &self.style {
            AccessoryStyle::Colette { sparkle_texture } => Some(sparkle_texture),
            AccessoryStyle::EnemyWings | AccessoryStyle::Ordinary => None,
        }
    }
}

impl Artwork<'_> {
    pub(super) fn wings(
        &mut self,
        source: &resonance_content::battle_model::Party,
        owner: resonance_battle::ActorId,
        common: &SourceBank,
    ) -> Result<ModelAccessory> {
        let sparkle_texture = common
            .art
            .as_ref()
            .and_then(|art| art.textures.get(&0))
            .and_then(|textures| textures.first())
            .context("wing sparkle atlas is not prepared")?
            .clone();
        for palette in ModelAccessory::SPARKLE_PALETTES {
            let page = sparkle_texture.palette_image(0, palette)?;
            let image = &sparkle_texture.images[page];
            (image.size == [512, 512]).require("invalid wing sparkle atlas dimensions")?;
        }
        let scene = source
            .wings
            .as_ref()
            .context("Colette wings are not prepared; refresh party artwork")?;
        let bone = source
            .body
            .skeleton
            .bone(resonance_events::Wings::ATTACHMENT_BONE)
            .context("wing attachment bone is missing")?;
        let [x, y] = resonance_events::Wings::FLIGHT_TILT;
        let binding = resonance_content::battle_model::AttachedModel {
            model_slot: 0,
            motion_slot: Some(resonance_events::animation::slot::IDLE as u8),
            placement: resonance_content::battle_model::AttachmentPlacement::Bone(bone.try_into()?),
            visible: true,
            additive: true,
            inherit_tint: false,
            wing_layers: true,
            transform: resonance_content::animation::Transform {
                rotation: resonance_content::animation::euler_rotation([x as f32, y as f32, 0.]),
                ..Default::default()
            },
        };
        self.accessory(
            &[PreviewPart {
                scene: scene.clone(),
                animation: None,
                attached_to: None,
                additive: true,
                uv_offsets: vec![],
            }],
            &source.body.skeleton,
            owner,
            AccessoryStyle::Colette { sparkle_texture },
            &binding,
        )
    }

    pub(super) fn accessory(
        &mut self,
        parts: &[PreviewPart],
        body: &Skeleton,
        owner: resonance_battle::ActorId,
        style: AccessoryStyle,
        binding: &resonance_content::battle_model::AttachedModel,
    ) -> Result<ModelAccessory> {
        let resource = self.resource();
        let files = self.files;
        let scene = &parts.first().context("attached model has no mesh")?.scene;
        let skeleton = scene.skeleton(&files.read(&scene.mesh)?)?;
        scene
            .matches_skeleton(&skeleton)
            .require("attached mesh skeleton differs from its descriptor")?;
        binding.transform.validate()?;
        let motion = binding
            .motion_slot
            .map(|slot| -> Result<_> {
                let clip = scene
                    .clips
                    .iter()
                    .find(|clip| {
                        clip.animation_resource.is_none() && clip.resource_slot == u16::from(slot)
                    })
                    .context("attached model motion is missing")?;
                let motion = clip.read_for_skeleton(files, &skeleton)?;
                motion.validate(&skeleton)?;
                (motion.duration_frames > 0.).require("attached model motion has no duration")?;
                Ok(motion)
            })
            .transpose()?;
        (!style.is_wing() || motion.is_some()).require("layered wings require motion")?;
        let attachment = match binding.placement {
            resonance_content::battle_model::AttachmentPlacement::Bone(bone) => {
                (usize::from(bone) < body.bones.len()).require("attached model bone is missing")?;
                Some(usize::from(bone))
            }
            resonance_content::battle_model::AttachmentPlacement::Independent => None,
        };
        let mut model = RenderModel::new(
            resource,
            &skeleton,
            parts.iter().map(sampled_layer).collect(),
        );
        for part in &mut model.parts {
            part.additive = binding.additive;
        }
        model.instances = RenderInstances::Fixed(style.layers().len());
        model.lit = !style.is_wing();
        self.models.push(model);
        Ok(ModelAccessory {
            owner,
            resource,
            attachment,
            transform: binding.transform,
            skeleton,
            motion,
            style,
            visible: binding.visible,
            inherit_tint: binding.inherit_tint,
            depth_write: !binding.additive,
        })
    }
}

/// Select a persistent body-atlas row without replacing textures or expression channels.
pub(super) fn enemy_body_parts(
    parts: &[PreviewPart],
    channel: Option<resonance_content::AtlasChannel>,
    row: u8,
) -> Result<Vec<PreviewPart>> {
    let mut parts = parts
        .iter()
        .filter(|part| part.attached_to.is_none())
        .cloned()
        .collect::<Vec<_>>();
    let Some(channel) = channel else {
        (row == 0).require("enemy has no prepared body atlas variants")?;
        return Ok(parts);
    };
    (row < channel.frames).require("enemy body atlas row exceeds its frame count")?;
    let primary = parts
        .first_mut()
        .context("enemy has no primary body artwork")?;
    (channel.texture < primary.scene.textures.len())
        .require("enemy body atlas texture is absent")?;
    atlas_offset(
        primary,
        channel.texture,
        f32::from(row) / f32::from(channel.frames),
    );
    Ok(parts)
}

pub(super) fn atlas_offset(part: &mut PreviewPart, texture: usize, y: f32) {
    part.uv_offsets.resize(part.scene.materials.len(), [0.; 4]);
    for (offset, material) in part.uv_offsets.iter_mut().zip(&part.scene.materials) {
        for (stage, binding) in [&material.color, &material.multiply]
            .into_iter()
            .enumerate()
        {
            if binding
                .as_ref()
                .is_some_and(|binding| binding.texture == texture)
            {
                offset[stage * 2 + 1] += y;
            }
        }
    }
}

/// The sampled pose already includes attachments and animation.
pub(super) fn sampled_layer(layer: &PreviewPart) -> PreviewPart {
    PreviewPart {
        attached_to: None,
        animation: None,
        ..layer.clone()
    }
}

/// Publish the sampled model and its drawing resources together, or omit this effect.
/// Scene particles suppress body attachments. Thrown equipment animates
/// its layers while common and enemy particles retain their rig unchanged.
#[derive(Clone, Copy)]
pub(super) enum EffectModel {
    Scene,
    Equipment,
    Bank,
}

impl Artwork<'_> {
    pub(super) fn effect_model(
        &mut self,
        part: &resonance_content::battle_model::SharedPart,
        style: EffectModel,
    ) -> Result<Option<resonance_battle::PreparedEffectModel>> {
        let animate_layers = matches!(style, EffectModel::Equipment);
        let resource = self.resource();
        let Some((model, mut render)) =
            effect_model(self.files, part, resource, animate_layers, self.cache)?
        else {
            return Ok(None);
        };
        if matches!(style, EffectModel::Scene) {
            render.suppressed_nodes = suppressed_body_nodes(&part.rig.skeleton, false);
        }
        self.models.push(render);
        Ok(Some(model))
    }
}

pub(super) fn effect_model(
    files: &resonance_content::prepared::Files,
    part: &resonance_content::battle_model::SharedPart,
    resource: ResourceId,
    animate_layers: bool,
    cache: &crate::battle::model::EffectCache,
) -> Result<Option<(resonance_battle::PreparedEffectModel, RenderModel)>> {
    let model = cache.prepare(files, part, resource, animate_layers);
    let prepared = model.map(|model| {
        let mut next_bone = part.rig.skeleton.bones.len();
        let bone_offsets = part
            .layers
            .iter()
            .map(|layer| {
                if let Some(skeleton) = part.layer_skeletons.get(&layer.scene.resource) {
                    let offset = next_bone;
                    next_bone += skeleton.bones.len();
                    offset
                } else {
                    0
                }
            })
            .collect();
        let parts = part.layers.iter().map(sampled_layer).collect();
        let render = RenderModel {
            instances: RenderInstances::Particles(bone_offsets),
            ..RenderModel::new(resource, &part.rig.skeleton, parts)
        };
        (model, render)
    });
    files.diagnostics().attempt("battle effect model", prepared)
}

/// Suppress body attachments unless the profile retains them; keep their transforms available.
pub(super) fn suppressed_body_nodes(
    skeleton: &Skeleton,
    show_attachments: bool,
) -> BTreeSet<usize> {
    if show_attachments {
        return BTreeSet::new();
    }
    skeleton
        .bones
        .iter()
        .enumerate()
        .filter_map(|(index, bone)| {
            let prefix = bone.name.as_bytes().get(..2).unwrap_or_default();
            (prefix.eq_ignore_ascii_case(b"kk") || prefix.eq_ignore_ascii_case(b"pa"))
                .then_some(index)
        })
        .collect()
}

/// Resolve explicit profile selections against the selected costume's facial roles.
pub(super) fn texture_channels(
    channels: &[resonance_content::battle_profile::Expression],
    primary: &resonance_content::ScenePart,
) -> Result<Vec<resonance_content::AtlasChannel>> {
    channels
        .iter()
        .map(|channel| {
            Ok(resonance_content::AtlasChannel {
                texture: channel.texture.resolve(primary)?,
                frames: channel.frames,
            })
        })
        .collect()
}

/// Material overrides reachable through one selected particle.
#[derive(Default)]
pub struct EffectVariants {
    pub palettes: BTreeSet<[u8; 2]>,
    pub blends: BTreeSet<ParticleBlend>,
}

pub struct RenderEffect {
    pub resource: ResourceId,
    pub source: Arc<SourceBank>,
    pub members: BTreeMap<u16, EffectVariants>,
}

pub struct RenderTrail {
    /// Primary weapon layer that supplies the live pose.
    pub resource: ResourceId,
    pub bones: Vec<u16>,
    pub material: TrailMaterial,
    /// Base texture, then party highlight and resident element pages in Element order.
    pub textures: Vec<Option<(EffectImage, Sampler)>>,
}

pub(in crate::battle) fn effects<'a>(
    resource: ResourceId,
    source: &Arc<SourceBank>,
    programs: impl IntoIterator<Item = u16>,
    admitted: impl Fn(u16) -> Option<&'a Arc<EffectDefinition>>,
    tints: Option<&Tints>,
    diagnostics: &Diagnostics,
) -> Result<RenderEffect> {
    use resonance_content::battle_effect::{EffectOperation, ValueRange};
    let mut members = BTreeMap::<u16, EffectVariants>::new();
    let choices = |range: Option<ValueRange>, fallback| {
        range.map_or(fallback..=fallback, ValueRange::selectors)
    };
    for member in programs {
        // A program skipped during warm-up may work with different cue or
        // model bindings. Only that path needs to check the source again.
        let program = if let Some(ready) = admitted(member) {
            ready.events()
        } else if let Some(events) =
            diagnostics.attempt("battle effect rendering", source.program(member.into()))?
        {
            events
        } else {
            continue;
        };
        for event in program {
            let EffectOperation::Spawn {
                particle,
                blend,
                palette,
                birth,
            } = &event.operation
            else {
                continue;
            };
            // program() already admitted the referenced template.
            let template = source.actors[usize::from(*particle)].template()?;
            let [color, alpha] = template.state.palettes;
            let variants = members.entry(u16::from(*particle)).or_default();
            if birth.palette.is_some() || birth.alpha_palette.is_some() || palette.is_some() {
                for primary in choices(birth.palette, palette.unwrap_or(color)) {
                    variants
                        .palettes
                        .extend(choices(birth.alpha_palette, alpha).map(|a| [primary, a]));
                }
            }
            if let Some(tints) = tints
                && (template.element_tint || birth.element_tint)
            {
                variants
                    .palettes
                    .extend(tints.elements.all().map(|tint| [tint.palette, alpha]));
            }
            variants.blends.extend(blend);
        }
    }
    // A sound/controller-only member has no particle material dependency.
    if !members.is_empty() {
        diagnostics.attempt(
            "battle effect artwork",
            source.art.as_ref().context("missing battle effect artwork"),
        )?;
    }
    Ok(RenderEffect {
        resource,
        source: Arc::clone(source),
        members,
    })
}

/// Geometry and material form one optional cosmetic resource.
pub(super) fn weapon_trail(
    diagnostics: &Diagnostics,
    resource: ResourceId,
    trail: &Trail,
    party_weapon: bool,
    common: Option<&SourceBank>,
    enemy: Option<&SourceBank>,
) -> Result<Option<RenderTrail>> {
    let prepared = (|| {
        let material = trail.material;
        let textures = if let Some(texture) = material.texture {
            let (bank, slot) = match texture {
                TrailTexture::Common { slot } => (common, slot),
                TrailTexture::Enemy { slot } => (enemy, slot),
            };
            let image = bank
                .context("missing weapon trail effect bank")?
                .art
                .as_ref()
                .and_then(|art| art.textures.get(&slot))
                .and_then(|textures| textures.first())
                .context("missing weapon trail texture")?;
            let mut palettes = vec![material.palette];
            if party_weapon && !material.fixed_variant {
                palettes.push(1);
                if matches!(texture, TrailTexture::Common { slot: 0 }) {
                    palettes.extend(7..=14);
                }
            }
            palettes
                .into_iter()
                .map(|palette| {
                    let page = image.palette_image(0, palette)?;
                    Ok(Some((image.images[page].clone(), image.sampler.clone())))
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            vec![None]
        };
        Ok(Some(RenderTrail {
            resource,
            bones: trail.bones.clone(),
            material,
            textures,
        }))
    })();
    Ok(diagnostics
        .attempt("battle weapon trail", prepared)?
        .flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{
        TextureWrap,
        battle_effect::EffectTexture,
        font::UiTexture,
        texture::{Filter, TextureLod},
    };

    fn texture(name: &str, indexed: bool, pages: usize) -> EffectTexture {
        use resonance_content::battle_effect::Palette;
        EffectTexture {
            palette_sets: vec![if indexed {
                Palette::Choices((0..pages).map(Some).collect())
            } else {
                Palette::Constant(0)
            }],
            images: (0..pages)
                .map(|page| UiTexture {
                    path: format!("{name}-{page}.ktx2"),
                    width: 512,
                    height: 512,
                })
                .map(Into::into)
                .collect(),
            sampler: Sampler {
                wrap: [TextureWrap::Clamp; 2],
                min_filter: Filter::Linear,
                mag_filter: Filter::Linear,
                lod: TextureLod::default(),
            },
        }
    }

    #[test]
    fn enemy_atlas_rows_offset_only_the_primary_body_and_reject_invalid_rows() -> Result<()> {
        use resonance_content::AtlasChannel;
        let part: PreviewPart = serde_json::from_value(serde_json::json!({

                "resource": 0, "mesh": "body.glb", "textures": ["face", "body"],
                "materials": [{
                    "draw_order":0,
                    "color": {"texture": 1, "wrap_u": "repeat", "wrap_v": "repeat", "nearest_min": false, "nearest_mag": false},
                    "multiply": {"texture": 0, "wrap_u": "repeat", "wrap_v": "repeat", "nearest_min": false, "nearest_mag": false},
                    "vertex_color": true, "blend": false, "depth_write": true
                }],
                "translation": [0.,0.,0.], "clips": [], "autoplay": false, "texture_animations": [],
            "animation": null, "attached_to": null, "additive": false,
            "uv_offsets": [[0.125, 0., 0.25, 0.5]]
        }))?;
        let parts = [part.clone(), part];
        let channel = |texture, frames| Some(AtlasChannel { texture, frames });
        let selected = enemy_body_parts(&parts, channel(1, 4), 1)?;
        assert_eq!(selected[0].uv_offsets, [[0.125, 0.25, 0.25, 0.5]]);
        assert_eq!(selected[1].uv_offsets, parts[1].uv_offsets);
        assert_eq!(parts[0].uv_offsets, [[0.125, 0., 0.25, 0.5]]);
        for (texture, frames, row) in [(1, 4, 4), (1, 0, 0), (2, 4, 1)] {
            assert!(
                enemy_body_parts(&parts, channel(texture, frames), row).is_err(),
                "texture {texture}, frames {frames}, row {row}"
            );
        }
        assert!(enemy_body_parts(&parts, None, 1).is_err());
        Ok(())
    }

    #[test]
    fn invalid_effect_models_leave_other_resources_usable() -> Result<()> {
        use resonance_content::prepared::Files;
        let (files, mut part) =
            crate::battle::model::effect_fixture(Files::new(Diagnostics::default()), false)?;
        let cache = Default::default();
        let (model, render) = effect_model(&files, &part, ResourceId(1), false, &cache)?.unwrap();
        assert_eq!(model.resource(), render.resource);
        Arc::make_mut(&mut part).layers[0].scene.bone_names.clear();
        assert!(effect_model(&files, &part, ResourceId(2), false, &cache)?.is_none());
        assert_eq!(files.diagnostics().entries().len(), 1);
        assert!(effect_model(&Files::default(), &part, ResourceId(2), false, &cache).is_err());
        Arc::make_mut(&mut part).layers[0]
            .scene
            .bone_names
            .push("root".into());
        assert!(effect_model(&files, &part, ResourceId(3), false, &cache)?.is_some());
        Ok(())
    }

    #[test]
    fn unavailable_programs_do_not_block_nonvisual_programs() {
        use resonance_content::battle_effect::{EffectOperation, ScheduledEvent};
        let source = Arc::new(SourceBank {
            programs: vec![vec![ScheduledEvent {
                at: 0,
                operation: EffectOperation::Shake {
                    duration: 4,
                    amplitude: 2,
                },
            }]],
            ..SourceBank::default()
        });
        let diagnostics = Diagnostics::default();
        let draw = |d: &Diagnostics| effects(ResourceId(77), &source, [0, 1], |_| None, None, d);
        let prepared = draw(&diagnostics).unwrap();
        observe!("unused effect art";
            prepared.members.is_empty();
            prepared.source.textures().is_empty();
            diagnostics.entries().len() => 1;
            draw(&Diagnostics::new(true)).is_err();
        );
    }

    #[test]
    fn genis_expression_channels_use_eyes_without_animating_the_body_atlas() -> Result<()> {
        use resonance_content::battle_profile::{Expression, ExpressionTexture, FacialTexture};
        let channels: Vec<Expression> = serde_json::from_str(
            r#"[
            {"texture":"eyes","frames":16,"active":4,"rescue":10,"blink":[1,2]},
            {"texture":"mouth","frames":8,"active":6,"rescue":5}
        ]"#,
        )?;
        let mut primary: resonance_content::ScenePart = serde_json::from_value(
            serde_json::json!({
                "resource": 0, "mesh": "body.glb", "textures": ["body", "mouth", "hair", "eyes"],
                "materials": [], "appearance": {"eyes": 3, "mouth": 1, "variant": null, "costume": 1},
                "translation": [0.,0.,0.], "clips": [], "autoplay": false, "texture_animations": []
            }),
        )?;
        let selected = texture_channels(&channels, &primary)?;
        observe!("texture channels";
            selected.iter().map(|c| (c.texture, c.frames)).collect::<Vec<_>>() => [(3, 16), (1, 8)];
            channels[0].texture => ExpressionTexture::Role(FacialTexture::Eyes);
            texture_channels(&[], &primary)?.is_empty();
        );
        // Explicit mod selections are honored, even for the first party channel.
        let mut edited = channels.clone();
        edited[0].texture = ExpressionTexture::Slot(0);
        assert_eq!(texture_channels(&edited, &primary)?[0].texture, 0);
        primary.appearance.as_mut().unwrap().eyes = Some(primary.textures.len());
        assert!(texture_channels(&channels, &primary).is_err());
        primary.appearance = None;
        assert!(texture_channels(&channels, &primary).is_err());
        // An enemy can animate two independently driven slots sharing one image,
        // and another channel can target a slot only present on a later body part.
        primary.textures = vec!["shared.ktx2".into(), "shared.ktx2".into()];
        let enemy: Vec<Expression> = serde_json::from_str(
            r#"[
            {"texture":0,"frames":8}, {"texture":1,"frames":8}, {"texture":2,"frames":4}
        ]"#,
        )?;
        assert_eq!(
            texture_channels(&enemy, &primary)?
                .iter()
                .map(|c| c.texture)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
        Ok(())
    }

    #[test]
    fn body_attachment_suppression_keeps_transforms_and_respects_profile_flag() {
        let mut skeleton = Skeleton::single("root");
        for name in ["kk00", "Kk01", "pa00", "PA_attachment", "at00", "k", "hand"] {
            let mut bone = skeleton.bones[0].clone();
            bone.parent = Some(0);
            bone.name = name.into();
            skeleton.bones_mut().push(bone);
        }
        let before = skeleton.bind_pose().unwrap().global;
        observe!("hidden nodes";
            suppressed_body_nodes(&skeleton, false) => BTreeSet::from([1, 2, 3, 4]);
            suppressed_body_nodes(&skeleton, true).is_empty();
            skeleton.bind_pose().unwrap().global => before;
        );
    }

    #[test]
    fn program_overrides_select_particle_materials_without_tints() {
        use resonance_content::battle_effect::{EffectOperation, ScheduledEvent};
        let mut source = SourceBank::with_textures(BTreeMap::from([(
            0,
            vec![texture("color", true, 64), texture("alpha", true, 32)],
        )]));
        source.actors.push(
            serde_json::from_str(include_str!(
                "../../../../content/tests/fixtures/material-particle.json"
            ))
            .unwrap(),
        );
        // A tint-capable particle still uses its authored palette when the
        // effect is spawned without elemental feedback.
        if let resonance_content::battle_effect::declaration::Declaration::Particle {
            template,
            ..
        } = &mut source.actors[0]
        {
            template.element_tint = true;
        }
        source.programs.push(vec![ScheduledEvent {
            at: 0,
            operation: EffectOperation::Spawn {
                particle: 0,
                blend: Some(ParticleBlend::Alpha),
                palette: Some(26),
                birth: Default::default(),
            },
        }]);
        let source = Arc::new(source);
        let result = effects(
            ResourceId(77),
            &source,
            [0],
            |_| None,
            None,
            &Diagnostics::new(true),
        )
        .unwrap();
        observe!("authored particle material";
            result.members[&0].palettes => BTreeSet::from([[26, 1]]);
            result.members[&0].blends => BTreeSet::from([ParticleBlend::Alpha]);
            result.members.keys().copied().collect::<Vec<_>>() => [0];
            source.actors[0].particle_visual().unwrap().blend => ParticleBlend::Additive;
            source.actors[0].template().unwrap().state.palettes => [9, 1];
        );
    }

    #[test]
    fn weapon_trails_require_a_complete_optional_resource() -> Result<()> {
        let common = SourceBank::with_textures(BTreeMap::from([
            (0, vec![texture("blade", true, 15)]),
            (2, vec![texture("common", true, 2)]),
        ]));
        let mut owner = texture("owner", true, 2);
        owner.images[1].path = "owner/sprites#trail".into();
        owner.images[1].region = Some([16, 8, 128, 256]);
        let enemy = SourceBank::with_textures(BTreeMap::from([(2, vec![owner])]));
        let material = TrailMaterial {
            smooth: false,
            fixed_variant: false,
            texture: Some(TrailTexture::Enemy { slot: 2 }),
            palette: 1,
            additive: true,
            color: [0.5; 3],
            uv: [0, 0, 64, 64],
        };
        let trail = Trail {
            bones: vec![1, 0],
            material,
        };
        let diagnostics = Diagnostics::default();
        let prepare = |diagnostics: &Diagnostics, enemy| {
            weapon_trail(
                diagnostics,
                ResourceId(1),
                &trail,
                false,
                Some(&common),
                enemy,
            )
        };
        let render = prepare(&diagnostics, Some(&enemy))?.unwrap();
        assert_eq!(render.bones, [1, 0]);
        let page = &render.textures[0].as_ref().unwrap().0;
        assert_eq!(page.path, "owner/sprites#trail");
        assert_eq!(page.size, [512, 512]);
        assert_eq!(page.region, Some([16, 8, 128, 256]));
        assert!(prepare(&diagnostics, None)?.is_none());
        assert_eq!(diagnostics.entries().len(), 1);
        assert!(prepare(&Diagnostics::new(true), None).is_err());
        let mut blade = trail;
        blade.material.texture = Some(TrailTexture::Common { slot: 0 });
        blade.material.palette = 0;
        let prepare_blade = |blade: &Trail, bank| {
            weapon_trail(&diagnostics, ResourceId(2), blade, true, Some(bank), None)
        };
        let party = prepare_blade(&blade, &common)?.unwrap();
        let fire = 2 + resonance_battle::Element::Fire as usize;
        assert_eq!(
            party.textures[fire].as_ref().unwrap().0.path,
            "blade-9.ktx2"
        );
        // A fixed material requires only the authored palette, even on a party weapon.
        blade.material.fixed_variant = true;
        let single =
            SourceBank::with_textures(BTreeMap::from([(0, vec![texture("fixed", true, 1)])]));
        let fixed = prepare_blade(&blade, &single)?.unwrap();
        assert_eq!(fixed.textures.len(), 1);
        assert_eq!(fixed.textures[0].as_ref().unwrap().0.path, "fixed-0.ktx2");
        Ok(())
    }
}

#[cfg(test)]
mod profile_anchor_tests {
    use super::*;
    use resonance_content::battle_profile::{HeadAnchor, TargetAnchor as Target, TargetOrigin};

    #[test]
    fn target_joints_follow_shared_head_edits_and_model_names() -> Result<()> {
        let mut skeleton = Skeleton::single("head");
        let mut head = HeadAnchor {
            bone: "head".into(),
            offset: [2., 40., 3.],
        };
        let shared = Target::default();
        let prepared = TargetAnchor::prepare(&shared, &head, &skeleton)?;
        assert_eq!(prepared.bone, Some(0)); // Joint zero is not body-center targeting.
        assert_eq!(prepared.offset, head.offset);
        let mut root = skeleton.bones[0].clone();
        root.name = "root".into();
        skeleton.bones_mut().insert(0, root);
        head.offset[1] += 12.;
        let prepared = TargetAnchor::prepare(&shared, &head, &skeleton)?;
        resonance_content::observe!(prepared.bone => Some(1), prepared.offset => [2., 52., 3.]);
        let independent = Target::Joint(HeadAnchor {
            bone: "root".into(),
            offset: [0.; 3],
        });
        assert_eq!(
            TargetAnchor::prepare(&independent, &head, &skeleton)?.bone,
            Some(0)
        );
        let center = Target::Reference(TargetOrigin::Center);
        assert_eq!(TargetAnchor::prepare(&center, &head, &skeleton)?.bone, None);
        head.bone = "missing".into();
        assert!(TargetAnchor::prepare(&shared, &head, &skeleton).is_err());
        Ok(())
    }

    #[test]
    fn target_documents_distinguish_named_joints_from_center_and_reject_indices() -> Result<()> {
        for text in [
            r#""head""#,
            r#""center""#,
            r#"{"bone":"root","offset":[1.0,2.0,3.0]}"#,
        ] {
            let anchor: Target = serde_json::from_str(text)?;
            assert_eq!(
                serde_json::to_value(anchor)?,
                serde_json::from_str::<serde_json::Value>(text)?
            );
        }
        assert!(serde_json::from_str::<Target>(r#"{"bone":0}"#).is_err());
        assert!(serde_json::from_str::<Target>(r#"{"bone":"head","unused":true}"#).is_err());
        Ok(())
    }
}
