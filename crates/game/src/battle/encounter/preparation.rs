//! Prepare one complete generation without changing the suspended session.
use super::{
    Assets, Prepared, RenderModel,
    assets::{EnemyInput, PartyInput, SceneBanks},
    render,
    resources::{Resources, SharedBank, weapon_bank},
};
use crate::battle::lifecycle::victory_selection::ColetteState;
use crate::battle::model::MotionRole;
use crate::battle::party::{Character, Loadout, Setup};
use crate::battle::{self, EffectResource, command, entry, model};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, Difficulty, ModelDefinition, Playback, Random, ResourceId, Sound, WeaponDefinition,
};
use resonance_battle::{MartialFinisher, MartialTrigger, TechniqueId, WeaponSlot};
use resonance_content::battle_victory::Performances;
use resonance_content::requirements;
use resonance_content::{
    battle_effect::declaration::Declaration, battle_model, battle_profile,
    model_preview::PreviewPart,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::BattleCue;
use symphonia_constants::EquipmentSlot;
use symphonia_constants::TechniqueEffect;

const HAMMER_MODEL: u8 = 1;
pub(super) const COLETTE_WING_CENTER_RISE: f32 = 10.;

fn prepare_conversation<A>(
    conversation: &resonance_content::battle_enemy::HealthConversation<CharacterKey, A>,
    sources: &[model::ModelSource],
    owner: usize,
    mut voice: impl FnMut(&model::ModelSource, Option<&A>) -> Result<Option<Sound>>,
) -> Result<Option<resonance_battle::EnemyConversation>> {
    requirements!("invalid enemy conversation branch or speaker" =>
        conversation.hp_percent <= 100,
        conversation.branches.iter().all(|branch| {
            !branch.lines.is_empty()
                && branch.lines.iter().all(|line| {
                    line.speaker
                        .as_ref()
                        .is_none_or(|speaker| branch.party.contains(speaker))
                })
        })
    );
    let party_speaker = |character: &CharacterKey| {
        sources
            .iter()
            .position(|source| matches!(source, model::ModelSource::Party(key) if key == character))
    };
    let Some(branch) = conversation.branches.iter().find(|branch| {
        branch
            .party
            .iter()
            .all(|character| party_speaker(character).is_some())
    }) else {
        return Ok(None);
    };
    let mut lines = Vec::with_capacity(branch.lines.len());
    for line in &branch.lines {
        let speaker = match &line.speaker {
            Some(key) => party_speaker(key).context("conversation speaker is missing")?,
            None => owner,
        };
        lines.push(resonance_battle::EnemyConversationLine {
            speaker: ActorId::from_index(speaker)?,
            sound: voice(&sources[speaker], line.voice.sound.as_ref())?,
            ticks: line.voice.ticks,
        });
    }
    Ok(Some(resonance_battle::EnemyConversation {
        actor: ActorId::from_index(owner)?,
        hp_percent: conversation.hp_percent,
        timing: conversation.timing,
        lines,
    }))
}

/// Source state observed when the field asks to enter battle. The independent
/// battle seed is captured once; preparation may be retried without new draws.
#[derive(Default)]
pub struct PrepareOptions {
    pub event_flags: BTreeSet<u16>,
    pub hunting_symbol: Option<resonance_events::battle::HuntingSymbol>,
    /// Field events determine when the party unlocks the Devil's Arms.
    pub devils_arms_unlocked: bool,
    pub random_seed: u64,
    pub field: Option<resonance_content::field::document::Key>,
    pub world_music: i32,
    pub story: i32,
    /// Colette's angel progression starts at zero. She gains wings at the first seal.
    pub colette_state: i32,
    pub victory_story_flags: [bool; 2],
    pub overlimit_boost: bool,
}

/// Prepare the selected program and its child effects for the standalone viewer.
pub fn preview_effect(
    files: &resonance_content::prepared::Files,
    source: &Arc<resonance_content::battle_effect::SourceBank>,
    member: u16,
) -> Result<(
    resonance_battle::EffectBank,
    super::RenderEffect,
    Vec<RenderModel>,
)> {
    let cache = model::EffectCache::default();
    let mut art = Artwork::new(files, &cache, ResourceId(0));
    let bank = art.scene_bank(source)?;
    let resource = bank.resource;
    let mut requests = battle::ActionResources::default();
    requests.effect_member(&bank, member)?;
    let request = &requests.effects[&resource];
    battle::effect_program::validate_owner(request, None)
        .context("prepare effect origins for preview without a fighter")?;
    let members = &request.members;
    let render = render::effects(resource, source, members, None, files.diagnostics())?;
    for &member in render.members.keys() {
        if let Declaration::Particle { template, .. } = &source.actors[usize::from(member)] {
            ensure!(
                template.state.effect_group.is_none(),
                "particle {member} uses effect_group and requires a fighter model"
            );
        }
    }
    let effects = resonance_battle::EffectLibrary::default().prepare(
        source,
        resource,
        members,
        bank.models,
        &mut |_| Ok(None),
        files.diagnostics(),
    )?;
    Ok((effects, render, art.models))
}

/// Body, attachment and material bindings shared by combat and detached previews.
pub(super) struct PartyArt<'a> {
    pub attachment: battle_profile::WeaponAttachment,
    pub profile: &'a battle_profile::ProfileBody,
    pub source: &'a battle_model::Party,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CostumeDetails {
    hidden: Option<&'static str>,
    frame: u8,
}

impl CostumeDetails {
    pub(super) fn new(role: Option<Character>, flags: &BTreeSet<u16>) -> Self {
        use resonance_content::appearance;
        Self {
            hidden: role.and_then(|id| appearance::hidden_accessory(id.into(), flags)),
            frame: role.map_or(0, |id| appearance::costume_frame(id.into(), flags)),
        }
    }

    pub(super) fn apply(self, body: &mut RenderModel) {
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

impl Assets {
    fn arte_handle(&self, key: &resonance_content::arte::document::Key) -> Result<u16> {
        Ok(u16::try_from(
            self.rules.techniques.entries().resolve(key)?,
        )?)
    }
    fn artwork(&self, first: ResourceId) -> Artwork<'_> {
        Artwork {
            encounter: Some(self),
            ..Artwork::new(&self.files, &self.effect_models, first)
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
    use battle_model::Attachment::*;
    match source {
        Nonvisual => None,
        Weapon(weapon) => Some((weapon, Fitting::Weapon)),
        Shield(weapon) => Some((weapon, Fitting::Shield)),
    }
}

impl PartyArt<'_> {
    pub(super) fn body(
        &self,
        files: &resonance_content::prepared::Files,
        motions: model::Motions,
        actor: &resonance_battle::Actor,
        setup: model::ModelSetup,
    ) -> Result<(ModelDefinition, RenderModel)> {
        let source = self.source;
        let profile = self.profile;
        let resource = setup.resource;
        let scene = source.parts.first().context("missing party body scene")?;
        let body = model::body(files, &source.body, scene, profile, motions, actor, setup)?;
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
        let render = RenderModel::body(resource, &source.body.skeleton, parts, scene, profile)?;
        Ok((body, render))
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
        let attachment =
            battle::weapon::equipment_attachment(self.attachment, fitting != Fitting::Weapon);
        let mut slots = battle::weapon::slots(attachment, weapon.parts.keys().copied());
        if duplicate {
            ensure!(
                weapon.parts.contains_key(&0),
                "missing first combination weapon part"
            );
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
            requirements!("prepared shield has no attachment" =>
                weapons.len() == 1, weapons[0].slot == Some(WeaponSlot(1))
            );
        }
        Ok(weapons)
    }
}

/// One party slot carries the same profile, loadout and actions through every binding.
struct Fighter<'a> {
    id: ActorId,
    assets: &'a Assets,
    input: &'a PartyInput,
    member: &'a resonance_events::party::Member,
    settings: &'a resonance_content::battle_rules::Character,
    /// Primary slots throughout swaps, props and temporary skill loadouts.
    primary: Vec<(ResourceId, &'a battle_model::Weapon)>,
    skills: battle::martial::SkillWeapons,
    temporary: BTreeMap<(SceneKey, bool), Weapons>,
    techniques: BTreeMap<u16, battle::ActionKey>,
}

impl<'a> Fighter<'a> {
    fn rig(&self) -> PartyArt<'a> {
        PartyArt {
            profile: &self.settings.profile.body,
            source: &self.input.source,
            attachment: self.settings.combat.weapon_attachment,
        }
    }

    fn equip(
        &mut self,
        output: &mut Artwork<'_>,
        weapon: &'a battle_model::Weapon,
        fitting: Fitting,
    ) -> Result<Weapons> {
        let weapons = self.rig().fit(output, weapon, fitting)?;
        if !self.input.weapon_models.is_empty()
            && let Some(part) = weapons.iter().find(|w| w.slot == Some(WeaponSlot(0)))
        {
            self.primary.push((part.primary_resource(), weapon));
        }
        Ok(weapons)
    }
}

enum Owner<'a> {
    Party(Fighter<'a>),
    /// One reserve can supply several independently equipped spawns.
    Enemy {
        input: &'a EnemyInput,
        variant: usize,
        weapon_groups: Vec<Weapons>,
    },
}

struct ActorRow<'a> {
    id: ActorId,
    owner: Owner<'a>,
    actor: Actor,
    profile: &'a battle_profile::ProfileBody,
    strategy: resonance_battle::TargetPolicy,
    model: Option<Arc<ModelDefinition>>,
    setup: resonance_battle::ActorSetup,
}

impl ActorRow<'_> {
    fn source(&self) -> model::ModelSource {
        match &self.owner {
            Owner::Party(fighter) => model::ModelSource::Party(fighter.input.character.clone()),
            Owner::Enemy { input, .. } => model::ModelSource::Enemy(input.slot),
        }
    }

    fn prepare_control(&mut self, difficulty: Difficulty) -> Result<()> {
        let profile = self.profile;
        let setup = &mut self.setup;
        setup.size = profile.size;
        setup.overlimit_gain = profile.overlimit_gain;
        setup.wait_for_defeat_animation = profile.traits.wait_for_defeat_animation;
        setup.knockout_expression = profile.knockout_expression();
        setup.stationary_defeat = profile.death_motion == 0 && !profile.traits.retain_defeated_body;
        setup.decision = Some(resonance_battle::DecisionDefinition {
            idle_ticks: u32::from(profile.idle_ticks),
            idle_variation: u32::from(profile.idle_variation),
        });
        let enemy = match &self.owner {
            Owner::Party(fighter) => {
                setup.battle_form = fighter.input.form_unison.is_some();
                false
            }
            Owner::Enemy { .. } => true,
        };
        if let Some(model) = self.model.as_deref() {
            let motion = model::common_motion(Some(model), MotionRole::Revival);
            ensure!(enemy || motion.is_some(), "missing party revival motion");
            if let Some(motion) = motion {
                let pose = resonance_battle::AttackPose {
                    clip: motion,
                    start: 0.,
                    end: None,
                    repeat: false,
                    rate: 0.5,
                    blend: 4,
                };
                let duration = model.motions[&motion.clip].duration_frames / pose.rate;
                // Retain the final pose through completion, then initialize idle next visit.
                let ticks = duration.floor() as u32 + u32::from(pose.blend) + 2;
                setup.revival = Some((pose, ticks));
            }
        }
        setup.contact_recovery = !enemy || profile.traits.enemy_contact_recovery;
        setup.recovery_return = Some(resonance_battle::RecoveryReturnDefinition {
            speed: if enemy {
                profile.walk_speed
            } else {
                profile.run_speed
            },
            run_speed: profile.run_speed,
            turn_ticks: profile.turn_ticks,
            disabled: enemy && difficulty != Difficulty::Normal,
        });
        Ok(())
    }
    fn prepare_feedback(
        &mut self,
        source: &model::ModelSource,
        resources: &mut Resources<'_>,
    ) -> Result<()> {
        let voices = resources.voices;
        let sound = &mut *resources.sound;
        let feedback = &mut resources.feedback;
        let profile = self.profile;
        let setup = &mut self.setup;
        let model = self.model.as_deref();
        let motion = |role| model::common_motion(model, role);
        let mut controls = battle::feedback::ActorFeedback::from_voices(voices, source, sound)?;
        let lines = voices.available_voices(source)?;
        if matches!(source, model::ModelSource::Party(_)) {
            controls.acquisition_motion = motion(MotionRole::Acquisition);
        } else {
            setup.enemy_victory_voice =
                voices.line(lines.and_then(|v| v.enemy_victory.as_ref()), &mut *sound)?;
            if !profile.traits.suppress_victory_motion && !profile.traits.body_motion_disabled {
                setup.enemy_victory_motion =
                    motion(MotionRole::EnemyVictory).or_else(|| motion(MotionRole::Taunt));
            }
        }
        requirements!("invalid Over Limit effect scale" =>
            profile.overlimit_scale.is_finite(), profile.overlimit_scale >= 0.
        );
        if let Some(model) = model {
            let bone = model
                .skeleton
                .bone(&profile.overlimit_bone)
                .with_context(|| {
                    format!("Over Limit joint {:?} is missing", profile.overlimit_bone)
                })?;
            controls.overlimit = Some(battle::feedback::OverLimitFeedback {
                bone: bone
                    .try_into()
                    .context("Over Limit effect bone exceeds u8")?,
                scale: profile.overlimit_scale,
            });
        }
        if !profile.traits.body_motion_disabled {
            controls.rescue_motion = motion(MotionRole::Hurt);
        }
        if !profile.expressions.is_empty() {
            controls.rescue_expression = Some(profile.expression_frames(|e| e.rescue));
        }
        if setup.contact_recovery {
            controls.breakfall = Some(battle::feedback::BreakfallFeedback {
                voice: voices.line(lines.and_then(|v| v.contact_recovery.as_ref()), &mut *sound)?,
                sound: sound(Sound::from(BattleCue::Backstep))?,
            });
        }
        feedback.actors.push(controls);
        Ok(())
    }
}

mod actions;
mod banks;
mod participants;
mod presentation;
mod victory;

use resonance_battle::{ActorId, EffectAppearance, PreparedEffectModel};
use resonance_content::{
    battle_effect::SourceBank, battle_scene::document::Key as SceneKey,
    characters::Key as CharacterKey,
};
type Weapons = Vec<Arc<WeaponDefinition>>;
use battle::party::ExSources;
type ResolveSound<'a> = dyn FnMut(Sound) -> Result<Option<Sound>> + 'a;

/// One allocation sequence owns all the descriptors emitted by a live
/// encounter or a detached preview. IDs do not escape this generation.
pub(super) struct Artwork<'a> {
    encounter: Option<&'a Assets>,
    pub(super) files: &'a resonance_content::prepared::Files,
    pub(super) cache: &'a model::EffectCache,
    pub(super) next: ResourceId,
    pub(super) models: Vec<RenderModel>,
    /// Bound once while fitting the actor, ready for live equipment changes.
    equipment: BTreeMap<(ActorId, u16), Weapons>,
    render_trails: Vec<super::RenderTrail>,
}

impl<'a> Artwork<'a> {
    pub(super) fn new(
        files: &'a resonance_content::prepared::Files,
        cache: &'a model::EffectCache,
        first: ResourceId,
    ) -> Self {
        Self {
            encounter: None,
            files,
            cache,
            next: first,
            models: Vec::new(),
            equipment: BTreeMap::new(),
            render_trails: Vec::new(),
        }
    }

    pub(super) fn resource(&mut self) -> ResourceId {
        let resource = self.next;
        self.next.0 += 1;
        resource
    }

    /// Reserve every layer before resolving clips, even if an optional
    /// enemy attachment fails and its render records are discarded.
    fn layers(
        &mut self,
        part: &battle_model::ModelPart,
        style: Option<battle_profile::WeaponStyle>,
    ) -> impl FnMut(&PreviewPart, &resonance_content::animation::Skeleton) -> ResourceId {
        let first = self.next.0;
        self.next.0 += part.layers.len() as u32;
        let mut ids = first..self.next.0;
        move |layer, skeleton| {
            let resource = ResourceId(ids.next().expect("one resource per weapon layer"));
            let mut model =
                RenderModel::new(resource, skeleton, vec![render::sampled_layer(layer)]);
            model.weapon_style = style;
            self.models.push(model);
            resource
        }
    }

    /// Combat may omit optional art after a diagnostic. In a detached
    /// opponent preview the requested model itself is required.
    fn optional<T>(&self, context: &str, result: Result<T>) -> Result<Option<T>> {
        match self.encounter {
            Some(_) => self.files.diagnostics().attempt(context, result),
            None => result.map(Some),
        }
    }

    fn trail(
        &mut self,
        resource: ResourceId,
        trail: &battle_model::Trail,
        party: bool,
        enemy: Option<&SourceBank>,
    ) -> Result<()> {
        if let Some(assets) = self.encounter
            && let Some(render) = render::weapon_trail(
                self.files.diagnostics(),
                resource,
                trail,
                party,
                assets.common_effects.as_deref(),
                enemy,
            )?
        {
            self.render_trails.push(render);
        }
        Ok(())
    }
}

/// Actor IDs are assigned once in spawn order. Result rows and scripted
/// bodies belong to that same roster, including reserves absent at entry.
struct Roster<'a> {
    rows: Vec<ActorRow<'a>>,
    event_bodies: BTreeMap<CharacterKey, (f32, Arc<ModelDefinition>)>,
    ex_sources: ExSources,
    angel_progress: u32,
    results: battle::results::Setup,
    passive_effects: Vec<resonance_battle::PassiveEffect>,
}

struct ThrownWeapon {
    resource: ResourceId,
    model_slot: u8,
    owner: ActorId,
    variants: Arc<BTreeMap<ResourceId, PreparedEffectModel>>,
}
struct PartyRules<'a> {
    devils_arms_unlocked: bool,
    victory: Option<&'a Performances>,
    formation: Vec<u8>,
    adjustments: resonance_battle::CombatAdjustments,
}

enum Placement<'a> {
    Entry(&'a mut Random),
    Fixed(Setup, Option<&'a mut Random>),
}

/// One complete actor and its equipped components, prepared from the encounter snapshot.
pub struct PreparedPartyMember {
    setup: resonance_battle::ActorSetup,
    effects: ExSources,
    pub character: CharacterKey,
    pub actor: Actor,
    pub model: Option<Arc<ModelDefinition>>,
    performances: Vec<battle::victory::Performance>,
}

/// One selected enemy instance with its body and carried artwork.
pub struct PreparedEnemyMember {
    pub actor: Actor,
    pub model: Option<Arc<ModelDefinition>>,
    weapon_groups: Vec<Weapons>,
}

/// A preview supplies no spawn. It uses the same primary mesh, clips, and
/// attachment bindings without combat-only variants or entrance animation.
pub(super) struct EnemyArt<'a> {
    pub captured: &'a battle_model::document::enemy::Captured,
    pub rules: &'a resonance_content::battle_enemy::rules::Rules,
    pub spawn_index: usize,
    pub effects: Option<&'a SourceBank>,
}

struct Entrance<'a> {
    settings: &'a battle_profile::Entry,
    motions: &'a model::Motions,
    spawn: &'a super::Spawn,
    random: &'a mut Random,
}

impl EnemyArt<'_> {
    fn idle(&self) -> u16 {
        let profile = &self.rules.profile;
        u16::from(match profile.initial_motion_override {
            0 => profile.initial_motion,
            clip => clip,
        })
    }

    pub(super) fn preview(
        &self,
        output: &mut Artwork<'_>,
        actor: &Actor,
    ) -> Result<Arc<ModelDefinition>> {
        let resource = output.resource();
        self.body(output, actor, resource, None)?
            .0
            .context("missing opponent body")
    }

    fn body(
        &self,
        output: &mut Artwork<'_>,
        actor: &Actor,
        resource: ResourceId,
        mut entrance: Option<Entrance<'_>>,
    ) -> Result<(Option<Arc<ModelDefinition>>, Vec<Weapons>)> {
        let source = self.captured;
        let profile = &self.rules.profile.body;
        let parts = &self.captured.preview.parts;
        let prepare = (|| {
            if entrance.is_some() {
                requirements!("secondary body metadata is not prepared" =>
                    profile.traits.secondary_body_entry == source.secondary_body.is_some()
                );
            }
            let missing = if entrance.is_some() {
                "missing enemy body scene"
            } else {
                "missing opponent body"
            };
            let scene = &parts.first().context(missing)?.scene;
            let (motions, initial) = match &mut entrance {
                Some(e) => {
                    let health = (actor.hp, actor.equipment.max_hp);
                    let initial = entry::initial_playback(
                        e.random, e.settings, profile, actor.side, e.motions, health, false,
                    )?;
                    (e.motions.clone(), initial)
                }
                None => {
                    let motions = model::motions(output.files, scene, &source.body.skeleton)?;
                    (motions, model::idle(self.idle()))
                }
            };
            let setup = model::ModelSetup::new(resource, initial);
            let body = model::body(
                output.files,
                &source.body,
                scene,
                profile,
                motions,
                actor,
                setup,
            )?;
            Ok((body, scene))
        })();
        let Some((mut model, scene)) = output.optional("enemy body artwork", prepare)? else {
            return Ok((None, Vec::new()));
        };
        let (texture, variant) = entrance.as_ref().map_or((0, 0), |e| {
            (e.spawn.texture_variant, e.spawn.weapon_variant)
        });
        let mut parts = render::enemy_body_parts(parts, source.body_variant, texture)?;
        if let Some(secondary) = &source.secondary_body {
            parts.retain(|part| {
                !secondary
                    .model
                    .layers
                    .iter()
                    .any(|layer| layer.scene.mesh == part.scene.mesh)
            });
        }
        let body = RenderModel::body(resource, &source.body.skeleton, parts, scene, profile)?;
        // A reserve supplies one mesh to all its spawns. Only the body ID can
        // repeat; individual weapons and secondary bodies allocate fresh IDs.
        if let Some(existing) = output.models.iter_mut().find(|m| m.resource == resource) {
            use render::RenderInstances::Fixed;
            match (&mut existing.instances, body.instances) {
                (Fixed(total), Fixed(count)) => *total += count,
                _ => anyhow::bail!("duplicate particle render resource"),
            }
        } else {
            output.models.push(body);
        }
        if let Some(secondary) = &source.secondary_body
            && let Some(entry) = &mut entrance
        {
            let component = self.secondary(output, secondary, model.initial, entry.random)?;
            model.weapons.push(component);
        }
        requirements!("enemy weapon variant has no equipped attachment" =>
            variant == 0 || source.attachments.contains_key(&0)
        );
        let mut equipped = BTreeMap::new();
        for &slot in source.attachments.keys() {
            let selected = if slot == 0 && variant != 0 {
                let item = source
                    .weapon_variants
                    .get(&variant)
                    .context("enemy weapon variant is not prepared")?;
                Some(item)
            } else {
                None
            };
            if let Some(weapon) = self.weapon(output, slot, selected)? {
                equipped.insert((slot, slot), Arc::clone(&weapon));
                model.weapons.push(weapon);
            }
        }
        // Groups can reuse both the original equipment and earlier
        // substitutions. Each (art identity, hand) owns one set of layers.
        let mut weapon_groups = Vec::new();
        if entrance.is_some()
            && let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons(set)) =
                &self.rules.actions.policy.behavior
        {
            for group in &set.groups {
                let mut weapons = Vec::new();
                for &(identity, WeaponSlot(slot)) in group {
                    let key = (identity, slot);
                    if let std::collections::btree_map::Entry::Vacant(entry) = equipped.entry(key) {
                        let variant = source
                            .weapon_variants
                            .get(&identity)
                            .context("enemy action weapon is not prepared")?;
                        let weapon = self
                            .weapon(output, slot, Some(variant))?
                            .context("enemy action weapon artwork is missing")?;
                        entry.insert(weapon);
                    }
                    weapons.push(equipped[&key].clone());
                }
                weapon_groups.push(weapons);
            }
        }
        Ok((Some(Arc::new(model)), weapon_groups))
    }

    fn secondary(
        &self,
        output: &mut Artwork<'_>,
        secondary: &battle_model::SecondaryBody,
        mut initial: Playback,
        random: &mut Random,
    ) -> Result<Arc<WeaponDefinition>> {
        let primary = secondary
            .model
            .layers
            .first()
            .context("secondary body has no layers")?;
        let skeleton = &self.captured.body.skeleton;
        let attachment = primary
            .attached_to
            .as_ref()
            .map(|name| {
                skeleton
                    .bone(name)
                    .context("secondary body attachment is absent")
            })
            .transpose()?;
        let resting = initial.clip == self.idle();
        initial.clip = if resting {
            match self.rules.profile.initial_motion_override {
                0 => secondary.motion_offset,
                clip => u16::from(clip),
            }
        } else {
            initial
                .clip
                .checked_add(secondary.motion_offset)
                .context("secondary body entry clip overflow")?
        };
        let duration = primary
            .scene
            .clips
            .iter()
            .find(|motion| motion.resource_slot == initial.clip)
            .context("secondary body entry motion is absent")?
            .duration_seconds
            * resonance_content::animation::FRAME_HZ;
        requirements!("invalid secondary body entry duration" =>
            duration.is_finite(), duration > 0.
        );
        if resting && initial.frame == 0. {
            initial.frame = f32::from(random.next_u16()) % duration;
        }
        let files = output.files;
        let layers = output.layers(&secondary.model, None);
        battle::weapon::secondary_body(
            files,
            secondary,
            layers,
            attachment,
            initial,
            self.rules.profile.aerial_guard_motion,
        )
    }

    fn weapon(
        &self,
        output: &mut Artwork<'_>,
        slot: u8,
        variant: Option<&battle_model::WeaponVariant>,
    ) -> Result<Option<Arc<WeaponDefinition>>> {
        let source = self.captured;
        let (part, trail, animation) = match variant {
            Some(v) => (&v.model, v.trail.as_ref(), v.animation.as_ref()),
            None => (
                &source.attachments[&slot],
                source.trails.get(&slot),
                source.uv_animation.get(&slot),
            ),
        };
        let first = output.models.len();
        let prepared = (|| {
            let style = *self
                .rules
                .profile
                .weapon_styles
                .get(usize::from(slot))
                .context("missing enemy weapon style")?;
            let files = output.files;
            let layers = output.layers(part, Some(style));
            let bone = *source
                .body
                .attachments
                .get(&slot)
                .context("missing enemy attachment bone")?;
            let playback = part
                .layers
                .first()
                .context("enemy attachment has no primary layer")?
                .selected_clip()?
                .map(|(_, clip)| {
                    resonance_battle::WeaponPlayback::Local(model::looping(clip.resource_slot, 0.5))
                });
            let mut weapon =
                battle::weapon::prepare(files, part, slot, bone, layers, playback, animation)?;
            weapon.initially_visible = self
                .rules
                .weapon_visibility
                .get(&slot)
                .is_none_or(|visibility| visibility.visible(self.spawn_index));
            Ok(Arc::new(weapon))
        })();
        let Some(weapon) = output.optional("enemy attachment", prepared)? else {
            output.models.truncate(first);
            return Ok(None);
        };
        if let Some(trail) = trail {
            output.trail(weapon.primary_resource(), trail, false, self.effects)?;
        }
        Ok(Some(weapon))
    }
}

impl Assets {
    pub fn prepare_enemy_member(
        &self,
        spawn_index: usize,
        resource: ResourceId,
        first_resource: ResourceId,
        random: &mut resonance_battle::Random,
    ) -> Result<PreparedEnemyMember> {
        self.enemy_member(
            spawn_index,
            resource,
            &mut self.artwork(first_resource),
            random,
        )
    }

    fn enemy_member(
        &self,
        spawn_index: usize,
        resource: ResourceId,
        output: &mut Artwork<'_>,
        random: &mut Random,
    ) -> Result<PreparedEnemyMember> {
        let difficulty = Difficulty::try_from(self.party.settings.preferences.battle_rank)?;
        let spawn = self
            .enemies
            .spawns
            .get(spawn_index)
            .context("missing enemy spawn")?;
        if let Some(reason) = &spawn.unsupported_reason {
            anyhow::bail!("{reason}");
        }
        let input = &self.enemies.resources[spawn.resource];
        let enemy = &input.resource;
        let monster = &enemy.monster;
        let definition = &input.definition;
        let mut actor = battle::enemy::spawn(
            monster,
            definition,
            spawn.variant,
            difficulty,
            definition.actions.policy.fixed_hp,
            &self.rules.recoil,
        )?;
        if let Some(knowledge) = self.party.monsters.get(&enemy.monster_key) {
            actor.weakness_known |= knowledge.scanned || knowledge.weakness_known;
            actor.resistance_known |= knowledge.scanned || knowledge.resistance_known;
        }
        let (model, weapon_groups) = if let Some(captured) = &input.model {
            let art = EnemyArt {
                captured,
                rules: definition,
                spawn_index,
                effects: input.effects.as_deref(),
            };
            let entrance = Entrance {
                settings: &self.rules.party.entry,
                motions: &input.motions,
                spawn,
                random,
            };
            art.body(output, &actor, resource, Some(entrance))?
        } else {
            (None, Vec::new())
        };
        Ok(PreparedEnemyMember {
            actor,
            model,
            weapon_groups,
        })
    }

    /// Bind an explicit lineup against the same profiles, loadouts and shared
    /// equipment registry as a live entrance. Resource allocation spans all slots.
    pub fn prepare_party_members(
        &self,
        setups: impl IntoIterator<Item = Setup>,
        first: ResourceId,
    ) -> Result<Vec<PreparedPartyMember>> {
        let mut art = self.artwork(first);
        let rules = self.party_rules(false, None);
        setups
            .into_iter()
            .enumerate()
            .map(|(slot, setup)| {
                self.fighter(slot)?
                    .prepare(Placement::Fixed(setup, None), &mut art, &rules)
            })
            .collect()
    }

    /// The positions admitted at capture already carry their native roles.
    /// Apply floor modifiers and formation bonuses from that fixed roster.
    fn party_rules<'a>(
        &'a self,
        devils_arms_unlocked: bool,
        victory: Option<&'a Performances>,
    ) -> PartyRules<'a> {
        use resonance_events::battle::Rules;
        let rules = &self.party.battle_rules;
        let floor_bonus = |increase, decrease| {
            i8::from(rules.modifiers & increase != 0) - i8::from(rules.modifiers & decrease != 0)
        };
        let adjustments = resonance_battle::CombatAdjustments {
            attack: rules.attack_adjustment,
            defense: rules.defense_adjustment,
            intelligence: rules.intelligence_adjustment,
            attack_quarters: floor_bonus(Rules::ATTACK_UP, Rules::ATTACK_DOWN),
            defense_eighths: floor_bonus(Rules::DEFENSE_UP, Rules::DEFENSE_DOWN),
            // Both floor flags reduce accuracy, even the one labelled as an increase.
            accuracy_quarters: u8::from(rules.modifiers & Rules::ACCURACY_UP != 0)
                + u8::from(rules.modifiers & Rules::ACCURACY_DOWN != 0),
        };
        let formation = self
            .party_actors
            .iter()
            .filter_map(|input| input.role.map(u8::from))
            .collect();
        PartyRules {
            devils_arms_unlocked,
            victory,
            formation,
            adjustments,
        }
    }

    fn fighter(&self, slot: usize) -> Result<Fighter<'_>> {
        let input = self.party_actors.get(slot).context("missing party input")?;
        let settings = self.rules.party.member(&input.character)?;
        requirements!("missing battle character" =>
            self.party.formation.get(slot) == Some(&input.character)
        );
        let member = self
            .party
            .members
            .get(input.member)
            .context("missing party member")?;
        Ok(Fighter {
            id: ActorId::from_index(slot)?,
            assets: self,
            input,
            member,
            settings,
            primary: Vec::new(),
            skills: Default::default(),
            temporary: BTreeMap::new(),
            techniques: BTreeMap::new(),
        })
    }
}

impl Fighter<'_> {
    fn prepare(
        &mut self,
        placement: Placement<'_>,
        output: &mut Artwork<'_>,
        rules: &PartyRules<'_>,
    ) -> Result<PreparedPartyMember> {
        let slot = self.id.index();
        let input = self.input;
        let settings = self.settings;
        let profile = &settings.profile.body;
        let owner = &input.character;
        let current = self.member;
        let party = &self.assets.party;
        let files = &self.assets.files;
        let recoil = &self.assets.rules.recoil;
        let menus = &self.assets.menus;
        let mut loadout = battle::party::profile_loadout(menus, current, settings.combat)?;
        let (setup, cosmetic) = match placement {
            Placement::Entry(random) => (
                self.entry_setup(&loadout, output.resource(), random)?,
                Some(random),
            ),
            Placement::Fixed(setup, random) => (setup, random),
        };
        let collider = settings.body_collider;
        let control = match party.settings.battle_controls[slot] {
            0 => resonance_battle::Control::Manual,
            1 => resonance_battle::Control::SemiAuto,
            2 => resonance_battle::Control::Auto,
            _ => anyhow::bail!("invalid battle control for slot {slot}"),
        };
        let guard_bonus =
            5 * u8::from(loadout.has(resonance_content::menu_data::ex_effect::GUARD_REDUCTION));
        let controls = loadout.setup();
        loadout.attributes.stats = loadout.battle_stats(
            &rules.formation,
            rules.devils_arms_unlocked,
            party.battles.kills.get(owner).copied().unwrap_or_default(),
        );
        let effects = std::mem::take(&mut loadout.effects);
        let mut actor =
            battle::party::actor(loadout, current, control, setup.position, setup.heading)?;
        actor.combat_adjustments = rules.adjustments;
        collider.validate()?;
        actor.body.collider = Some(resonance_battle::Collider::standing(
            collider.radius,
            collider.height,
        ));
        // Project the battle-entry technique balance without changing the suspended party.
        actor.equipment.contact.technique_balance = current.activated_technique_balance(menus)?;
        battle::profile::apply(recoil, profile, &mut actor)?;
        actor.control_slot = resonance_battle::ControllerPort::from_index(slot)?;
        // Guard recovery depends on position strategy and character identity, not formation slot.
        actor.guard.recovery_bonus = recoil.guard_recovery_bonus(current.strategy[2], owner);
        actor.guard.reduction = actor.guard.reduction.saturating_add(guard_bonus).min(100);
        let mut performances = Vec::new();
        let id = self.id;
        let mut body = if let Some(setup) = setup.model {
            let (mut body, render) = self
                .rig()
                .body(files, input.motions.as_ref().clone(), &actor, setup)
                .with_context(|| format!("party body for character {owner:?}"))?;
            output.models.push(render);
            if let Some(victory) = rules.victory {
                let clips = input
                    .prepared_body
                    .as_ref()
                    .map(|body| body.victory_motions.as_ref());
                performances = battle::victory::prepare_with_motions(
                    files,
                    victory,
                    owner.clone(),
                    current.costume.clone(),
                    &mut body,
                    clips,
                )?;
            }
            if let Some(weapon) = &input.form_weapon {
                body.weapons
                    .extend(self.equip(output, weapon, Fitting::Weapon)?);
            }
            if current.battle_form().is_none() {
                for (item, captured) in &input.equipment {
                    let weapons = if let Some((weapon, fitting)) = attachment(captured) {
                        let weapons = self.equip(output, weapon, fitting).with_context(|| {
                            format!("equipment item {item} for character {owner:?}")
                        })?;
                        let slot = if fitting == Fitting::Shield {
                            EquipmentSlot::Arm
                        } else {
                            EquipmentSlot::Weapon
                        };
                        if current.equipment[slot.index()].as_ref() == Some(item) {
                            body.weapons.extend(weapons.iter().cloned());
                        }
                        weapons
                    } else {
                        // A nonvisual weapon keeps the body's contact joints.
                        body.weapon_fallbacks
                            .clone_from(&input.source.body.attachments);
                        Vec::new()
                    };
                    output
                        .equipment
                        .insert((id, menus.item_ui_handle(item)?), weapons);
                }
            }
            Some(body)
        } else {
            None
        };
        // Draw even when an optional body failed. Props replace artwork only;
        // a later equipment change restores the real inventory weapon.
        if let (Some(weapon), Some(rule), Some(random)) =
            (&input.costume_weapon, &input.source.weapon_prop, cosmetic)
            && random
                .next_u32()
                .is_multiple_of(u32::from(rule.one_in.get()))
            && let Some(model) = &mut body
        {
            let prop = self.equip(output, weapon, Fitting::Weapon)?;
            let weapons = &mut model.weapons;
            if let Some(item) = &current.equipment[EquipmentSlot::Weapon.index()] {
                let current = output
                    .equipment
                    .get(&(id, menus.item_ui_handle(item)?))
                    .context("equipped weapon is not prepared")?;
                weapons.retain(|weapon| !current.iter().any(|part| Arc::ptr_eq(weapon, part)));
            }
            weapons.extend(prop);
        }
        Ok(PreparedPartyMember {
            setup: controls,
            effects,
            character: owner.clone(),
            actor,
            model: body.map(Arc::new),
            performances,
        })
    }
}

impl Assets {
    pub fn prepare(
        &self,
        options: PrepareOptions,
        sound: impl FnMut(battle::voice::Sound) -> Result<Option<Sound>>,
    ) -> Result<Prepared> {
        self.prepare_with(options, sound, |_| Ok(()))
    }

    /// Arrange participants before activation, retaining the prepared action and art bindings.
    #[cfg(feature = "test-support")]
    pub fn prepare_fixture(
        &self,
        options: PrepareOptions,
        sound: impl FnMut(battle::voice::Sound) -> Result<Option<Sound>>,
        configure: impl FnOnce(
            &mut [(resonance_battle::Actor, resonance_battle::ActorSetup)],
        ) -> Result<()>,
    ) -> Result<Prepared> {
        self.prepare_with(options, sound, configure)
    }

    fn prepare_with(
        &self,
        options: PrepareOptions,
        mut sound: impl FnMut(battle::voice::Sound) -> Result<Option<Sound>>,
        configure: impl FnOnce(
            &mut [(resonance_battle::Actor, resonance_battle::ActorSetup)],
        ) -> Result<()>,
    ) -> Result<Prepared> {
        let menus = self.menus.as_ref();
        let party = &self.party;
        let settings = &self.enemies.settings;
        // Reject unimplemented E7 damage/reward bits before preparing any
        // candidate resources, including caller-made Party values from tests.
        let initial_unison_full = party.initial_unison_full()?;
        let difficulty = Difficulty::try_from(party.settings.preferences.battle_rank)?;
        ensure!(
            !self.enemies.spawns.is_empty(),
            "battle has no enemy actors"
        );
        let table = self.rules.party.as_ref();
        let catalogue = &self.rules.techniques;
        let tints = battle::effect_program::load_tints(&self.files)?;
        let mut random = Random::new(options.random_seed);
        let mut cosmetic_random = Random::new(!options.random_seed);
        let mut art = self.artwork(ResourceId(1));
        let mut common_bank = art.reserve_bank(self.common_effects.as_ref());
        let mut techniques = art.reserve_bank(self.technique_effects.as_ref());
        let common_id = common_bank.resource;
        let techniques_id = techniques.resource;
        for cue in battle::audio::MENU_CUES {
            let _ = sound(battle::voice::Sound::Cue(cue))?;
        }
        let mut feedback = battle::feedback::Feedback {
            captions: Arc::new(self.ui.captions.clone()),
            rescue_names: table.lethal_rescue_names.clone().into(),
            target_changed: sound(battle::voice::Sound::from(BattleCue::TargetChanged))?,
            result_advancement_sound: sound(Sound::from(BattleCue::ResultAdvancement))?,
            acquisition_sound: sound(Sound::from(BattleCue::Acquisition))?,
            item_sound: sound(Sound::from(BattleCue::ItemUse))?,
            ..battle::feedback::Feedback::prepare(&mut common_bank, tints)
        };
        let mut roster =
            self.prepare_party(&options, &mut art, &mut cosmetic_random, &mut sound)?;
        self.temporary_weapons(&mut art, &mut roster)?;
        let colette_state = roster.results.colette_state;
        let voices = battle::voice::Resolver::new(
            &self.files,
            table,
            self.enemies
                .resources
                .iter()
                .map(|input| (input.slot, &input.definition.profile)),
        )?
        .with_colette_state(colette_state)
        .with_battle_forms(&party.members);
        let item_policies = Arc::new(battle::items::policies(menus)?);
        let (scenes, enemy_effects, thrown) =
            self.prepare_banks(&mut art, &roster, &mut techniques, &mut feedback)?;
        let mut resources = Resources {
            files: &self.files,
            encounter: Some(self),
            rules: &self.rules,
            item_policies,
            voices: &voices,
            common: common_bank,
            techniques: Arc::new(techniques),
            actions: &self.actions,
            authored_motions: Default::default(),
            scenes,
            enemy_effects,
            definitions: Default::default(),
            prepared: Default::default(),
            feedback,
            spells: BTreeMap::new(),
            sound: &mut sound,
        };

        self.prepare_enemies(
            &options,
            &mut art,
            &mut roster,
            &resources.enemy_effects,
            &mut random,
            &mut cosmetic_random,
        )?;
        let mut rows = roster.rows;
        let mut results = roster.results;
        let party_roster = &results.actors;
        let sources: Vec<_> = rows.iter().map(ActorRow::source).collect();
        self.bind_actions(&mut rows, &sources, &mut resources, &options, difficulty)?;
        let accessories =
            self.accessories(&mut art, &rows, colette_state != ColetteState::Normal)?;
        let (defense_system, hosted_participants) = self.bosses(&rows, &mut resources)?;
        let unison = self.prepare_unison(&rows, &sources, &roster.ex_sources, &mut resources)?;
        let ambient_effect = self.ambient_effect(&mut art, &mut resources.prepared)?;
        let (enemy_presentations, enemy_conversations) =
            self.enemy_openings(&rows, &sources, &mut resources)?;
        let effect_banks = self.compile_effects(&resources.prepared, thrown, resources.sound)?;
        self.entry_voice(
            &rows,
            &sources,
            results.level_difference,
            &mut cosmetic_random,
            &mut resources,
        )?;
        let items_forbidden = self
            .enemies
            .resources
            .iter()
            .any(|input| input.definition.actions.policy.items_forbidden);
        let mut entry_choices = Vec::with_capacity(rows.len());
        let mut event_bosses = Vec::new();
        for row in &mut rows {
            row.prepare_control(difficulty)?;
            row.prepare_feedback(&sources[row.id.index()], &mut resources)?;
            let traits = &row.profile.traits;
            row.setup.inactive_item_target = traits.inactive_item_target;
            row.setup.item_target_excluded = traits.item_target_excluded;
            if items_forbidden {
                row.setup.item_user = None;
            } else if let Some(user) = &mut row.setup.item_user {
                // Use the final model after all local action motions have been installed.
                user.motion = model::common_motion(row.model.as_deref(), MotionRole::Item);
            }
            row.actor.movement.hover.bobbing = traits.hover_bobbing;
            entry_choices.push(row.strategy);
            if let Owner::Enemy { input, .. } = &row.owner
                && let Some(hold) = input.definition.actions.policy.event_hp_hold
            {
                event_bosses.push((row.id, hold));
            }
        }
        let mut feedback = resources.feedback;
        let item_policies = resources.item_policies;
        let bindings = resources.definitions;
        let action_resources = resources.prepared;
        let camera_leader = entry::camera_leader(
            rows.iter()
                .take(self.party_actors.len())
                .map(|row| row.actor.control),
        );
        let camera = resonance_battle::CameraDefinition {
            leader: rows[camera_leader].id,
            stage_pitch: self.stage.camera_pitch_offset,
            auto_zoom: party.settings.preferences.battle_auto_zoom,
            yaw_limits: defense_system
                .as_ref()
                .map(|_| self.rules.defense.camera_yaw_limits),
        };
        let mut enabled = command::enabled_rows(
            settings.escape_restricted || party.battle_rules.coliseum,
            options.story,
        ) & !party.battle_rules.disabled_commands;
        if items_forbidden || party.battle_rules.coliseum {
            enabled &= !command::Command::Items.mask();
        }
        use resonance_content::menu_data::ex_effect;
        if let Some(key) = roster.ex_sources.get(&ex_effect::SELF_CURE) {
            let notice = menus.ex_skill_text().and_then(|text| {
                text.skills
                    .get(key)
                    .context("missing Self Cure notice")
                    .map(|skill| skill.name.clone())
            });
            feedback.self_cure_notice = self
                .files
                .diagnostics()
                .attempt("Self Cure presentation", notice)?;
        }

        let (effects, stun_particle) = self.render_effects(
            &action_resources,
            common_id,
            techniques_id,
            feedback.tints.as_deref(),
        )?;
        let head_anchors = self.head_anchors(&rows)?;
        let elemental_variants = self.elemental_variants(&rows)?;
        let (model_definitions, participants) = rows
            .into_iter()
            .map(|row| (row.model, (row.actor, row.setup)))
            .unzip();
        let mut core =
            resonance_battle::PreparedBattle::new(participants, bindings, random.state())?
                .with_formation_count(results.formation_count)?
                .with_enemy_presentations(enemy_presentations)?
                .with_enemy_conversations(enemy_conversations)?
                .with_hosted_participants(hosted_participants)?
                .with_entry_choices(&entry_choices)?
                .with_arena_boundary()
                .with_stun_sound(sound(Sound::from(BattleCue::StunChirp))?)
                .with_unison_gauge(
                    party.unison_gauge,
                    enabled & command::Command::Unison.mask() != 0,
                    initial_unison_full,
                )?
                .with_grade_rank(difficulty)
                .with_items(item_policies)?
                .with_elemental_variants(elemental_variants)?;
        if let Some(defense_system) = defense_system {
            core = core.with_defense_system(defense_system)?;
        }
        #[cfg(feature = "test-support")]
        {
            core = core.configure_fixture(configure)?;
        }
        #[cfg(not(feature = "test-support"))]
        let _ = configure;
        core = core.with_camera(camera)?;
        if let Some(unison) = unison {
            core = core.with_unison(unison)?;
        }
        if self.events.is_none() {
            core = core.with_entry();
        }
        results.validate_roster(core.initial_actors())?;
        let mut lifecycle = battle::lifecycle::Lifecycle::new(Some(enabled));
        core = core.with_escape(battle::escape::prepare(
            &voices,
            party_roster
                .iter()
                .map(|(id, _)| (*id, &sources[id.index()])),
            party,
            menus,
            enabled & command::Command::Escape.mask() != 0,
            results.level_difference,
            &mut sound,
        )?);
        let learning_members = battle::learning::read_inputs(
            catalogue,
            menus,
            party,
            core.initial_actors(),
            party_roster,
            roster.angel_progress,
        )?;
        core = core.with_technique_learning_members(learning_members)?;
        core = core.with_overlimit_boost(options.overlimit_boost);
        feedback.prepare_defeat(&voices, &sources, party, &mut sound)?;
        feedback.contact_audio = Some(battle::contact_audio::prepare(
            &voices, &sources, &mut sound,
        )?);

        let characters: Vec<_> = party_roster.iter().map(|(_, key)| key.clone()).collect();
        (results.groups, results.victory_voices) =
            self.victory_audio(&characters, &sources, &voices, &mut sound)?;
        let mut core = core.finish()?;
        core.set_diagnostics(self.files.diagnostics().clone());
        let model_player = resonance_battle::Models::new(
            core.actors(),
            model_definitions,
            art.equipment,
            self.files.diagnostics().clone(),
        )?;
        core.set_models(model_player);
        if let Some(plan) = &self.events {
            requirements!("battle event requires one held boss" => event_bosses.len() == 1);
            lifecycle =
                lifecycle.with_events(plan.clone(), party.clone(), event_bosses[0], &core)?;
        }
        let field_music = if let Some(key) = &options.field {
            // A field may be suspended outside the battle snapshot. Its music
            // preference is metadata on the admitted catalogue entry.
            self.files.catalogue()?.get(key)?.battle_music.as_ref()
        } else {
            None
        };
        Ok(Prepared {
            core,
            lifecycle,
            event_bodies: roster.event_bodies,
            models: art.models,
            accessories,
            effects,
            feedback,
            programs: super::EffectPrograms {
                banks: effect_banks,
                stun_particle,
                head_anchors,
                ambient: ambient_effect,
                passive: roster.passive_effects,
            },
            trails: art.render_trails,
            characters,
            music: entry::music(
                &self.setup,
                field_music,
                options.world_music,
                self.files
                    .document(resonance_content::field_audio::document::MUSIC)?,
            )?,
            results,
        })
    }
}

#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod tests;
