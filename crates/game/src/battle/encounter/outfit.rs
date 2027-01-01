//! Fit physical party models to the wearer, including detached menu and story poses.
use super::{
    PartyInput, PrepareOptions, RenderModel,
    common::Body,
    preparation::{Artwork, Weapons},
    render,
};
use crate::battle::{self, model, party::Character};
use crate::prelude::*;
use resonance_battle::{Actor, ModelDefinition, Playback, ResourceId, WeaponSlot};
use resonance_content::{battle_model, model_preview::PreviewPart};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CostumeDetails {
    eyes: Option<u8>,
    pub(super) winged: bool,
    hidden: Option<&'static str>,
    frame: u8,
}

impl CostumeDetails {
    pub(super) fn new(role: Option<Character>, flags: &BTreeSet<u16>, progress: i32) -> Self {
        use resonance_content::appearance;
        Self {
            eyes: role.and_then(|id| appearance::forced_face(id.into(), progress)),
            winged: role == Some(Character::Colette) && progress > 0,
            hidden: role.and_then(|id| appearance::hidden_accessory(id.into(), flags)),
            frame: role.map_or(0, |id| appearance::costume_frame(id.into(), flags)),
        }
    }

    fn apply(self, binding: &mut ModelDefinition, body: &mut RenderModel) {
        binding.forced_eye_frame = self.eyes;
        if let Some(name) = self.hidden
            && let Some(node) = body
                .skeleton
                .bones
                .iter()
                .position(|bone| bone.name == name)
        {
            body.suppressed_nodes.insert(node);
        }
        for part in &mut body.parts {
            let Some(texture) = part.scene.appearance.as_ref().and_then(|a| a.costume) else {
                continue;
            };
            render::atlas_offset(part, texture, f32::from(self.frame) / 4.);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fitting {
    Weapon,
    Shield,
    Combination { duplicate: bool },
}

pub(super) fn attachment(
    source: &battle_model::Attachment,
) -> Option<(&battle_model::Weapon, Fitting)> {
    let fitting = if source.shield() {
        Fitting::Shield
    } else {
        Fitting::Weapon
    };
    Some((source.model.as_ref()?, fitting))
}

/// A scripted body gets its motions and expressions from the event.
/// A transformed fighter borrows the form's rig without the wearer's
/// story overrides. Native fighters and menu previews use the same look.
enum Pose<'a> {
    Native(&'a model::Motions, CostumeDetails),
    Form(&'a model::Motions),
    Scripted(CostumeDetails),
}

pub(super) struct PartyArt<'a> {
    pub member: &'a resonance_content::battle_rules::Character,
    pub source: &'a battle_model::Party,
    pose: Pose<'a>,
}

impl<'a> PartyArt<'a> {
    pub(super) fn native(
        member: &'a resonance_content::battle_rules::Character,
        body: &'a Body,
        details: CostumeDetails,
    ) -> Self {
        Self {
            member,
            source: &body.source,
            pose: Pose::Native(&body.motions, details),
        }
    }

    pub(super) fn combat(
        member: &'a resonance_content::battle_rules::Character,
        input: &'a PartyInput,
        options: &PrepareOptions,
        wings_available: bool,
    ) -> Self {
        if input.form().is_some() {
            Self {
                member,
                source: &input.body.source,
                pose: Pose::Form(&input.body.motions),
            }
        } else {
            let mut details =
                CostumeDetails::new(input.role, &options.event_flags, options.colette_state);
            details.winged &= wings_available;
            Self::native(member, &input.body, details)
        }
    }

    pub(super) fn scripted(
        member: &'a resonance_content::battle_rules::Character,
        source: &'a battle_model::Party,
        role: Option<Character>,
        flags: &BTreeSet<u16>,
    ) -> Self {
        Self {
            member,
            source,
            pose: Pose::Scripted(CostumeDetails::new(role, flags, 0)),
        }
    }

    pub(super) fn winged(&self) -> bool {
        matches!(
            self.pose,
            Pose::Native(_, CostumeDetails { winged: true, .. })
        )
    }

    pub(super) fn apply_wings(&self, actor: &mut Actor) -> bool {
        if !self.winged() {
            return false;
        }
        const COLETTE_WING_CENTER_RISE: f32 = 10.;
        actor.body.center_offset[1] += COLETTE_WING_CENTER_RISE;
        true
    }

    pub(super) fn body(
        &self,
        files: &resonance_content::prepared::Files,
        resource: ResourceId,
        initial: Playback,
    ) -> Result<(ModelDefinition, RenderModel)> {
        let source = self.source;
        let profile = &self.member.profile.body;
        let scene = source.parts.first().context("missing party body scene")?;
        let motions = match self.pose {
            Pose::Native(motions, _) | Pose::Form(motions) => Some(motions.clone()),
            Pose::Scripted(_) => None,
        };
        let mut body = model::body(
            files,
            &source.body,
            scene,
            profile,
            motions,
            (resonance_battle::Side::Party, profile.model_scale),
            (resource, initial),
        )?;
        let parts = source
            .parts
            .iter()
            .cloned()
            .map(|scene| PreviewPart {
                scene,
                animation: None,
                attached_to: None,
                additive: false,
                uv_offsets: vec![],
            })
            .collect();
        let mut render = RenderModel::body(resource, &source.body.skeleton, parts, scene, profile)?;
        if let Pose::Native(_, details) | Pose::Scripted(details) = self.pose {
            details.apply(&mut body, &mut render);
        }
        Ok((body, render))
    }

    /// A detached pose carries only the visible items, in the wearer's order.
    /// Combat additionally fits the eligible inventory and registers swaps.
    pub(super) fn wear<'b>(
        &self,
        output: &mut Artwork<'_>,
        binding: &mut ModelDefinition,
        carried: impl IntoIterator<Item = &'b battle_model::Attachment>,
    ) -> Result<()> {
        for (weapon, fitting) in carried.into_iter().filter_map(attachment) {
            binding.weapons.extend(self.fit(output, weapon, fitting)?);
        }
        Ok(())
    }

    /// A preview equips the same parts as a live actor. Only a combat setup
    /// registers trails, which are emitted by the active battle simulation.
    pub(super) fn fit(
        &self,
        output: &mut Artwork<'_>,
        weapon: &battle_model::Weapon,
        fitting: Fitting,
    ) -> Result<Weapons> {
        let shield = fitting == Fitting::Shield;
        let duplicate = fitting == Fitting::Combination { duplicate: true };
        let attachment = battle::weapon::equipment_attachment(
            self.member.combat.weapon_attachment,
            fitting != Fitting::Weapon,
        );
        let mut slots = battle::weapon::slots(attachment, weapon.parts.keys().copied());
        if duplicate {
            weapon
                .parts
                .contains_key(&0)
                .require("missing first combination weapon part")?;
            // Duplicate the primary geometry, retaining separately supplied art metadata.
            if let Some((_, part)) = slots.iter_mut().find(|(slot, _)| *slot == 1) {
                *part = 0;
            } else {
                slots.insert(1, (1, 0));
            }
        }
        let playback = battle::weapon::playback(attachment);
        let mut weapons = Vec::new();
        for (slot, part_index) in slots {
            let slot = slot
                .checked_add(u8::from(shield))
                .context("invalid weapon slot")?;
            let bone = *self
                .source
                .body
                .attachments
                .get(&slot)
                .context("missing weapon attachment")?;
            let part = weapon
                .parts
                .get(&part_index)
                .context("missing equipped weapon part")?;
            let style = *self
                .member
                .profile
                .weapon_styles
                .get(usize::from(slot))
                .context("missing weapon style")?;
            let art = [part_index, if duplicate { slot } else { part_index }];
            let animation = art.iter().find_map(|index| weapon.uv_animation.get(index));
            let files = output.files;
            let layers = output.layers(part, Some(style));
            let definition =
                battle::weapon::prepare(files, part, slot, bone, layers, playback, animation)?;
            if let Some(trail) = art.iter().find_map(|index| weapon.trails.get(index)) {
                output.trail(definition.primary_resource(), trail, true, None)?;
            }
            weapons.push(Arc::new(definition));
        }
        if shield {
            (weapons.len() == 1 && weapons[0].slot == Some(WeaponSlot(1)))
                .require("prepared shield has no attachment")?;
        }
        Ok(weapons)
    }
}
