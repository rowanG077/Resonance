//! Prepare one complete generation without changing the suspended session.
use super::{
    Assets, Prepared, RenderModel,
    assets::{EnemyInput, PartyInput},
    render,
    resources::{Resources, SceneBanks, weapon_bank},
};
use crate::battle::lifecycle::victory_selection::{ColetteState, VictoryGroupId};
use crate::battle::model::MotionRole;
use crate::battle::party::Character;
use crate::battle::{self, EffectResource, command, entry, model};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, Difficulty, ModelDefinition, Playback, Random, ResourceId, Sound, WeaponDefinition,
};
use resonance_battle::{MartialFinisher, MartialTrigger, TechniqueId, WeaponSlot};
use resonance_content::{
    battle_effect::declaration::Declaration, battle_model, battle_profile, menu_data::MenuData,
    model_preview::PreviewPart,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::BattleCue;
use symphonia_constants::CommonEffect;
use symphonia_constants::EquipmentSlot;
use symphonia_constants::TechniqueEffect;

const HAMMER_MODEL: u8 = 1;
pub(super) const COLETTE_WING_CENTER_RISE: f32 = 10.;

fn prepare_conversation<A>(
    conversation: &resonance_content::battle_enemy::HealthConversation<CharacterKey, A>,
    sources: &[model::ModelSource],
    ids: &[ActorId],
    owner: usize,
    mut voice: impl FnMut(&model::ModelSource, Option<&A>) -> Result<Option<Sound>>,
) -> Result<Option<resonance_battle::EnemyConversation>> {
    ensure!(
        conversation.hp_percent <= 100
            && conversation.branches.iter().all(|branch| {
                !branch.lines.is_empty()
                    && branch.lines.iter().all(|line| {
                        line.speaker
                            .as_ref()
                            .is_none_or(|speaker| branch.party.contains(speaker))
                    })
            }),
        "invalid enemy conversation branch or speaker"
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
            speaker: ids[speaker],
            sound: voice(&sources[speaker], line.voice.sound.as_ref())?,
            ticks: line.voice.ticks,
        });
    }
    Ok(Some(resonance_battle::EnemyConversation {
        actor: ids[owner],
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
    for &member in &render.members {
        if let Declaration::Particle { template, .. } = &source.actors[usize::from(member)] {
            ensure!(
                template.state.effect_group.is_none(),
                "particle {member} uses effect_group and requires a fighter model"
            );
        }
    }
    let effects = battle::effect_program::prepare(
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
        Ok(u16::try_from(self.catalogue.entries().resolve(key)?)?)
    }
    pub(super) fn prepare_finishers(
        &self,
        owner: &resonance_content::characters::Key,
        options: &PrepareOptions,
        techniques: &BTreeMap<u16, battle::ActionKey>,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use resonance_battle::{ActorId, CastReplacement, CastReplacementTrigger};
        use resonance_content::battle_rules::FinisherTrigger;

        let binding = |key| -> Result<_> {
            let id = self.arte_handle(key)?;
            let action = techniques.get(&id).with_context(|| {
                format!("finisher for {owner} requires an executable action for {key}")
            })?;
            Ok((TechniqueId(id), *action))
        };
        for rule in &self.party_profiles.member(owner)?.finishers {
            let locked = rule
                .event_flag
                .is_some_and(|flag| !options.event_flags.contains(&flag));
            if locked
                || rule
                    .minimum_story
                    .is_some_and(|stage| options.story < stage)
            {
                continue;
            }
            let (_, output) = binding(&rule.output)?;
            let trigger = match &rule.trigger {
                FinisherTrigger::ChanceCast {
                    input,
                    required_uses,
                    one_in,
                } => {
                    setup.cast_replacements.push(CastReplacement {
                        input: binding(input)?.1,
                        output,
                        required_uses: required_uses
                            .iter()
                            .map(|(key, uses)| Ok((TechniqueId(self.arte_handle(key)?), *uses)))
                            .collect::<Result<_>>()?,
                        trigger: CastReplacementTrigger::Chance { one_in: *one_in },
                    });
                    continue;
                }
                FinisherTrigger::OverlimitCast { input, uses } => {
                    let (id, input) = binding(input)?;
                    setup.cast_replacements.push(CastReplacement {
                        input,
                        output,
                        required_uses: vec![(id, *uses)],
                        trigger: CastReplacementTrigger::SpendOverlimit,
                    });
                    continue;
                }
                FinisherTrigger::OverlimitAttack {
                    input,
                    uses,
                    condition,
                } => MartialTrigger::Overlimit {
                    input: binding(input)?.0,
                    uses: *uses,
                    condition: *condition,
                },
                FinisherTrigger::Buttons {
                    hp_below_percent,
                    weapon,
                    item,
                    unless_equipped,
                } => {
                    if item
                        .as_ref()
                        .is_some_and(|item| self.party.items.get(item).copied().unwrap_or(0) == 0)
                    {
                        continue;
                    }
                    let blocked = if let Some((other, item)) = unless_equipped
                        && let Some(i) = self
                            .party_actors
                            .iter()
                            .position(|actor| &actor.character == other)
                    {
                        Some((ActorId::from_index(i)?, item.clone()))
                    } else {
                        None
                    };
                    MartialTrigger::Buttons {
                        hp_below_percent: *hp_below_percent,
                        weapon: weapon.clone(),
                        unless_equipped: blocked,
                    }
                }
            };
            setup.martial_finishers.push(MartialFinisher {
                trigger,
                output,
                learn_on_victory: rule
                    .learn_on_victory
                    .as_ref()
                    .map(|key| binding(key).map(|pair| pair.0))
                    .transpose()?,
            });
        }
        Ok(())
    }

    fn artwork(&self, first: ResourceId) -> Artwork<'_> {
        Artwork {
            encounter: Some(self),
            ..Artwork::new(&self.files, &self.effect_models, first)
        }
    }
}

impl PartyInput {
    fn rig<'a>(&'a self, profile: &'a battle_profile::ProfileBody) -> PartyArt<'a> {
        PartyArt {
            profile,
            source: &self.source,
            attachment: self.weapon_attachment,
        }
    }
}

pub(super) fn attachment(
    source: &battle_model::Attachment,
) -> Option<(&battle_model::Weapon, bool)> {
    use battle_model::Attachment::*;
    match source {
        Nonvisual => None,
        Weapon(weapon) => Some((weapon, false)),
        Shield(weapon) => Some((weapon, true)),
    }
}

impl PartyArt<'_> {
    pub(super) fn body(
        &self,
        files: &resonance_content::prepared::Files,
        motions: BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
        actor: &resonance_battle::Actor,
        setup: model::ModelSetup,
    ) -> Result<(Arc<resonance_battle::ModelDefinition>, RenderModel)> {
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
    pub(super) fn equipment(
        &self,
        output: &mut Artwork<'_>,
        weapon: &battle_model::Weapon,
        shield: bool,
    ) -> Result<Weapons> {
        self.fit(output, weapon, shield, false)
    }

    fn fit(
        &self,
        output: &mut Artwork<'_>,
        weapon: &battle_model::Weapon,
        shield: bool,
        duplicate: bool,
    ) -> Result<Weapons> {
        let attachment = battle::weapon::equipment_attachment(self.attachment, shield);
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
            let layers = output.layers(part, Some(style));
            let definition = battle::weapon::prepare(
                output.files,
                part,
                slot,
                bone,
                &layers,
                playback,
                animation,
            )?;
            if let Some(trail) = art.iter().find_map(|index| weapon.trails.get(index)) {
                output.trail(definition.primary_resource(), trail, true, None)?;
            }
            weapons.push(Arc::new(definition));
        }
        if shield {
            ensure!(
                weapons.len() == 1 && weapons[0].slot == Some(WeaponSlot(1)),
                "prepared shield has no attachment"
            );
        }
        Ok(weapons)
    }
}

/// Capture references, action choices and fitted weapons travel with their actor.
/// A reserve can supply multiple independent spawns with different equipment.
struct Fighter<'a> {
    input: &'a PartyInput,
    primary: PrimaryWeapons<'a>,
    skills: battle::martial::SkillWeapons,
    temporary: BTreeMap<(SceneKey, bool), Weapons>,
    equipment: BTreeMap<ItemKey, Weapons>,
    techniques: BTreeMap<u16, battle::ActionKey>,
}

enum Owner<'a> {
    Party(Fighter<'a>),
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
    quick_item: bool,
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
                    motion,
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
        voices: &battle::voice::Resolver<'_>,
        common_id: ResourceId,
        unison_ready: Option<Sound>,
        feedback: &mut battle::feedback::Feedback,
        mut sound: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<()> {
        let source = self.source();
        let profile = self.profile;
        let setup = &mut self.setup;
        let model = self.model.as_deref();
        let motion = |role| model::common_motion(model, role);
        let appearance = |member: CommonEffect| EffectAppearance {
            resource: common_id,
            member: member.raw(),
        };
        macro_rules! voice {
            ($line:ident) => {
                voices.select(source.clone(), |v| v.$line.clone(), &mut sound)?
            };
            (original $line:ident) => {
                voices.select_original(source.clone(), |v| v.$line.clone(), &mut sound)?
            };
        }
        let mut controls = if let model::ModelSource::Party(character) = &source {
            battle::feedback::ActorFeedback {
                acquisition_motion: motion(MotionRole::Acquisition),
                acquisition_voice: voice!(acquisition),
                overlimit: None,
                overlimit_voice: voices.absolute_keyed(
                    source.clone(),
                    voices
                        .party_table()
                        .member(character)?
                        .overlimit_voice
                        .as_ref(),
                    &mut sound,
                )?,
                technique_command: voice!(technique_command),
                aid_received: voice!(aid_received),
                healing_target_lost: voice!(healing_target_lost),
                taunt: voice!(taunt),
                charge: voice!(original charge),
                charge_failed: voice!(original charge_failed),
                backstep: sound(Sound::from(BattleCue::Backstep))?,
                knockdown: sound(Sound::from(BattleCue::Knockdown))?,
            }
        } else {
            setup.enemy_victory_voice = voice!(enemy_victory);
            if !profile.traits.suppress_victory_motion && !profile.traits.body_motion_disabled {
                setup.enemy_victory_motion =
                    motion(MotionRole::EnemyVictory).or_else(|| motion(MotionRole::Taunt));
            }
            Default::default()
        };
        ensure!(
            profile.overlimit_scale.is_finite() && profile.overlimit_scale >= 0.,
            "invalid Over Limit effect scale"
        );
        if let Some(model) = model {
            let bone = model
                .skeleton
                .bone(&profile.overlimit_bone)
                .with_context(|| {
                    format!("Over Limit joint {:?} is missing", profile.overlimit_bone)
                })?;
            controls.overlimit = Some(battle::feedback::OverLimitFeedback {
                appearance: appearance(CommonEffect::OverLimit),
                bone: bone
                    .try_into()
                    .context("Over Limit effect bone exceeds u8")?,
                scale: profile.overlimit_scale,
            });
        }
        feedback.actors.push(controls);
        let expressions = !profile.expressions.is_empty();
        let rescue = battle::feedback::RescueFeedback {
            motion: (!profile.traits.body_motion_disabled)
                .then(|| motion(MotionRole::Hurt))
                .flatten(),
            expression: expressions.then(|| profile.expression_frames(|e| e.rescue)),
            appearance: appearance(CommonEffect::LethalRescue),
            sound: unison_ready,
        };
        feedback.breakfalls.push(if setup.contact_recovery {
            Some(battle::feedback::BreakfallFeedback {
                effect: appearance(CommonEffect::Breakfall),
                voice: voice!(contact_recovery),
                sound: sound(Sound::from(BattleCue::Backstep))?,
            })
        } else {
            None
        });
        feedback.rescues.push(rescue);
        Ok(())
    }
}

mod actions;
mod banks;
mod participants;
mod presentation;
mod victory;

use super::EncounterScene;
use resonance_battle::{ActorId, EffectAppearance, PreparedEffectModel};
use resonance_content::{
    battle_effect::SourceBank, battle_scene::document::Key as SceneKey,
    characters::Key as CharacterKey, items::Key as ItemKey,
};
type Weapons = Vec<Arc<WeaponDefinition>>;
type ExSources<'a> =
    BTreeMap<resonance_content::menu_data::ExEffect, &'a resonance_content::ex_skills::Key>;
type ResolveSound<'a> = dyn FnMut(Sound) -> Result<Option<Sound>> + 'a;

/// One allocation sequence owns all the descriptors emitted by a live
/// encounter or a detached preview. IDs do not escape this generation.
pub(super) struct Artwork<'a> {
    encounter: Option<&'a Assets>,
    pub(super) files: &'a resonance_content::prepared::Files,
    pub(super) cache: &'a model::EffectCache,
    pub(super) next: ResourceId,
    pub(super) models: Vec<RenderModel>,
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
    ) -> Vec<ResourceId> {
        part.layers
            .iter()
            .map(|layer| {
                let resource = self.resource();
                let skeleton = part
                    .layer_skeletons
                    .get(&layer.scene.resource)
                    .unwrap_or(&part.rig.skeleton);
                let mut model =
                    RenderModel::new(resource, skeleton, vec![render::sampled_layer(layer)]);
                model.weapon_style = style;
                self.models.push(model);
                resource
            })
            .collect()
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

struct PartySetup<'a> {
    rows: Vec<ActorRow<'a>>,
    event_bodies: BTreeMap<CharacterKey, (f32, Arc<resonance_battle::ModelDefinition>)>,
    ex_sources: ExSources<'a>,
    postures: Vec<battle::victory::PostureBinding>,
    performances: Vec<battle::victory::Performance>,
    colette_state: ColetteState,
    angel_progress: u32,
}

struct EnemySetup {
    enemies: Vec<battle::results::PreparedEnemy>,
    species_history: resonance_events::party::SpeciesHistory,
    passive_effects: Vec<resonance_battle::PassiveEffect>,
    level_difference: i8,
}

/// Keep the artwork paired with the primary resource at the point the
/// weapon is fitted. This includes props and temporary skill weapons.
#[derive(Default)]
struct PrimaryWeapons<'a>(Vec<(ResourceId, &'a battle_model::Weapon)>);

impl<'a> PrimaryWeapons<'a> {
    fn record(&mut self, weapons: &Weapons, source: &'a battle_model::Weapon) {
        if let Some(weapon) = weapons.iter().find(|w| w.slot == Some(WeaponSlot(0))) {
            self.0.push((weapon.primary_resource(), source));
        }
    }
}

struct ThrownWeapon {
    resource: ResourceId,
    model_slot: u8,
    owner: ActorId,
    variants: Arc<BTreeMap<ResourceId, PreparedEffectModel>>,
}
type PresentationEffects =
    BTreeMap<resonance_content::battle_enemy::document::EffectsKey, EffectResource>;
struct Banks {
    techniques: EffectResource,
    enemy_effects: BTreeMap<u8, EffectResource>,
    arte_scenes: SceneBanks,
    authored_effects: BTreeMap<resonance_content::action::EffectKey, EffectResource>,
    unison_scenes: SceneBanks<SceneKey>,
    presentation_effects: PresentationEffects,
    thrown_weapons: Vec<ThrownWeapon>,
}
/// One complete actor and its equipped components, prepared from the encounter snapshot.
pub struct PreparedPartyMember {
    pub loadout: battle::party::Loadout,
    pub character: resonance_content::characters::Key,
    pub actor: Actor,
    pub model: Option<Arc<ModelDefinition>>,
    equipment: BTreeMap<ItemKey, Weapons>,
    performances: Vec<battle::victory::Performance>,
    models: Vec<RenderModel>,
    render_trails: Vec<super::RenderTrail>,
    pub next_resource: ResourceId,
}

impl Assets {
    /// Props substitute artwork only. Keeping them outside the item map lets a
    /// subsequent equipment change restore the actual inventory weapon.
    fn select_costume_prop(
        &self,
        slot: usize,
        prepared: &mut PreparedPartyMember,
        random: &mut resonance_battle::Random,
    ) -> Result<Option<Vec<Arc<WeaponDefinition>>>> {
        let input = &self.party_actors[slot];
        let (Some(weapon), Some(rule)) = (&input.costume_weapon, &input.source.weapon_prop) else {
            return Ok(None);
        };
        if !random
            .next_u32()
            .is_multiple_of(u32::from(rule.one_in.get()))
        {
            return Ok(None);
        }
        let Some(body) = &mut prepared.model else {
            return Ok(None);
        };
        let mut output = self.artwork(prepared.next_resource);
        let profile = &self.party_profiles.member(&input.character)?.profile.body;
        let prop = input.rig(profile).equipment(&mut output, weapon, false)?;
        let member = &self.party.members[input.member];
        let body = Arc::make_mut(body);
        if let Some(equipped) = &member.equipment[EquipmentSlot::Weapon.index()] {
            let current = prepared
                .equipment
                .get(equipped)
                .context("equipped weapon is not prepared")?;
            body.weapons
                .retain(|weapon| !current.iter().any(|part| Arc::ptr_eq(weapon, part)));
        }
        body.weapons.extend(prop.iter().cloned());
        prepared.models.extend(output.models);
        prepared.render_trails.extend(output.render_trails);
        prepared.next_resource = output.next;
        Ok(Some(prop))
    }
}

/// One selected enemy instance with its body and carried artwork.
pub struct PreparedEnemyMember {
    pub actor: Actor,
    pub model: Option<Arc<ModelDefinition>>,
    pub next_resource: ResourceId,
    models: Vec<RenderModel>,
    render_trails: Vec<super::RenderTrail>,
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
    assets: &'a Assets,
    input: &'a super::assets::EnemyInput,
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
        let source = &self.captured.source;
        let profile = &self.rules.profile.body;
        let parts = &self.captured.preview.parts;
        let prepare = (|| {
            if entrance.is_some() {
                ensure!(
                    profile.traits.secondary_body_entry == source.secondary_body.is_some(),
                    "secondary body metadata is not prepared"
                );
            }
            let scene = &parts
                .first()
                .context(if entrance.is_some() {
                    "missing enemy body scene"
                } else {
                    "missing opponent body"
                })?
                .scene;
            let (motions, initial) = if let Some(entry) = entrance.as_mut() {
                let motions = &entry.input.motions;
                let initial = entry::initial_playback(
                    entry.random,
                    &entry.assets.party_profiles.entry,
                    profile,
                    actor.side,
                    motions,
                    (actor.hp, actor.equipment.max_hp),
                    false,
                )?;
                (motions.clone(), initial)
            } else {
                let motions = model::motions(output.files, scene, &source.body.skeleton)?;
                (motions, model::idle(self.idle()))
            };
            let setup = model::ModelSetup::new(resource, initial);
            Ok((
                model::body(
                    output.files,
                    &source.body,
                    scene,
                    profile,
                    motions,
                    actor,
                    setup,
                )?,
                scene,
            ))
        })();
        let (mut model, scene) = if entrance.is_some() {
            let Some(body) = output
                .files
                .diagnostics()
                .attempt("enemy body artwork", prepare)?
            else {
                return Ok((None, Vec::new()));
            };
            body
        } else {
            prepare?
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
        output.models.push(RenderModel::body(
            resource,
            &source.body.skeleton,
            parts,
            scene,
            profile,
        )?);
        if let Some(secondary) = &source.secondary_body
            && let Some(entry) = &mut entrance
        {
            let component = self.secondary(output, secondary, model.initial, entry.random)?;
            Arc::get_mut(&mut model)
                .context("enemy body shared before secondary body")?
                .weapons
                .push(component);
        }
        ensure!(
            variant == 0 || source.attachments.contains_key(&0),
            "enemy weapon variant has no equipped attachment"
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
                Arc::get_mut(&mut model)
                    .context("enemy body shared before attachment")?
                    .weapons
                    .push(weapon);
            }
        }
        let mut weapon_groups = Vec::new();
        if entrance.is_some()
            && let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                groups,
                ..
            }) = &self.rules.actions.policy.behavior
        {
            for group in groups {
                let mut weapons = Vec::new();
                for &(identity, WeaponSlot(slot)) in group {
                    use std::collections::btree_map::Entry;
                    let binding = equipped.entry((identity, slot));
                    let weapon = match binding {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => {
                            let variant = source
                                .weapon_variants
                                .get(&identity)
                                .context("enemy action weapon is not prepared")?;
                            let weapon = self
                                .weapon(output, slot, Some(variant))?
                                .context("enemy action weapon artwork is missing")?;
                            entry.insert(weapon)
                        }
                    };
                    weapons.push(Arc::clone(weapon));
                }
                weapon_groups.push(weapons);
            }
        }
        Ok((Some(model), weapon_groups))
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
        let skeleton = &self.captured.source.body.skeleton;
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
        ensure!(
            duration.is_finite() && duration > 0.,
            "invalid secondary body entry duration"
        );
        if resting && initial.frame == 0. {
            initial.frame = f32::from(random.next_u16()) % duration;
        }
        let layers = output.layers(&secondary.model, None);
        battle::weapon::secondary_body(
            output.files,
            secondary,
            &layers,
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
        let source = &self.captured.source;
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
            let mut weapon = battle::weapon::prepare(
                output.files,
                part,
                slot,
                bone,
                &layers,
                playback,
                animation,
            )?;
            weapon.initially_visible = self
                .rules
                .weapon_visibility
                .get(&slot)
                .is_none_or(|visibility| visibility.visible(self.spawn_index));
            Ok(Arc::new(weapon))
        })();
        if output.encounter.is_none() {
            return prepared.map(Some);
        }
        let Some(weapon) = output
            .files
            .diagnostics()
            .attempt("enemy attachment", prepared)?
        else {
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
        let difficulty = Difficulty::try_from(self.party.settings.preferences.battle_rank)?;
        let spawn = self
            .enemies
            .spawns
            .get(spawn_index)
            .context("missing enemy spawn")?;
        if let Some(reason) = &spawn.unsupported_reason {
            anyhow::bail!("{reason}");
        }
        let enemy = &self.enemies.resources[spawn.resource];
        let monster = &enemy.monster;
        let input = &self.enemy_inputs[spawn.resource];
        let definition = &input.definition;
        let stats = battle::enemy::statistics(
            monster
                .statistics
                .get(spawn.variant)
                .context("enemy statistics variant is not authored")?,
            difficulty,
        );
        let stats = stats.with_fixed_hp(definition.actions.policy.fixed_hp)?;
        let mut actor =
            battle::enemy::spawn(monster, definition, stats, spawn.variant, &self.recoil)?;
        if let Some(knowledge) = self.party.monsters.get(&enemy.monster_key) {
            actor.weakness_known |= knowledge.scanned || knowledge.weakness_known;
            actor.resistance_known |= knowledge.scanned || knowledge.resistance_known;
        }
        let mut output = self.artwork(first_resource);
        let (model, weapon_groups) = if let Some(captured) = &input.model {
            let art = EnemyArt {
                captured,
                rules: definition,
                spawn_index,
                effects: input.effects.as_deref(),
            };
            let entrance = Entrance {
                assets: self,
                input,
                spawn,
                random,
            };
            art.body(&mut output, &actor, resource, Some(entrance))?
        } else {
            (None, Vec::new())
        };
        Ok(PreparedEnemyMember {
            actor,
            model,
            next_resource: output.next,
            models: output.models,
            render_trails: output.render_trails,
            weapon_groups,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preparation borrows independently owned content and runtime resources."
    )]
    pub fn prepare_party_member(
        &self,
        menus: &MenuData,
        slot: usize,
        loadout: battle::party::Loadout,
        setup: battle::party::Setup,
        devils_arms_unlocked: bool,
        first_resource: ResourceId,
        victory: Option<&resonance_content::battle_victory::Performances>,
    ) -> Result<PreparedPartyMember> {
        let input = self.party_actors.get(slot).context("missing party input")?;
        let settings = self.party_profiles.member(&input.character)?;
        let profile = &settings.profile.body;
        let character = input.character.clone();
        let owner = &character;
        let party = &self.party;
        ensure!(
            party.formation.get(slot) == Some(owner),
            "missing battle character"
        );
        let current = party
            .members
            .get(input.member)
            .context("missing party member")?;
        let collider = settings.body_collider;
        let control = match party.settings.battle_controls[slot] {
            0 => resonance_battle::Control::Manual,
            1 => resonance_battle::Control::SemiAuto,
            2 => resonance_battle::Control::Auto,
            _ => anyhow::bail!("invalid battle control for slot {slot}"),
        };
        let mut actor =
            battle::party::actor(&loadout, current, control, setup.position, setup.heading)?;
        use resonance_events::battle::Rules;
        let rules = &party.battle_rules;
        let floor_bonus = |increase, decrease| {
            i8::from(rules.modifiers & increase != 0) - i8::from(rules.modifiers & decrease != 0)
        };
        actor.combat_adjustments = resonance_battle::CombatAdjustments {
            attack: rules.attack_adjustment,
            defense: rules.defense_adjustment,
            intelligence: rules.intelligence_adjustment,
            attack_quarters: floor_bonus(Rules::ATTACK_UP, Rules::ATTACK_DOWN),
            defense_eighths: floor_bonus(Rules::DEFENSE_UP, Rules::DEFENSE_DOWN),
            // Both floor flags reduce accuracy, even the one labelled as an increase.
            accuracy_quarters: u8::from(rules.modifiers & Rules::ACCURACY_UP != 0)
                + u8::from(rules.modifiers & Rules::ACCURACY_DOWN != 0),
        };
        collider.validate()?;
        actor.body.collider = Some(resonance_battle::Collider::standing(
            collider.radius,
            collider.height,
        ));
        // Project the battle-entry technique balance without changing the suspended party.
        actor.equipment.contact.technique_balance = current.activated_technique_balance(menus)?;
        actor.equipment.stats = loadout.battle_stats(
            &battle::party::native_formation(self.files.catalogue()?, &party.formation)?,
            devils_arms_unlocked,
            party.battles.kills.get(owner).copied().unwrap_or_default(),
        );
        battle::profile::apply(&self.recoil, profile, &mut actor)?;
        actor.control_slot = resonance_battle::ControllerPort::from_index(slot)?;
        // Guard recovery depends on position strategy and character identity, not formation slot.
        actor.guard.recovery_bonus = self
            .recoil
            .guard_recovery_bonus(current.strategy[2], owner)?;
        actor.guard.reduction = actor
            .guard
            .reduction
            .saturating_add(loadout.guard_reduction_bonus)
            .min(100);
        let rig = input.rig(profile);
        let mut output = self.artwork(first_resource);
        let mut body = None;
        if let Some(setup) = setup.model {
            let (prepared, render) = rig
                .body(&self.files, input.motions.clone(), &actor, setup)
                .with_context(|| format!("party body for character {character:?}"))?;
            body = Some(prepared);
            output.models.push(render);
        }
        let performances = if let (Some(victory), Some(model)) = (victory, &body) {
            let (prepared, performances) = battle::victory::prepare_with_motions(
                &self.files,
                victory,
                character.clone(),
                current.costume.clone(),
                model,
                input
                    .prepared_body
                    .as_ref()
                    .map(|body| body.victory_motions.as_ref()),
            )?;
            body = Some(prepared);
            performances
        } else {
            Vec::new()
        };
        let mut equipment = BTreeMap::new();
        if let Some(body) = &mut body {
            let body = Arc::get_mut(body).context("party body shared before attachment")?;
            if let Some(weapon) = &input.form_weapon {
                body.weapons
                    .extend(rig.equipment(&mut output, weapon, false)?);
            }
            if current.battle_form().is_none() {
                for (item, captured) in &input.equipment {
                    let Some((weapon, shield)) = attachment(captured) else {
                        // Keep the body's contact joints available across equipment swaps.
                        body.weapon_fallbacks
                            .clone_from(&input.source.body.attachments);
                        equipment.insert(item.clone(), Vec::new());
                        continue;
                    };
                    let weapons =
                        rig.equipment(&mut output, weapon, shield)
                            .with_context(|| {
                                format!("equipment item {item} for character {character:?}")
                            })?;
                    let slot = if shield {
                        EquipmentSlot::Arm
                    } else {
                        EquipmentSlot::Weapon
                    };
                    if current.equipment[slot.index()].as_ref() == Some(item) {
                        body.weapons.extend(weapons.iter().cloned());
                    }
                    equipment.insert(item.clone(), weapons);
                }
            }
        }
        Ok(PreparedPartyMember {
            loadout,
            character,
            actor,
            model: body,
            equipment,
            performances,
            models: output.models,
            render_trails: output.render_trails,
            next_resource: output.next,
        })
    }

    pub fn prepare(
        &self,
        menus: &MenuData,
        options: PrepareOptions,
        sound: impl FnMut(battle::voice::Sound) -> Result<Option<Sound>>,
    ) -> Result<Prepared> {
        self.prepare_with(menus, options, sound, |_| Ok(()))
    }

    /// Arrange participants before activation, retaining the prepared action and art bindings.
    #[cfg(feature = "test-support")]
    pub fn prepare_fixture(
        &self,
        menus: &MenuData,
        options: PrepareOptions,
        sound: impl FnMut(battle::voice::Sound) -> Result<Option<Sound>>,
        configure: impl FnOnce(
            &mut [(resonance_battle::Actor, resonance_battle::ActorSetup)],
        ) -> Result<()>,
    ) -> Result<Prepared> {
        self.prepare_with(menus, options, sound, configure)
    }

    fn prepare_with(
        &self,
        menus: &MenuData,
        options: PrepareOptions,
        mut sound: impl FnMut(battle::voice::Sound) -> Result<Option<Sound>>,
        configure: impl FnOnce(
            &mut [(resonance_battle::Actor, resonance_battle::ActorSetup)],
        ) -> Result<()>,
    ) -> Result<Prepared> {
        let party = &self.party;
        let settings = &self.enemies.settings;
        let style = battle::results::ResultStyle {
            play_music: settings.play_music,
            celebrate: settings.celebrate,
            victory_performance: settings.victory_performance,
        };
        // Reject unimplemented E7 damage/reward bits before preparing any
        // candidate resources, including caller-made Party values from tests.
        let initial_unison_full = party.initial_unison_full()?;
        let difficulty = Difficulty::try_from(party.settings.preferences.battle_rank)?;
        ensure!(
            !self.enemies.spawns.is_empty(),
            "battle has no enemy actors"
        );
        let table = &self.party_profiles;
        let catalogue = &self.catalogue;
        let tints = battle::effect_program::load_tints(&self.files)?;
        let mut random = Random::new(options.random_seed);
        let mut cosmetic_random = Random::new(!options.random_seed);
        let mut art = self.artwork(ResourceId(1));
        let common_id = art.resource();
        let techniques_id = art.resource();
        for cue in battle::audio::MENU_CUES {
            let _ = sound(battle::voice::Sound::Cue(cue))?;
        }
        use CommonEffect::*;
        let common = |effect: CommonEffect| EffectAppearance {
            resource: common_id,
            member: effect.raw(),
        };
        // Record each UI dependency as it is selected. Remaining entries are
        // consumed by actor, condition and lifecycle paths after this setup.
        let mut common_members = BTreeSet::from(
            [
                ItemUse,
                Defeat,
                Breakfall,
                LethalRescue,
                Revival,
                HolySong,
                Poison,
                OverLimit,
                OverLimitAura,
            ]
            .map(CommonEffect::raw),
        );
        let mut effect = |member: CommonEffect| {
            common_members.insert(member.raw());
            Some(common(member))
        };
        let mut feedback = battle::feedback::Feedback {
            captions: Arc::new(self.ui.captions.clone()),
            rescue_names: table.lethal_rescue_names.clone().into(),
            target_changed: sound(battle::voice::Sound::from(BattleCue::TargetChanged))?,
            result_advancement: effect(ResultAdvancement),
            result_advancement_sound: sound(Sound::from(BattleCue::ResultAdvancement))?,
            acquisition: effect(Acquisition),
            acquisition_sound: sound(Sound::from(BattleCue::Acquisition))?,
            takeoff: effect(TakeoffLanding),
            landing: effect(TakeoffLanding),
            skill_ready: effect(SkillReady),
            counter: effect(Counter),
            ..Default::default()
        };
        let mut team =
            self.prepare_party(menus, &options, &mut art, &mut cosmetic_random, &mut sound)?;
        self.temporary_weapons(&mut art, &mut team)?;
        let banks = self.prepare_banks(&mut art, &team, techniques_id, &mut feedback)?;
        let mut rows = team.rows;
        let colette_state = team.colette_state;
        let opposition = self.prepare_enemies(
            &options,
            &mut art,
            &mut rows,
            &banks.enemy_effects,
            &mut random,
            &mut cosmetic_random,
        )?;
        for row in &mut rows {
            if let Some(model) = &mut row.model {
                Arc::make_mut(model).tint[..3].copy_from_slice(&self.stage.actor_color[..3]);
            }
        }
        feedback.contact_art = tints.as_deref().map(|tints| {
            let (feedback, members) = battle::contact_feedback::prepare(tints, common_id);
            common_members.extend(members);
            feedback
        });
        let voices = battle::voice::Resolver::new(
            &self.files,
            table,
            self.enemy_inputs
                .iter()
                .map(|input| (input.slot, &input.definition.profile)),
        )?
        .with_colette_state(colette_state)
        .with_battle_forms(&party.members);
        let authored_motions = self.bind_motions(&mut rows)?;
        let item_policies = Arc::new(battle::items::policies(menus)?);
        let mut resources = Resources {
            files: &self.files,
            menus: Some(menus),
            enemies: &self.enemies.resources,
            recoil: &self.recoil,
            catalogue,
            projectiles: &self.projectiles,
            item_policies: item_policies.clone(),
            tints: tints.as_deref(),
            voices: &voices,
            common: EffectResource {
                bank: self.common_effects.clone(),
                resource: common_id,
                members: common_members.into_iter().collect(),
                models: BTreeMap::new(),
            },
            techniques: banks.techniques,
            authored_effects: banks.authored_effects,
            actions: &self.actions,
            authored_motions: &authored_motions,
            unison_scenes: banks.unison_scenes,
            enemy_effects: banks.enemy_effects,
            arte_scenes: banks.arte_scenes,
            definitions: Default::default(),
            prepared: Default::default(),
            feedback: &mut feedback,
            spells: BTreeMap::new(),
            sound: &mut sound,
        };

        self.bind_actions(&mut rows, &mut resources, &options, difficulty)?;
        let (ids, sources): (Vec<_>, Vec<_>) =
            rows.iter().map(|row| (row.id, row.source())).unzip();
        let accessories =
            self.accessories(&mut art, &rows, colette_state != ColetteState::Normal)?;
        let (defense_system, hosted_participants) = self.bosses(&rows, &mut resources)?;
        let unison = self.prepare_unison(&rows, &team.ex_sources, &mut resources)?;
        let ambient_effect = self.ambient_effect(&mut art, &mut resources.prepared)?;
        let mut party_roster = Vec::new();
        let mut equipment = BTreeMap::new();
        let mut entry_choices = Vec::new();
        let mut hover_bobbing = Vec::new();
        let mut event_bosses = Vec::new();
        for row in &mut rows {
            let actor = row.id;
            entry_choices.push(resonance_battle::EntryChoice {
                actor,
                strategy: row.strategy,
            });
            if row.profile.traits.hover_bobbing {
                hover_bobbing.push(actor);
            }
            match &mut row.owner {
                Owner::Party(member) => {
                    party_roster.push((actor, member.input.character.clone()));
                    for (item, weapons) in std::mem::take(&mut member.equipment) {
                        equipment.insert((actor, menus.item_ui_handle(&item)?), weapons);
                    }
                }
                Owner::Enemy { input, .. } => {
                    if let Some(hold) = input.definition.actions.policy.event_hp_hold {
                        event_bosses.push((actor, hold));
                    }
                }
            }
        }
        let characters: Vec<_> = party_roster.iter().map(|(_, key)| key.clone()).collect();
        let (enemy_presentations, enemy_conversations) = self.enemy_openings(
            &rows,
            &ids,
            &sources,
            &banks.presentation_effects,
            &mut resources,
        )?;
        let effect_banks =
            self.compile_effects(&resources.prepared, banks.thrown_weapons, resources.sound)?;
        self.entry_voice(
            &rows,
            opposition.level_difference,
            &mut cosmetic_random,
            &mut resources,
        )?;
        let bindings = resources.definitions;
        let action_resources = resources.prepared;
        let unison_ready = sound(Sound::from(BattleCue::Acquisition))?;
        feedback.unison_ready = unison_ready;
        feedback.overlimit_sound = unison_ready;
        for row in &mut rows {
            row.prepare_control(difficulty)?;
            row.prepare_feedback(&voices, common_id, unison_ready, &mut feedback, &mut sound)?;
        }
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
                .map(|_| self.defense_system.camera_yaw_limits),
        };
        let items_forbidden = self
            .enemy_inputs
            .iter()
            .any(|input| input.definition.actions.policy.items_forbidden);
        let mut enabled = command::enabled_rows(
            settings.escape_restricted || party.battle_rules.coliseum,
            options.story,
        ) & !party.battle_rules.disabled_commands;
        if items_forbidden || party.battle_rules.coliseum {
            enabled &= !command::Command::Items.mask();
        }
        if let Some(tints) = &tints {
            feedback.recovery_tint = Some(tints.actors.recovery[..3].try_into().unwrap());
        }
        let (mut items, item_feedback) = battle::items::prepare(
            &voices,
            tints.as_deref(),
            rows.iter().map(|row| {
                (
                    row.source(),
                    row.model.as_deref(),
                    row.profile,
                    row.quick_item,
                )
            }),
            common_id,
            item_policies,
            &mut sound,
        )?;
        if items_forbidden {
            items.actors.fill(None);
        }
        feedback.items = Some(item_feedback);
        use resonance_content::menu_data::ex_effect;
        if let Some(&key) = team.ex_sources.get(&ex_effect::SELF_CURE) {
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
            tints.as_deref(),
        )?;
        let head_anchors = self.head_anchors(&rows)?;
        let elemental_variants = self.elemental_variants(&rows)?;
        let (model_definitions, participants) = rows
            .into_iter()
            .map(|row| (row.model, (row.actor, row.setup)))
            .unzip();
        let mut core =
            resonance_battle::PreparedBattle::new(participants, bindings, random.state())?
                .with_formation_count(self.setup.formations()?.len())?
                .with_enemy_presentations(enemy_presentations)?
                .with_enemy_conversations(enemy_conversations)?
                .with_hosted_participants(hosted_participants)?
                .with_entry_choices(entry_choices)?
                .with_arena_boundary()
                .with_stun_sound(sound(Sound::from(BattleCue::StunChirp))?)
                .with_hover_bobbing(hover_bobbing)?
                .with_unison_gauge(
                    party.unison_gauge,
                    enabled & command::Command::Unison.mask() != 0,
                    initial_unison_full,
                )?
                .with_grade_rank(difficulty)
                .with_items(items)?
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
        let mut lifecycle = battle::lifecycle::Lifecycle::new(Some(command::Setup::new(
            ids[..self.party_actors.len()].to_vec(),
            enabled,
            core.initial_actors(),
            party.battle_rules.coliseum,
        )?));
        core = core.with_escape(battle::escape::prepare(
            &voices,
            ids.iter().copied().zip(sources.iter().cloned()),
            party,
            menus,
            enabled & command::Command::Escape.mask() != 0,
            opposition.level_difference,
            &mut sound,
        )?);
        let learning_members = battle::learning::read_inputs(
            catalogue.clone(),
            menus,
            party,
            core.initial_actors(),
            &party_roster,
            team.angel_progress,
        )?;
        core = core.with_technique_learning_members(learning_members)?;
        core = core.with_overlimit_boost(options.overlimit_boost);
        feedback.death = Some(battle::death::feedback(
            &voices, &sources, party, common_id, &mut sound,
        )?);
        feedback.contact_audio = Some(battle::contact_audio::prepare(
            &voices, &sources, &mut sound,
        )?);

        let (groups, victory_voices) =
            self.victory_audio(&characters, &sources, &voices, &mut sound)?;
        let results = battle::results::Setup {
            enemies: opposition.enemies,
            species_history: opposition.species_history,
            formation_drops: self.enemies.formation_drops.clone(),
            level_difference: opposition.level_difference,
            actors: party_roster,
            formation: self.setup.formation()?.clone(),
            formation_count: self.setup.formations()?.len(),
            hunting_symbol: options.hunting_symbol.clone(),
            style,
            lineups: self.lineups.clone(),
            fixed_result_view: self.stage.fixed_result_view,
            story: options
                .story
                .try_into()
                .context("negative battle story progress")?,
            colette_state,
            victory_story_flags: options.victory_story_flags,
            devils_arms_unlocked: options.devils_arms_unlocked,
            groups,
            performances: team.performances,
            postures: team.postures,
            victory_voices,
        };
        let mut core = core.finish()?;
        core.set_diagnostics(self.files.diagnostics().clone());
        let model_player = resonance_battle::Models::new(
            core.actors(),
            model_definitions,
            equipment,
            self.files.diagnostics().clone(),
        )?;
        core.set_models(model_player);
        if let Some(plan) = &self.events {
            ensure!(
                event_bosses.len() == 1,
                "battle event requires one held boss"
            );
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
            event_bodies: team.event_bodies,
            models: art.models,
            accessories,
            effects,
            effect_banks,
            feedback,
            poison_effect: common(Poison),
            holy_song_effect: common(HolySong),
            stun_particle,
            head_anchors,
            ambient_effect,
            passive_effects: opposition.passive_effects,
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
