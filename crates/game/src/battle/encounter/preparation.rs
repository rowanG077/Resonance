//! Prepare one complete generation without changing the suspended session.
use super::{Assets, Prepared, RenderModel, assets::EquipmentKind, render, resources::Resources};
use crate::battle::lifecycle::victory_selection::{ColetteState, VictoryGroupId};
use crate::battle::model::MotionRole;
use crate::battle::party::Character;
use crate::battle::{self, EffectResource, command, entry, model};
use anyhow::{Context, Result, ensure};
use resonance_battle::{Difficulty, ResourceId, Sound, WeaponDefinition};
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
    conversation: &resonance_content::battle_enemy::HealthConversation<
        resonance_content::characters::Key,
        A,
    >,
    sources: &[model::ModelSource],
    ids: &[resonance_battle::ActorId],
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
    let party_speaker = |character: &resonance_content::characters::Key| {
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
    let lines = branch
        .lines
        .iter()
        .map(|line| {
            let speaker = line
                .speaker
                .as_ref()
                .map_or(Some(owner), party_speaker)
                .context("conversation speaker is missing")?;
            Ok(resonance_battle::EnemyConversationLine {
                speaker: ids[speaker],
                sound: voice(&sources[speaker], line.voice.sound.as_ref())?,
                ticks: line.voice.ticks,
            })
        })
        .collect::<Result<Vec<_>>>()?;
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

pub(super) struct Handles {
    resource: ResourceId,
}
impl Handles {
    pub(super) fn new(first_resource: ResourceId) -> Self {
        Self {
            resource: first_resource,
        }
    }

    pub(super) fn resource(&mut self) -> ResourceId {
        let id = self.resource;
        self.resource.0 += 1;
        id
    }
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

pub(super) struct EquipmentAttachments {
    pub models: Vec<RenderModel>,
    render_trails: Vec<super::RenderTrail>,
    pub weapons: Vec<Arc<resonance_battle::WeaponDefinition>>,
}

/// Body, attachment and material bindings shared by combat and detached previews.
pub(super) struct PartyArt<'a> {
    pub files: &'a resonance_content::prepared::Files,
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
            part.uv_offsets.resize(part.scene.materials.len(), [0.; 4]);
            for (offset, material) in part.uv_offsets.iter_mut().zip(&part.scene.materials) {
                for (stage, binding) in [&material.color, &material.multiply]
                    .into_iter()
                    .enumerate()
                {
                    if binding.as_ref().is_some_and(|b| b.texture == texture) {
                        offset[stage * 2 + 1] += f32::from(self.frame) / 4.;
                    }
                }
            }
        }
    }
}

impl Assets {
    fn native_role(&self, owner: &resonance_content::characters::Key) -> Result<Option<Character>> {
        Ok(self
            .files
            .catalogue::<resonance_content::characters::Entry>()?
            .get(owner)?
            .native_role)
    }
    fn arte_handle(&self, key: &resonance_content::arte::document::Key) -> Result<u16> {
        Ok(u16::try_from(self.catalogue.entries().resolve(key)?)?)
    }
    fn prepare_finishers(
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
        let finishers = &self.party_profiles.member(owner)?.finishers;
        for rule in finishers {
            if rule
                .event_flag
                .is_some_and(|flag| !options.event_flags.contains(&flag))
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
                    let blocked = unless_equipped
                        .as_ref()
                        .and_then(|(other, weapon)| {
                            self.party_actors
                                .iter()
                                .position(|actor| &actor.character == other)
                                .map(|index| {
                                    ActorId::from_index(index).map(|id| (id, weapon.clone()))
                                })
                        })
                        .transpose()?;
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

    fn prepare_weapon(
        &self,
        attachment: battle_profile::WeaponAttachment,
        profile: &battle_profile::ProfileBody,
        source: &battle_model::Party,
        weapon: &battle_model::Weapon,
        shield: bool,
        handles: &mut Handles,
    ) -> Result<EquipmentAttachments> {
        PartyArt {
            files: &self.files,
            profile,
            source,
        }
        .equipment(attachment, weapon, shield, handles, |resource, trail| {
            render::weapon_trail(
                self.files.diagnostics(),
                resource,
                trail,
                true,
                self.common_effects.as_deref(),
                None,
            )
        })
    }
}

impl PartyArt<'_> {
    pub(super) fn body(
        &self,
        motions: BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
        actor: &resonance_battle::Actor,
        setup: model::ModelSetup,
    ) -> Result<(Arc<resonance_battle::ModelDefinition>, RenderModel)> {
        let source = self.source;
        let profile = self.profile;
        let resource = setup.resource;
        let scene = source.parts.first().context("missing party body scene")?;
        let body = model::body(
            self.files,
            &source.body,
            scene,
            profile,
            motions,
            actor,
            setup,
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
        let render = RenderModel::body(resource, &source.body.skeleton, parts, scene, profile)?;
        Ok((body, render))
    }

    pub(super) fn equipment(
        &self,
        attachment: battle_profile::WeaponAttachment,
        weapon: &battle_model::Weapon,
        shield: bool,
        handles: &mut Handles,
        mut prepare_trail: impl FnMut(
            ResourceId,
            &battle_model::Trail,
        ) -> Result<Option<super::RenderTrail>>,
    ) -> Result<EquipmentAttachments> {
        let attachment = battle::weapon::equipment_attachment(attachment, shield);
        let slots = battle::weapon::slots(attachment, weapon.parts.keys().copied());
        let playback = battle::weapon::playback(attachment);
        let mut prepared = EquipmentAttachments {
            models: Vec::new(),
            render_trails: Vec::new(),
            weapons: Vec::new(),
        };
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
            let resources = render_weapon_layers(
                part,
                *self
                    .profile
                    .weapon_styles
                    .get(usize::from(slot))
                    .context("missing weapon style")?,
                handles,
                &mut prepared.models,
            );
            let definition = battle::weapon::prepare(
                self.files,
                part,
                slot,
                bone,
                &resources,
                playback,
                weapon.uv_animation.get(&part_index),
            )?;
            let resource = definition.primary_resource();
            prepared.weapons.push(definition);
            if let Some(trail) = weapon.trails.get(&part_index)
                && let Some(render) = prepare_trail(resource, trail)?
            {
                prepared.render_trails.push(render);
            }
        }
        if shield {
            ensure!(
                prepared.weapons.len() == 1 && prepared.weapons[0].slot == Some(WeaponSlot(1)),
                "prepared shield has no attachment"
            );
        }
        Ok(prepared)
    }
}

pub(super) struct ActorRow<'a> {
    actor: resonance_battle::Actor,
    weapon_groups: Vec<Weapons>,
    profile: &'a battle_profile::ProfileBody,
    actions: Option<super::resources::PartyActions>,
    strategy: resonance_battle::TargetPolicy,
    quick_item: bool,
    extended_overlimit: bool,
    pub(super) source: model::ModelSource,
    pub(super) model: Option<Arc<resonance_battle::ModelDefinition>>,
    setup: resonance_battle::ActorSetup,
}

impl ActorRow<'_> {
    fn prepare_control(&mut self, inputs: &Assets, difficulty: Difficulty) -> Result<()> {
        self.setup.size = self.profile.size;
        self.setup.overlimit_gain = self.profile.overlimit_gain;
        self.setup.extended_overlimit = self.extended_overlimit;
        self.setup.wait_for_defeat_animation = self.profile.traits.wait_for_defeat_animation;
        self.setup.knockout_expression = self.profile.knockout_expression();
        self.setup.stationary_defeat =
            self.profile.death_motion == 0 && !self.profile.traits.retain_defeated_body;
        let party = &inputs.party;
        let table = &inputs.party_profiles;
        let catalogue = &inputs.catalogue;
        let ActorRow {
            profile,
            actions,
            source,
            model: artwork,
            setup,
            ..
        } = self;
        setup.decision = Some(resonance_battle::DecisionDefinition {
            idle_ticks: u32::from(profile.idle_ticks),
            idle_variation: u32::from(profile.idle_variation),
        });
        let model = artwork.as_deref();
        let enemy = matches!(source, model::ModelSource::Enemy(_));
        if let Some(model) = model {
            let motion =
                battle::model::common_motion(Some(model), battle::model::MotionRole::Revival);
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
        if let model::ModelSource::Party(character) = source {
            let member = party.member(character).context("missing party actor")?;
            setup.battle_form = member.battle_form().is_some();
            let guard = member.special_guard();
            let actions = actions.as_ref().context("missing party actions")?;
            let techniques = &actions.techniques;
            setup.techniques =
                battle::control::techniques(catalogue, character, guard, techniques)?;
            setup.disabled_techniques = member
                .disabled_techniques
                .iter()
                .map(|key| Ok(techniques.get(&inputs.arte_handle(key)?).copied()))
                .collect::<Result<Vec<_>>>()?
                .into_iter()
                .flatten()
                .collect();
            setup.companion = Some(battle::companion::prepare(table, member)?);
            let definition =
                battle::control::party(profile, actions.normals, battle::control::motions(model));
            if let Some(guard) = guard {
                setup.special_guard = techniques.get(&inputs.arte_handle(guard)?).copied();
            }
            if let Some(form) = member.battle_form() {
                ensure!(setup.special_guard.is_some(), "missing form guard");
                for link in &form.overlimit_links {
                    if member.level < link.minimum_level {
                        continue;
                    }
                    let handle = |key| inputs.arte_handle(key).map(TechniqueId);
                    let trigger = if link.after.is_empty() {
                        MartialTrigger::Replace(
                            link.replace.iter().map(handle).collect::<Result<_>>()?,
                        )
                    } else {
                        MartialTrigger::FollowUp {
                            after: link.after.iter().map(handle).collect::<Result<_>>()?,
                            hold_attack: link.hold_attack,
                        }
                    };
                    setup.martial_finishers.push(MartialFinisher {
                        trigger,
                        output: *techniques
                            .get(&inputs.arte_handle(&link.finisher)?)
                            .context("missing form finisher")?,
                        learn_on_victory: None,
                    });
                }
            }
            setup.control = Some(Arc::new(definition));
        }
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
        let ActorRow {
            setup,
            profile,
            source,
            model: artwork,
            ..
        } = self;
        let mut controls = if let model::ModelSource::Party(character) = &*source {
            battle::feedback::ActorFeedback {
                acquisition_motion: model::common_motion(
                    artwork.as_deref(),
                    model::MotionRole::Acquisition,
                ),
                acquisition_voice: voices.select(
                    source.clone(),
                    |v| v.acquisition.clone(),
                    &mut sound,
                )?,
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
                technique_command: voices.select(
                    source.clone(),
                    |v| v.technique_command.clone(),
                    &mut sound,
                )?,
                aid_received: voices.select(
                    source.clone(),
                    |v| v.aid_received.clone(),
                    &mut sound,
                )?,
                healing_target_lost: voices.select(
                    source.clone(),
                    |v| v.healing_target_lost.clone(),
                    &mut sound,
                )?,
                taunt: voices.select(source.clone(), |v| v.taunt.clone(), &mut sound)?,
                charge: voices.select_original(source.clone(), |v| v.charge.clone(), &mut sound)?,
                charge_failed: voices.select_original(
                    source.clone(),
                    |v| v.charge_failed.clone(),
                    &mut sound,
                )?,
                backstep: sound(Sound::from(BattleCue::Backstep))?,
                knockdown: sound(Sound::from(BattleCue::Knockdown))?,
            }
        } else {
            setup.enemy_victory_voice =
                voices.select(source.clone(), |v| v.enemy_victory.clone(), &mut sound)?;
            if !profile.traits.suppress_victory_motion && !profile.traits.body_motion_disabled {
                setup.enemy_victory_motion =
                    model::common_motion(artwork.as_deref(), MotionRole::EnemyVictory)
                        .or_else(|| model::common_motion(artwork.as_deref(), MotionRole::Taunt));
            }
            Default::default()
        };
        ensure!(
            profile.overlimit_scale.is_finite() && profile.overlimit_scale >= 0.,
            "invalid Over Limit effect scale"
        );
        if let Some(model) = artwork {
            let bone = model
                .skeleton
                .bone(&profile.overlimit_bone)
                .with_context(|| {
                    format!("Over Limit joint {:?} is missing", profile.overlimit_bone)
                })?;
            controls.overlimit = Some(battle::feedback::OverLimitFeedback {
                appearance: resonance_battle::EffectAppearance {
                    resource: common_id,
                    member: CommonEffect::OverLimit.raw(),
                },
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
                .then(|| model::common_motion(artwork.as_deref(), MotionRole::Hurt))
                .flatten(),
            expression: expressions.then(|| profile.expression_frames(|e| e.rescue)),
            appearance: resonance_battle::EffectAppearance {
                resource: common_id,
                member: CommonEffect::LethalRescue.raw(),
            },
            sound: unison_ready,
        };
        feedback.breakfalls.push(if setup.contact_recovery {
            Some(battle::feedback::BreakfallFeedback {
                effect: resonance_battle::EffectAppearance {
                    resource: common_id,
                    member: CommonEffect::Breakfall.raw(),
                },
                voice: voices.select(source.clone(), |v| v.contact_recovery.clone(), &mut sound)?,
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
use resonance_battle::{ActorId, EffectAppearance, PreparedEffectModel, Random};
use resonance_content::{
    battle_effect::SourceBank, battle_scene::document::Key as SceneKey,
    characters::Key as CharacterKey, items::Key as ItemKey,
};
type Weapons = Vec<Arc<WeaponDefinition>>;
type SkillWeapons = BTreeMap<(CharacterKey, u16), Weapons>;
type UnisonWeapons = BTreeMap<usize, BTreeMap<(SceneKey, bool), Weapons>>;
type ExSources<'a> =
    BTreeMap<resonance_content::menu_data::ExEffect, &'a resonance_content::ex_skills::Key>;
type ResolveSound<'a> = dyn FnMut(Sound) -> Result<Option<Sound>> + 'a;

struct Artwork<'a> {
    files: &'a resonance_content::prepared::Files,
    cache: &'a model::EffectCache,
    handles: Handles,
    models: Vec<RenderModel>,
    render_trails: Vec<super::RenderTrail>,
}

impl<'a> Artwork<'a> {
    fn new(
        files: &'a resonance_content::prepared::Files,
        cache: &'a model::EffectCache,
        first: ResourceId,
    ) -> Self {
        Self {
            files,
            cache,
            handles: Handles::new(first),
            models: Vec::new(),
            render_trails: Vec::new(),
        }
    }
}

struct PartySetup<'a> {
    rows: Vec<ActorRow<'a>>,
    event_bodies: BTreeMap<CharacterKey, (f32, Arc<resonance_battle::ModelDefinition>)>,
    equipment: Vec<BTreeMap<ItemKey, Weapons>>,
    primary_weapons: Vec<PrimaryWeapons<'a>>,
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
    owner: usize,
    variants: Arc<BTreeMap<ResourceId, PreparedEffectModel>>,
}
type PresentationEffects =
    BTreeMap<resonance_content::battle_enemy::document::EffectsKey, EffectResource>;
type SceneBanks<K> = BTreeMap<K, EncounterScene<Option<EffectResource>>>;
struct Banks {
    techniques: EffectResource,
    enemy_effects: BTreeMap<u8, EffectResource>,
    arte_scenes: SceneBanks<resonance_battle::ArteScene>,
    authored_effects: BTreeMap<resonance_content::action::EffectKey, EffectResource>,
    unison_scenes: SceneBanks<SceneKey>,
    presentation_effects: PresentationEffects,
    thrown_weapons: Vec<ThrownWeapon>,
}
/// One complete actor and its equipped components, prepared from the encounter snapshot.
pub struct PreparedPartyMember {
    pub loadout: battle::party::Loadout,
    pub character: resonance_content::characters::Key,
    pub actor: resonance_battle::Actor,
    pub model: Option<Arc<resonance_battle::ModelDefinition>>,
    equipment:
        BTreeMap<resonance_content::items::Key, Vec<Arc<resonance_battle::WeaponDefinition>>>,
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
        let mut handles = Handles::new(prepared.next_resource);
        let mut prop = self.prepare_weapon(
            input.weapon_attachment,
            &self.party_profiles.member(&input.character)?.profile.body,
            &input.source,
            weapon,
            false,
            &mut handles,
        )?;
        let member = self
            .party
            .member(&input.character)
            .context("missing party member")?;
        let body = Arc::make_mut(body);
        if let Some(equipped) = &member.equipment[EquipmentSlot::Weapon.index()] {
            let current = prepared
                .equipment
                .get(equipped)
                .context("equipped weapon is not prepared")?;
            body.weapons
                .retain(|weapon| !current.iter().any(|part| Arc::ptr_eq(weapon, part)));
        }
        body.weapons.extend(prop.weapons.iter().cloned());
        prepared.models.append(&mut prop.models);
        prepared.render_trails.append(&mut prop.render_trails);
        prepared.next_resource = handles.resource;
        Ok(Some(prop.weapons))
    }
}

/// One selected enemy instance with its body and carried artwork.
pub struct PreparedEnemyMember {
    pub actor: resonance_battle::Actor,
    pub model: Option<Arc<resonance_battle::ModelDefinition>>,
    pub next_resource: ResourceId,
    models: Vec<RenderModel>,
    render_trails: Vec<super::RenderTrail>,
    weapon_groups: Vec<Vec<Arc<WeaponDefinition>>>,
}

/// Enemy attachments include carried weapons and parts of the visible body.
pub(super) struct EnemyArt<'a> {
    pub files: &'a resonance_content::prepared::Files,
    pub source: &'a battle_model::Enemy,
    pub rules: &'a resonance_content::battle_enemy::rules::Rules,
    pub spawn_index: usize,
}

impl EnemyArt<'_> {
    pub(super) fn attachment(
        &self,
        slot: u8,
        part: &battle_model::ModelPart,
        animation: Option<&battle_model::AttachmentAnimation>,
        handles: &mut Handles,
        models: &mut Vec<RenderModel>,
    ) -> Result<Arc<WeaponDefinition>> {
        let style = *self
            .rules
            .profile
            .weapon_styles
            .get(usize::from(slot))
            .context("missing enemy weapon style")?;
        let resources = render_weapon_layers(part, style, handles, models);
        let bone = *self
            .source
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
                resonance_battle::WeaponPlayback::Local(resonance_battle::Playback {
                    clip: clip.resource_slot,
                    frame: 0.,
                    rate: 0.5,
                    repeat: true,
                })
            });
        let mut weapon = battle::weapon::prepare(
            self.files, part, slot, bone, &resources, playback, animation,
        )?;
        Arc::get_mut(&mut weapon)
            .context("enemy attachment shared before initialization")?
            .initially_visible = self
            .rules
            .weapon_visibility
            .get(&slot)
            .is_none_or(|visibility| visibility.visible(self.spawn_index));
        Ok(weapon)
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
        let mut actor = battle::enemy::actor(
            monster,
            &definition.profile.body,
            definition.body_collider,
            definition.guard_recovery_bonus,
            stats,
            &self.recoil,
        )?;
        if let Some(knowledge) = self.party.monsters.get(&enemy.monster_key) {
            actor.weakness_known |= knowledge.scanned || knowledge.weakness_known;
            actor.resistance_known |= knowledge.scanned || knowledge.resistance_known;
        }
        for change in battle::enemy_stage::changes(definition, spawn.variant) {
            actor.body.scale += change.scale_delta;
        }
        let motions = &input.motions;
        let mut model = input
            .model
            .as_ref()
            .map(|captured| {
                let source = &captured.source;
                let body = (|| {
                    ensure!(
                        definition.profile.traits.secondary_body_entry
                            == source.secondary_body.is_some(),
                        "secondary body metadata is not prepared"
                    );
                    let scene = &captured
                        .preview
                        .parts
                        .first()
                        .context("missing enemy body scene")?
                        .scene;
                    model::body(
                        &self.files,
                        &source.body,
                        scene,
                        &definition.profile.body,
                        motions.clone(),
                        &actor,
                        model::ModelSetup {
                            resource,
                            initial: entry::initial_playback(
                                random,
                                &self.party_profiles.entry,
                                &definition.profile.body,
                                actor.side,
                                motions,
                                (actor.hp, actor.equipment.max_hp),
                                false,
                            )?,
                            suppress_root_translation: [false; 3],
                        },
                    )
                })();
                self.files.diagnostics().attempt("enemy body artwork", body)
            })
            .transpose()?
            .flatten();
        let mut handles = Handles::new(first_resource);
        let mut models = Vec::new();
        let mut render_trails = Vec::new();
        let mut weapon_groups = Vec::new();
        if let (Some(model), Some(captured)) = (&mut model, &input.model) {
            let source = &captured.source;
            let mut body_parts = render::enemy_body_parts(
                &captured.preview.parts,
                source.body_variant,
                spawn.texture_variant,
            )?;
            if let Some(secondary) = &source.secondary_body {
                body_parts.retain(|part| {
                    !secondary
                        .model
                        .layers
                        .iter()
                        .any(|layer| layer.scene.mesh == part.scene.mesh)
                });
            }
            models.push(RenderModel::body(
                resource,
                &source.body.skeleton,
                body_parts,
                &captured
                    .preview
                    .parts
                    .first()
                    .context("missing enemy body")?
                    .scene,
                &definition.profile.body,
            )?);
            if let Some(secondary) = &source.secondary_body {
                let primary = secondary
                    .model
                    .layers
                    .first()
                    .context("secondary body has no layers")?;
                let attachment = primary
                    .attached_to
                    .as_ref()
                    .map(|name| {
                        source
                            .body
                            .skeleton
                            .bones
                            .iter()
                            .position(|bone| &bone.name == name)
                            .map(|bone| bone as u16)
                            .context("secondary body attachment is absent")
                    })
                    .transpose()?;
                let idle = if definition.profile.initial_motion_override != 0 {
                    definition.profile.initial_motion_override
                } else {
                    definition.profile.initial_motion
                };
                let resting = model.initial.clip == u16::from(idle);
                let clip = if resting {
                    if definition.profile.initial_motion_override != 0 {
                        u16::from(definition.profile.initial_motion_override)
                    } else {
                        secondary.motion_offset
                    }
                } else {
                    model
                        .initial
                        .clip
                        .checked_add(secondary.motion_offset)
                        .context("secondary body entry clip overflow")?
                };
                let duration = primary
                    .scene
                    .clips
                    .iter()
                    .find(|motion| motion.resource_slot == clip)
                    .context("secondary body entry motion is absent")?
                    .duration_seconds
                    * resonance_content::animation::FRAME_HZ;
                ensure!(
                    duration.is_finite() && duration > 0.,
                    "invalid secondary body entry duration"
                );
                let initial = resonance_battle::Playback {
                    clip,
                    frame: if resting && model.initial.frame == 0. {
                        f32::from(random.next_u16()) % duration
                    } else {
                        model.initial.frame
                    },
                    ..model.initial
                };
                let mut secondary_models = Vec::new();
                let resources = render_weapon_layers(
                    &secondary.model,
                    Default::default(),
                    &mut handles,
                    &mut secondary_models,
                );
                for render in &mut secondary_models {
                    render.weapon_style = None;
                }
                let component = battle::weapon::secondary_body(
                    &self.files,
                    secondary,
                    &resources,
                    attachment,
                    initial,
                    definition.profile.aerial_guard_motion,
                )?;
                Arc::get_mut(model)
                    .context("enemy body shared before secondary body")?
                    .weapons
                    .push(component);
                models.extend(secondary_models);
            }
            ensure!(
                spawn.weapon_variant == 0 || source.attachments.contains_key(&0),
                "enemy weapon variant has no equipped attachment"
            );
            let art = EnemyArt {
                files: &self.files,
                source,
                rules: definition,
                spawn_index,
            };
            let mut prepare_weapon = |slot,
                                      part: &battle_model::ModelPart,
                                      trail: Option<&battle_model::Trail>,
                                      animation: Option<&battle_model::AttachmentAnimation>|
             -> Result<Option<Arc<WeaponDefinition>>> {
                let mut render = Vec::new();
                let prepared = art.attachment(slot, part, animation, &mut handles, &mut render);
                let Some(weapon) = self
                    .files
                    .diagnostics()
                    .attempt("enemy attachment", prepared)?
                else {
                    return Ok(None);
                };
                let resource = weapon.primary_resource();
                models.extend(render);
                if let Some(trail) = trail
                    && let Some(render) = render::weapon_trail(
                        self.files.diagnostics(),
                        resource,
                        trail,
                        false,
                        self.common_effects.as_deref(),
                        input.effects.as_deref(),
                    )?
                {
                    render_trails.push(render);
                }
                Ok(Some(weapon))
            };
            let mut prepared_weapons = BTreeMap::new();
            for (&slot, base_part) in &source.attachments {
                let (part, trail, animation) = if slot == 0 && spawn.weapon_variant != 0 {
                    let variant = source
                        .weapon_variants
                        .get(&spawn.weapon_variant)
                        .context("enemy weapon variant is not prepared")?;
                    (
                        &variant.model,
                        variant.trail.as_ref(),
                        variant.animation.as_ref(),
                    )
                } else {
                    (
                        base_part,
                        source.trails.get(&slot),
                        source.uv_animation.get(&slot),
                    )
                };
                if let Some(weapon) = prepare_weapon(slot, part, trail, animation)? {
                    prepared_weapons.insert((slot, slot), Arc::clone(&weapon));
                    Arc::get_mut(model)
                        .context("enemy body shared before attachment")?
                        .weapons
                        .push(weapon);
                }
            }
            if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                groups,
                ..
            }) = &definition.actions.policy.behavior
            {
                for group in groups {
                    let mut weapons = Vec::new();
                    for &(identity, resonance_battle::WeaponSlot(slot)) in group {
                        if let std::collections::btree_map::Entry::Vacant(entry) =
                            prepared_weapons.entry((identity, slot))
                        {
                            let variant = source
                                .weapon_variants
                                .get(&identity)
                                .context("enemy action weapon is not prepared")?;
                            let weapon = prepare_weapon(
                                slot,
                                &variant.model,
                                variant.trail.as_ref(),
                                variant.animation.as_ref(),
                            )?
                            .context("enemy action weapon artwork is missing")?;
                            entry.insert(weapon);
                        }
                        weapons.push(Arc::clone(&prepared_weapons[&(identity, slot)]));
                    }
                    weapon_groups.push(weapons);
                }
            }
        }
        Ok(PreparedEnemyMember {
            actor,
            model,
            next_resource: handles.resource,
            models,
            render_trails,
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
        let actor = battle::party::prepare_actor(
            &self.recoil,
            menus,
            &self.party,
            slot,
            &loadout,
            setup.position,
            setup.heading,
            devils_arms_unlocked,
            profile,
            settings.body_collider,
            &battle::party::native_formation(self.files.catalogue()?, &self.party.formation)?,
        )?;
        let mut models = Vec::new();
        let mut body = None;
        let source = &input.source;
        if let Some(setup) = setup.model {
            let (prepared, render) = PartyArt {
                files: &self.files,
                profile,
                source,
            }
            .body(input.motions.clone(), &actor, setup)
            .with_context(|| format!("party body for character {character:?}"))?;
            body = Some(prepared);
            models.push(render);
        }
        let current = self
            .party
            .member(&character)
            .context("missing party member")?;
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
        let mut handles = Handles::new(first_resource);
        let mut render_trails = Vec::new();
        let mut equipment = BTreeMap::new();
        if let Some(body) = &mut body {
            let body = Arc::get_mut(body).context("party body shared before attachment")?;
            if let Some(weapon) = &input.form_weapon {
                let mut component = self.prepare_weapon(
                    settings.combat.weapon_attachment,
                    profile,
                    source,
                    weapon,
                    false,
                    &mut handles,
                )?;
                models.append(&mut component.models);
                render_trails.append(&mut component.render_trails);
                body.weapons.append(&mut component.weapons);
            }
            for (item, &kind) in &input.equipment {
                if matches!(kind, EquipmentKind::NonvisualWeapon) {
                    // Keep the body's contact joints available across equipment swaps.
                    body.weapon_fallbacks.clone_from(&source.body.attachments);
                    equipment.insert(item.clone(), Vec::new());
                    continue;
                }
                let shield = matches!(kind, EquipmentKind::Shield);
                let weapon = self
                    .weapons
                    .get(item)
                    .context("missing selected weapon descriptor")?;
                let component = self.prepare_weapon(
                    input.weapon_attachment,
                    profile,
                    source,
                    weapon,
                    shield,
                    &mut handles,
                );
                let mut component = component.with_context(|| {
                    format!("equipment item {item} for character {character:?}")
                })?;
                models.append(&mut component.models);
                render_trails.append(&mut component.render_trails);
                let slot = if shield {
                    EquipmentSlot::Arm
                } else {
                    EquipmentSlot::Weapon
                };
                if current.equipment[slot.index()].as_ref() == Some(item) {
                    body.weapons.extend(component.weapons.iter().cloned());
                }
                equipment.insert(item.clone(), component.weapons);
            }
        }
        Ok(PreparedPartyMember {
            loadout,
            character,
            actor,
            model: body,
            equipment,
            performances,
            models,
            render_trails,
            next_resource: handles.resource,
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
        let style = battle::results::ResultStyle {
            play_music: self.enemies.settings.play_music,
            celebrate: self.enemies.settings.celebrate,
            victory_performance: self.enemies.settings.victory_performance,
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
        let mut art = Artwork::new(&self.files, &self.effect_models, ResourceId(1));
        let common_id = art.handles.resource();
        let techniques_id = art.handles.resource();
        for cue in battle::audio::MENU_CUES {
            let _ = sound(battle::voice::Sound::Cue(cue))?;
        }
        let common = |member: CommonEffect| EffectAppearance {
            resource: common_id,
            member: member.raw(),
        };
        let mut feedback = battle::feedback::Feedback {
            captions: Arc::new(self.ui.captions.clone()),
            rescue_names: table.lethal_rescue_names.clone().into(),
            target_changed: sound(battle::voice::Sound::from(BattleCue::TargetChanged))?,
            result_advancement: Some(common(CommonEffect::ResultAdvancement)),
            result_advancement_sound: sound(Sound::from(BattleCue::ResultAdvancement))?,
            acquisition: Some(common(CommonEffect::Acquisition)),
            acquisition_sound: sound(Sound::from(BattleCue::Acquisition))?,
            takeoff: Some(common(CommonEffect::TakeoffLanding)),
            landing: Some(common(CommonEffect::TakeoffLanding)),
            skill_ready: Some(common(CommonEffect::SkillReady)),
            counter: Some(common(CommonEffect::Counter)),
            ..Default::default()
        };
        let mut common_members = BTreeSet::from(
            [
                CommonEffect::ItemUse,
                CommonEffect::Acquisition,
                CommonEffect::Defeat,
                CommonEffect::Breakfall,
                CommonEffect::TakeoffLanding,
                CommonEffect::LethalRescue,
                CommonEffect::ResultAdvancement,
                CommonEffect::Revival,
                CommonEffect::HolySong,
                CommonEffect::Poison,
                CommonEffect::OverLimit,
                CommonEffect::OverLimitAura,
                CommonEffect::Counter,
                CommonEffect::SkillReady,
            ]
            .map(CommonEffect::raw),
        );

        let mut team =
            self.prepare_party(menus, &options, &mut art, &mut cosmetic_random, &mut sound)?;
        let (unison_weapons, skill_weapons) = self.temporary_weapons(&mut art, &mut team)?;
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
            costumes: party
                .members
                .iter()
                .map(|member| (&member.character, &member.costume))
                .collect(),
            enemies: &self.enemies.resources,
            recoil: &self.recoil,
            catalogue,
            party_null_motions: self
                .party_actors
                .iter()
                .map(|actor| (actor.character.clone(), &actor.source.null_motions))
                .collect(),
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
            skill_weapons,
            prepared: Default::default(),
            feedback: &mut feedback,
            spells: BTreeMap::new(),
            sound: &mut sound,
        };

        let mut bindings = self.bind_actions(&mut rows, &mut resources, &options, difficulty)?;
        let ids = (0..rows.len())
            .map(resonance_battle::ActorId::from_index)
            .collect::<Result<Vec<_>>>()?;

        let accessories =
            self.accessories(&mut art, &rows, &ids, colette_state != ColetteState::Normal)?;
        let (defense_system, hosted_participants) = self.bosses(&rows, &ids, &mut resources)?;
        let unison = self.prepare_unison(
            &rows,
            &ids,
            &unison_weapons,
            &team.ex_sources,
            &mut resources,
            &mut bindings,
        )?;
        let ambient_effect = self.ambient_effect(&mut art.handles, &mut resources.prepared)?;
        let party_roster: Vec<_> = self
            .party_actors
            .iter()
            .zip(&ids)
            .map(|(input, &id)| (id, input.character.clone()))
            .collect();
        let characters: Vec<_> = party_roster
            .iter()
            .map(|(_, character)| character.clone())
            .collect();

        let equipment = team
            .equipment
            .into_iter()
            .zip(&ids)
            .flat_map(|(items, &id)| {
                items
                    .into_iter()
                    .map(move |(item, weapons)| Ok(((id, menus.item_ui_handle(&item)?), weapons)))
            })
            .collect::<Result<_>>()?;
        let sources: Vec<_> = rows.iter().map(|row| row.source.clone()).collect();
        let (enemy_presentations, enemy_conversations) = self.enemy_openings(
            &rows,
            &ids,
            &sources,
            &banks.presentation_effects,
            &mut resources,
        )?;
        let effect_banks = self.compile_effects(
            &resources.prepared,
            banks.thrown_weapons,
            &ids,
            resources.sound,
        )?;
        self.entry_voice(
            &rows,
            &ids,
            opposition.level_difference,
            &mut cosmetic_random,
            &mut resources,
        )?;
        let action_resources = resources.prepared;
        let entry_choices = rows
            .iter()
            .zip(&ids)
            .map(|(row, &actor)| resonance_battle::EntryChoice {
                actor,
                strategy: row.strategy,
            })
            .collect();
        let unison_ready = sound(Sound::from(BattleCue::Acquisition))?;
        feedback.unison_ready = unison_ready;
        feedback.overlimit_sound = unison_ready;
        for row in &mut rows {
            row.prepare_control(self, difficulty)?;
            row.prepare_feedback(&voices, common_id, unison_ready, &mut feedback, &mut sound)?;
        }
        let camera_leader = entry::camera_leader(
            rows.iter()
                .take(self.party_actors.len())
                .map(|row| row.actor.control),
        );
        let camera = resonance_battle::CameraDefinition {
            leader: ids[camera_leader],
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
            self.enemies.settings.escape_restricted || party.battle_rules.coliseum,
            options.story,
        ) & !party.battle_rules.disabled_commands;
        if items_forbidden || party.battle_rules.coliseum {
            enabled &= !command::Command::Items.mask();
        }
        let hover_bobbing = rows
            .iter()
            .zip(&ids)
            .filter_map(|(row, &id)| row.profile.traits.hover_bobbing.then_some(id))
            .collect();
        if let Some(tints) = &tints {
            feedback.recovery_tint = Some(tints.actors.recovery[..3].try_into().unwrap());
        }
        let (mut items, item_feedback) = battle::items::prepare(
            &voices,
            tints.as_deref(),
            rows.iter().map(|row| {
                (
                    row.source.clone(),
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
            let event_bosses = self
                .enemies
                .spawns
                .iter()
                .enumerate()
                .filter_map(|(index, spawn)| {
                    self.enemy_inputs[spawn.resource]
                        .definition
                        .actions
                        .policy
                        .event_hp_hold
                        .map(|hold| (ids[self.party_actors.len() + index], hold))
                })
                .collect::<Vec<_>>();
            ensure!(
                event_bosses.len() == 1,
                "battle event requires one held boss"
            );
            lifecycle =
                lifecycle.with_events(plan.clone(), party.clone(), event_bosses[0], &core)?;
        }
        let field_music = match &options.field {
            Some(key) => self
                .files
                .catalogue::<resonance_content::field::document::Definition>()?
                .get(key)?
                .battle_music
                .as_ref(),
            None => None,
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
            poison_effect: common(CommonEffect::Poison),
            holy_song_effect: common(CommonEffect::HolySong),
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

fn render_weapon_layers(
    part: &battle_model::ModelPart,
    style: battle_profile::WeaponStyle,
    handles: &mut Handles,
    models: &mut Vec<RenderModel>,
) -> Vec<ResourceId> {
    part.layers
        .iter()
        .map(|layer| {
            let resource = handles.resource();
            let skeleton = part
                .layer_skeletons
                .get(&layer.scene.resource)
                .unwrap_or(&part.rig.skeleton);
            let mut layer = layer.clone();
            layer.attached_to = None;
            layer.animation = None;
            models.push(RenderModel {
                resource,
                skeleton: skeleton.clone(),
                parts: vec![layer],
                instances: render::RenderInstances::Fixed(1),
                lit: true,
                texture_channels: vec![],
                suppressed_nodes: BTreeSet::new(),
                weapon_style: Some(style),
                target_anchor: None,
            });
            resource
        })
        .collect()
}

#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod tests;
