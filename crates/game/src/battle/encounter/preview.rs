//! Detached menu poses. An optional arte adds just that action's animation
//! and feedback to the equipped model. Nothing here owns the live encounter.
mod action;
mod opponent;
mod playback;

use super::{
    Common, CommonEquipment, ModelAccessory, RenderEffect, RenderModel,
    common::BodyInputs,
    preparation::{COLETTE_WING_CENTER_RISE, CostumeDetails, Handles, PartyArt},
};
use crate::battle::{
    model::{self, MotionRole},
    party::Character,
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, ActorId, Collider, Control, EquipmentAttributes, ModelFrame, ModelSample, ModelSampler,
    ParticleFrame, Playback, ResourceId, Side, TechniqueTarget, WeaponFrame,
};
use resonance_content::battle_effect::document::{COMMON, TECHNIQUES};
use resonance_content::{
    ANIMATION_HZ, animation::FRAME_HZ, appearance, arte, battle_audio, battle_enemy,
    battle_model::Attachment, characters, costumes, items, library::Library, prepared::Files,
};
use resonance_events::{EventRuntime, SavedProgress, party::Party};
use std::sync::Arc;
use symphonia_constants::{ColetteAngelStage, EquipmentSlot};

/// The actual equipped costume and items, excluding temporary battle forms,
/// random costume props and unrelated saved progress.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Appearance {
    pub who: characters::Key,
    pub costume: costumes::Key,
    pub weapon: Option<items::Key>,
    pub shield: Option<items::Key>,
    role: Option<Character>,
    details: CostumeDetails,
    eyes: Option<u8>,
    winged: bool,
}

#[derive(Clone, Copy)]
pub enum Story<'a> {
    Checkpoint(&'a SavedProgress),
    Live(&'a EventRuntime),
}

impl Appearance {
    pub fn new(library: &Library, progress: &SavedProgress, who: &characters::Key) -> Result<Self> {
        Self::from_party(
            library,
            &progress.party,
            who,
            Some(Story::Checkpoint(progress)),
        )
    }

    /// An editor can have newer equipment than the suspended field checkpoint.
    pub fn from_party(
        library: &Library,
        party: &Party,
        who: &characters::Key,
        story: Option<Story<'_>>,
    ) -> Result<Self> {
        let member = party
            .member(who)
            .with_context(|| format!("unknown menu member {who}"))?;
        let role = library.catalogue()?.get(who)?.native_role;
        let empty = Default::default();
        let (flags, angel_progress) = match story {
            Some(Story::Checkpoint(save)) => (
                &save.event_flags,
                *save
                    .script_globals
                    .get(usize::from(appearance::ANGEL_PROGRESS / 4))
                    .context("missing angel progress")?,
            ),
            Some(Story::Live(events)) => (
                &events.world.event_flags,
                events
                    .memory()
                    .read(appearance::ANGEL_PROGRESS, symphonia_script::Width::S32)?,
            ),
            None => (&empty, 0),
        };
        Ok(Self {
            who: who.clone(),
            costume: member.costume.clone(),
            weapon: member.equipment[EquipmentSlot::Weapon.index()].clone(),
            shield: member.equipment[EquipmentSlot::Arm.index()].clone(),
            role,
            details: CostumeDetails::new(role, flags),
            eyes: role.and_then(|id| appearance::forced_face(id.into(), angel_progress)),
            winged: role == Some(Character::Colette) && angel_progress > 0,
        })
    }

    /// An editor can demonstrate a later arte before the first seal. Only the
    /// story default needs replacing. Title outfits already own their motions.
    fn for_arte(&self, library: &Library, rule: &arte::Definition) -> Result<Self> {
        let mut actor = self.clone();
        if self.role == Some(Character::Colette) {
            actor.winged |= rule.casting.effects == arte::CastingEffects::Angel
                || rule.learning.minimum_angel_progress > 0;
            let selector = appearance::story_costume(
                Character::Colette.into(),
                ColetteAngelStage::FirstSealReleased.raw() as i32,
                &Default::default(),
            );
            if let Some(outfits) = self.who.bindings::<costumes::Entry>(library)?
                && let Some(angel) = outfits.find(selector.into())
            {
                actor.winged |= self.costume == *angel;
                if actor.winged && outfits.find(0) == Some(&self.costume) {
                    actor.costume = angel.clone();
                }
            }
        }
        Ok(actor)
    }
}

/// Resources and actor IDs are local to one preview. The body is resource zero.
pub struct Prepared {
    pub models: Vec<RenderModel>,
    pub effects: Vec<RenderEffect>,
    pub audio: battle_audio::Selection,
    pub wings: Option<ModelAccessory>,
    pub files: Arc<Files>,
    pub player: Player,
}

/// The performer, an optional opponent, and their shared stage effects.
pub type ArteFrame = (Vec<ModelFrame>, Vec<WeaponFrame>, Vec<ParticleFrame>);

/// Height of the close shot in battle units.
pub const ARTE_HEIGHT: f32 = 365.;

impl Prepared {
    /// Worker entry point. Reuse resident meshes and curves if available, but
    /// allow a menu to open before background equipment preparation completes.
    pub fn load(
        common: &Common,
        appearance: &Appearance,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        Self::prepare(common, appearance, None, None, cancelled)
    }

    pub fn load_arte(
        common: &Common,
        appearance: &Appearance,
        key: &arte::document::Key,
        opponent: Option<&battle_enemy::document::Key>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        Self::prepare(common, appearance, Some(key), opponent, cancelled)
    }

    fn prepare(
        common: &Common,
        appearance: &Appearance,
        arte: Option<&arte::document::Key>,
        opponent: Option<&battle_enemy::document::Key>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        ensure!(!cancelled(), "menu preview cancelled");
        let diagnostics = common.files.diagnostics();
        let library = common
            .files
            .library()
            .context("missing menu preview library")?;
        let rule = arte
            .map(|key| common.rules.techniques.definition(key))
            .transpose()?;
        let opponent = opponent.filter(|_| {
            rule.is_some_and(|rule| rule.capabilities.target == TechniqueTarget::Enemy)
        });
        let performer = rule
            .map(|rule| appearance.for_arte(library, rule))
            .transpose()?;
        let appearance = performer.as_ref().unwrap_or(appearance);
        let mut snapshot = library.snapshot_with(&common.files)?;
        let member = common.rules.party.member(&appearance.who)?;
        let profile = &member.profile.body;
        let cached = common.body(&appearance.who, &appearance.costume);
        let fresh;
        let source = if let Some(body) = &cached {
            common.adopt_body(&mut snapshot, body, cancelled)?;
            &body.source
        } else {
            fresh = BodyInputs::capture(
                &mut snapshot,
                &appearance.who,
                &appearance.costume,
                diagnostics,
                cancelled,
            )?;
            &fresh.source
        };
        let mut equipment = Vec::new();
        for item in [&appearance.weapon, &appearance.shield]
            .into_iter()
            .flatten()
        {
            let attachment = if let Some(equipped) = common.equipment(item) {
                equipped.adopt(&mut snapshot, cancelled)?;
                equipped.attachment.clone()
            } else {
                CommonEquipment::capture_attachment(&mut snapshot, item, diagnostics, cancelled)?
            };
            equipment.push(attachment);
        }
        let opponent = opponent
            .map(|key| opponent::Input::capture(&mut snapshot, key, diagnostics, cancelled))
            .transpose()?;
        let files = Arc::new(Files::from_snapshot(
            snapshot,
            cancelled,
            diagnostics.clone(),
        )?);
        let motions = match &cached {
            Some(body) => body.motions.clone(),
            None => model::motions(
                &files,
                source.parts.first().context("missing party body")?,
                &source.body.skeleton,
            )?,
        };
        let idle = MotionRole::Idle.id();
        ensure!(
            motions.contains_key(&idle),
            "menu member {} has no idle motion",
            appearance.who
        );
        let mut actor = Actor::new(
            Side::Party,
            Control::Auto,
            EquipmentAttributes::new(1, 0, Default::default()),
        );
        actor.body.scale = profile.model_scale;
        actor.body.center_offset = profile.center_offset;
        let collider = member.body_collider;
        actor.body.collider = Some(Collider::standing(collider.radius, collider.height));
        actor.effect_scale = profile.effect_scale;
        let art = PartyArt {
            files: &files,
            source,
            profile,
        };
        let (mut definition, mut body) = art.body(
            motions,
            &actor,
            model::ModelSetup {
                resource: ResourceId(0),
                initial: Playback {
                    clip: idle,
                    frame: 0.,
                    rate: FRAME_HZ / ANIMATION_HZ,
                    repeat: true,
                },
                suppress_root_translation: [false; 3],
            },
        )?;
        appearance.details.apply(&mut body);
        let mut models = vec![body];
        let mut handles = Handles::new(ResourceId(1));
        let binding = Arc::make_mut(&mut definition);
        binding.forced_eye_frame = appearance.eyes;
        for attachment in &equipment {
            let (weapon, shield) = match attachment {
                Attachment::Nonvisual => continue,
                Attachment::Weapon(weapon) => (weapon, false),
                Attachment::Shield(weapon) => (weapon, true),
            };
            // Equipment trails depend on encounter trail emitters.
            let parts = art.equipment(
                member.combat.weapon_attachment,
                weapon,
                shield,
                &mut handles,
                |_, _| Ok(None),
            )?;
            models.extend(parts.models);
            binding.weapons.extend(parts.weapons);
        }
        ensure!(!cancelled(), "menu preview cancelled");
        let wings = if appearance.winged && source.wings.is_some() {
            actor.body.center_offset[1] += COLETTE_WING_CENTER_RISE;
            let (accessory, model) = super::render::wings(
                &files,
                source,
                ActorId::from_index(0)?,
                handles.resource(),
                common.banks.get(COMMON).context("missing wing effects")?,
            )?;
            models.push(model);
            Some(accessory)
        } else {
            None
        };
        let mut effects = Vec::new();
        let (timeline, audio) = if let Some(key) = arte
            && let Some(mut action) = action::prepare(
                common,
                appearance,
                key,
                &art,
                &equipment,
                &mut definition,
                &mut handles,
            )? {
            ensure!(!cancelled(), "menu preview cancelled");
            for bank in action.resources.effects.values() {
                if let Some(source) = &bank.bank {
                    effects.push(super::render::effects(
                        bank.resource,
                        source,
                        &bank.members,
                        action.tints.as_deref().filter(|_| {
                            matches!(source.document.as_deref(), Some(COMMON | TECHNIQUES))
                        }),
                        diagnostics,
                    )?);
                }
            }
            models.append(&mut action.models);
            let target = opponent
                .map(|input| input.prepare(&files, &mut handles, common))
                .transpose()?;
            let target = target.map(|target| {
                models.extend(target.models);
                (target.actor, target.definition)
            });
            actor.equipment.weapon = appearance.weapon.clone();
            let (timeline, audio) = playback::Timeline::new(
                common,
                actor.clone(),
                definition.clone(),
                key,
                action,
                target,
                cancelled,
            )?;
            (Some(Box::new(timeline)), audio)
        } else {
            (None, battle_audio::Selection::default())
        };
        ensure!(!cancelled(), "menu preview cancelled");
        let sampler = ModelSampler::new(definition.clone(), ActorId::from_index(0)?, &actor)?;
        let player = Player {
            actor,
            definition,
            sampler,
            previous: None,
            timeline,
        };
        Ok(Self {
            files,
            models,
            effects,
            audio,
            wings,
            player,
        })
    }
}

/// Each actor retains its own secondary motion and weapon clocks. The stage
/// is Y-up, with the performer facing +Z.
#[derive(Clone)]
pub struct Player {
    actor: Actor,
    definition: Arc<resonance_battle::ModelDefinition>,
    sampler: ModelSampler,
    previous: Option<(u16, u32)>,
    timeline: Option<Box<playback::Timeline>>,
}

impl Player {
    pub fn period(&self) -> Option<u32> {
        Some(self.timeline.as_ref()?.period)
    }

    pub fn battle_frame(&self) -> Option<&resonance_battle::BattleFrame> {
        Some(&self.timeline.as_ref()?.frame)
    }

    /// Offensive spells use a wider battlefield. Return the visible height
    /// and the caster's starting Z so the script can still anchor their feet.
    pub fn spell_framing(&self) -> Option<(f32, f32)> {
        self.timeline.as_ref()?.spell_framing
    }

    /// The equipped outfit may have a different rest pose or idle motion.
    pub fn idle_motion(
        &self,
    ) -> (
        &resonance_content::animation::Skeleton,
        &resonance_content::animation::Motion,
    ) {
        (
            &self.definition.skeleton,
            &self.definition.motions[&MotionRole::Idle.id()],
        )
    }

    pub fn sample_arte(&mut self, tick: u32) -> Result<ArteFrame> {
        self.sample_arte_with(tick, |_| Ok(()))
    }

    /// Visit each new simulation frame in order, even when a draw skips ticks.
    /// Drawing the same tick again does not repeat its feedback.
    pub fn sample_arte_with(
        &mut self,
        tick: u32,
        visit: impl FnMut(&mut resonance_battle::BattleFrame) -> Result<()>,
    ) -> Result<ArteFrame> {
        if let Some(timeline) = &mut self.timeline {
            timeline.sample(tick, visit)
        } else {
            let (body, weapons) = self.sample_idle(false, tick)?;
            Ok((vec![body], weapons, Vec::new()))
        }
    }

    pub fn sample_idle(&mut self, weak: bool, tick: u32) -> Result<(ModelFrame, Vec<WeaponFrame>)> {
        let weak_clip = MotionRole::WeakIdle.id();
        let clip = if weak && self.definition.motions.contains_key(&weak_clip) {
            weak_clip
        } else {
            MotionRole::Idle.id()
        };
        let duration = self.definition.motions[&clip].duration_frames;
        ensure!(
            duration.is_finite() && duration > 0.,
            "invalid menu animation duration"
        );
        let rate = FRAME_HZ / ANIMATION_HZ;
        let frame = (f64::from(tick) * f64::from(rate) % f64::from(duration)) as f32;
        let sample = ModelSample {
            clip,
            frame,
            blend_weight: 1.,
            restart: self.previous.is_none_or(|(last, _)| last != clip),
            rate,
            repeat: true,
            blend_ticks: 0,
        };
        let advance = self.previous.is_none_or(|(_, last)| last != tick);
        let (mut body, weapons) =
            self.sampler
                .sample(&self.actor, sample, advance, &|_, _, local| local)?;
        self.previous = Some((clip, tick));
        body.texture_tick = u64::from(tick);
        Ok((body, weapons))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::{BattleFrame, Cue, WeaponSlot};
    use resonance_content::{
        diagnostics::Diagnostics, library::Mod, preparation, session::SessionData,
    };
    use std::{collections::BTreeSet, path::Path};
    use symphonia_constants::StoryFlag;

    #[test]
    fn costume_identity_tracks_only_visible_story_changes() {
        let flags = BTreeSet::new();
        let hidden = BTreeSet::from([StoryFlag::LloydExsphereUncovered.raw()]);
        let details = |role, flags| CostumeDetails::new(Some(role), flags);
        assert_ne!(
            details(Character::Lloyd, &flags),
            details(Character::Lloyd, &hidden)
        );
        assert_eq!(
            details(Character::Colette, &flags),
            details(Character::Colette, &hidden)
        );
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS with Steam battle actions"]
    fn menu_arte_playback_is_detached_repeatable_and_includes_effects() -> Result<()> {
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
        let library = Library::open_paths(
            Path::new(&root),
            &[mods.join("ghost-wolf"), mods.join("haste")],
        )?;
        let diagnostics = Diagnostics::new(true);
        let mut snapshot = library.snapshot();
        preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        preparation::ui(&mut snapshot, &diagnostics, &|| false)?;
        let common = Common::capture(&mut snapshot, &diagnostics, &|| false)?;
        let data = SessionData::load(&common.files)?;
        let party = Party::new(&data, Default::default())?;
        let original = serde_json::to_value(&party)?;
        let opponent = battle_enemy::document::Key::new("battle/enemies/living-doll-0062")?;
        for member in &party.members {
            let who = &member.character;
            let appearance = Appearance::from_party(&library, &party, who, None)?;
            for key in common.rules.techniques.learned_by(who)? {
                let mut selected =
                    Prepared::load_arte(&common, &appearance, key, Some(&opponent), &|| false)
                        .with_context(|| format!("prepare {who} performing {key}"))?;
                let player = &mut selected.player;
                // The period shown in the menu must match the first replay.
                if let Some(period) = player.period() {
                    let mut heard = battle_audio::Selection::default();
                    let mut visits = 0;
                    let mut visit = |frame: &mut BattleFrame| -> Result<()> {
                        visits += 1;
                        for cue in &frame.cues {
                            if let Cue::Sound { sound, .. }
                            | Cue::GlobalSound { sound, .. }
                            | Cue::Voice { sound, .. } = cue
                            {
                                common.audio.collect(&mut heard, &diagnostics, *sound)?;
                            }
                        }
                        Ok(())
                    };
                    let first = player.sample_arte_with(0, &mut visit)?;
                    player.sample_arte_with(0, &mut visit)?;
                    player
                        .sample_arte_with(period - 1, visit)
                        .with_context(|| format!("play {who} performing {key}"))?;
                    assert_eq!(visits, period, "{key}");
                    assert!(heard.sounds.is_subset(&selected.audio.sounds), "{key}");
                    assert!(heard.streams.is_subset(&selected.audio.streams), "{key}");
                    if key.as_str() == "battle/artes/summon-fire" {
                        assert!(!heard.sounds.is_empty() && !heard.streams.is_empty());
                    }
                    assert_eq!(player.sample_arte(period)?, first, "{key}");
                }
                let (tick, bodies) = match key.as_str() {
                    "battle/artes/demon-fang-lloyd" => (24, 2),
                    "battle/artes/ghost-wolf" => (24, 2),
                    "battle/artes/haste" => (72, 1),
                    "battle/artes/ray-thrust" => {
                        assert!(selected.wings.is_none());
                        (40, 2)
                    }
                    "battle/artes/fire-ball-genis" => (63, 2),
                    "battle/artes/first-aid-raine" => (72, 1),
                    "battle/artes/judgment-colette-and-zelos" | "battle/artes/meteor-storm" => {
                        if appearance.role == Some(Character::Colette) {
                            let wings = selected.wings.as_ref().context("missing angel wings")?;
                            assert!(selected.models.iter().any(|m| m.resource == wings.resource));
                            assert_eq!(player.sample_arte(20)?.0[0].clip, MotionRole::Chant.id());
                        }
                        let (height, z) = player.spell_framing().context("missing battlefield")?;
                        let start = player.sample_arte(0)?.0;
                        assert!(height > ARTE_HEIGHT * 2. && z < 0., "{key}");
                        assert_eq!(start[0].world[3][2], z);
                        assert_eq!(start[1].world[3][2], -z);
                        (180, 2)
                    }
                    "battle/artes/absolute" => (239, 2),
                    "battle/artes/summon-fire" => (176, 2),
                    "battle/artes/sonic-burst" => {
                        // This catalogue entry has no executable battle track.
                        assert!(selected.effects.is_empty());
                        assert_eq!(player.sample_arte(0)?.0[0].clip, MotionRole::Idle.id());
                        continue;
                    }
                    _ => continue,
                };
                let frame = player.sample_arte(tick)?;
                if matches!(
                    key.as_str(),
                    "battle/artes/demon-fang-lloyd" | "battle/artes/first-aid-raine"
                ) {
                    assert!(player.spell_framing().is_none());
                }
                assert_eq!(frame.0.len(), bodies, "{key}");
                if key.as_str() == "battle/artes/demon-fang-lloyd" {
                    let doll = &frame.0[1];
                    assert_eq!(doll.clip, MotionRole::Hurt.id());
                    // The doll's head is a carried attachment.
                    assert!(
                        frame
                            .1
                            .iter()
                            .any(|w| w.owner == doll.actor && w.draw_visible())
                    );
                }
                assert!(!frame.2.is_empty(), "{key}");
                for particle in &frame.2 {
                    assert!(
                        selected
                            .effects
                            .iter()
                            .any(|e| e.resource == particle.resource)
                    );
                    if let Some(model) = &particle.model {
                        assert!(selected.models.iter().any(|m| m.resource == model.resource));
                    }
                }
                assert_eq!(frame, player.sample_arte(tick)?, "{key}");
                player.sample_arte(0)?;
                assert_eq!(frame, player.sample_arte(tick)?, "{key}");
            }
        }
        assert_eq!(original, serde_json::to_value(&party)?);
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS with Steam party models"]
    fn menu_previews_follow_equipment_and_outfits_on_the_menu_clock() -> Result<()> {
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let library = Library::open(
            Path::new(&root),
            &[Mod {
                name: "traveller".into(),
                root: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/traveller"),
            }],
        )?;
        let diagnostics = Diagnostics::new(true);
        let mut snapshot = library.snapshot();
        preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        preparation::ui(&mut snapshot, &diagnostics, &|| false)?;
        let common = Common::capture(&mut snapshot, &diagnostics, &|| false)?;
        let data = SessionData::load(&common.files)?;
        let mut progress = SavedProgress::new(Party::new(&data, Default::default())?);
        let original = serde_json::to_value(&progress)?;
        let load = |appearance: &Appearance| Prepared::load(&common, appearance, &|| false);
        let lloyd = characters::Key::new("characters/lloyd")?;
        let base = Appearance::new(&library, &progress, &lloyd)?;
        assert!(Prepared::load(&common, &base, &|| true).is_err());
        let mut normal = load(&base)?;
        let (body, blades) = normal.player.sample_idle(false, 0)?;
        assert_eq!(body.resource, ResourceId(0));
        assert_eq!(body.frame, 0.);
        assert_eq!(blades.len(), 2);
        let later = normal.player.sample_idle(false, 12)?;
        assert_ne!(later.0.bones.global, body.bones.global);
        assert_ne!(later.1[0].world, blades[0].world);
        assert_eq!(normal.player.sample_idle(false, 12)?, later);
        assert_eq!(normal.player.sample_idle(true, 13)?.0.clip, 26);

        // Cover all reserve members as well as the active formation. Shield,
        // linked string and four-card weapons have distinct attachment rules.
        for member in &progress.party.members {
            let appearance = Appearance::new(&library, &progress, &member.character)?;
            let mut other = load(&appearance)?;
            let (_, weapons) = other.player.sample_idle(false, 20)?;
            assert_eq!(weapons.len() + 1, other.models.len());
            assert!(
                weapons
                    .iter()
                    .all(|w| w.attachment.is_some() && w.draw_visible())
            );
            let slots = weapons
                .iter()
                .filter_map(|w| w.slot)
                .collect::<BTreeSet<_>>();
            match appearance.role {
                Some(Character::Lloyd | Character::Kratos | Character::Zelos) => {
                    assert_eq!(slots, BTreeSet::from([WeaponSlot(0), WeaponSlot(1)]));
                }
                Some(Character::Sheena) => assert_eq!(slots.len(), 4),
                Some(Character::Genis) => assert!(weapons.iter().any(|w| !w.links.is_empty())),
                _ => {}
            }
        }
        assert_eq!(original, serde_json::to_value(&progress)?);

        let index = progress
            .party
            .member_index(&lloyd)
            .map_err(anyhow::Error::msg)?;
        progress.party.members[index].costume = costumes::Key::new("costumes/lloyd/traveller")?;
        let traveller = Appearance::new(&library, &progress, &lloyd)?;
        assert_ne!(base, traveller);
        let alternate = load(&traveller)?;
        let body_mesh = &alternate.models[0].parts[0].scene.mesh;
        assert!(body_mesh.starts_with("battle/party/lloyd/nobleman/"));
        assert_ne!(body_mesh, &normal.models[0].parts[0].scene.mesh);
        assert_eq!(traveller.weapon, base.weapon);

        // A warmed body and a multi-layer equipment preload use the same path.
        let item = items::Key::new("items/material-blade")?;
        common.install_costume(common.prepare_costume(&lloyd, &traveller.costume, &|| false)?);
        common.install_equipment(common.prepare_equipment(&item, &|| false)?);
        progress.party.members[index].equipment[EquipmentSlot::Weapon.index()] = Some(item);
        let equipped = Appearance::new(&library, &progress, &lloyd)?;
        assert_ne!(traveller, equipped);
        let mut updated = load(&equipped)?;
        assert_eq!(&updated.models[0].parts[0].scene.mesh, body_mesh);
        let (_, blades) = updated.player.sample_idle(false, 8)?;
        assert_eq!(blades.len(), 4);
        for blade in blades {
            let mesh = &updated.models[blade.resource.0 as usize].parts[0]
                .scene
                .mesh;
            assert!(mesh.starts_with("meshes/equipment/material-blade/"));
            assert!(updated.files.contains_key(mesh));
        }

        let colette = characters::Key::new("characters/colette")?;
        let before = Appearance::new(&library, &progress, &colette)?;
        assert!(load(&before)?.wings.is_none());
        let stage = usize::from(appearance::ANGEL_PROGRESS / 4);
        progress.script_globals[stage] = ColetteAngelStage::FirstSealReleased.raw() as i32;
        let angel = load(&Appearance::new(&library, &progress, &colette)?)?;
        let wings = angel
            .wings
            .context("missing idle wings after the first seal")?;
        assert!(angel.models.iter().any(|m| m.resource == wings.resource));
        progress.script_globals[stage] = ColetteAngelStage::SoulLost.raw() as i32;
        let after = Appearance::new(&library, &progress, &colette)?;
        assert_ne!(before, after);
        assert_eq!(
            load(&after)?.player.sample_idle(false, 0)?.0.texture_layers[0],
            15
        );
        Ok(())
    }
}
