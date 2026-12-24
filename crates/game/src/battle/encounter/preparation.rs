//! Prepare one complete generation without changing the suspended session.
use super::{Assets, Prepared, RenderModel, assets::EquipmentKind, render, resources::Resources};
use crate::battle::lifecycle::victory_selection::{ColetteState, VictoryGroupId};
use crate::battle::model::MotionRole;
use crate::battle::party::Character;
use crate::battle::{self, EffectResource, command, entry, model};
use anyhow::{Context, Result, ensure};
use resonance_battle::TechniqueId;
use resonance_battle::WeaponSlot;
use resonance_battle::{Difficulty, ResourceId, Sound, SpellChargeDefinition, WeaponDefinition};
use resonance_content::{
    battle_effect::declaration::Declaration, battle_model, battle_profile, menu_data::MenuData,
    model_preview::PreviewPart,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::BattleCue;
use symphonia_constants::BattleSequenceId;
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
    let mut handles = Handles::new(ResourceId(0));
    let resource = handles.resource();
    let mut models = Vec::new();
    let bank = render::scene_bank(
        files,
        source,
        resource,
        || handles.resource(),
        &mut models,
        &Default::default(),
    )?;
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
    Ok((effects, render, models))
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

/// Thrown weapons occupy a model slot in the resident or stored skill bank.
pub(super) fn thrown_weapon(role: Option<Character>) -> Option<(Option<u16>, u8)> {
    const CRIMSON_DEVASTATION: u16 = 261;
    match role {
        Some(Character::Colette) => Some((None, 0)),
        Some(Character::Presea) => Some((Some(CRIMSON_DEVASTATION), 14)),
        _ => None,
    }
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
        Ok(u16::try_from(
            self.files
                .catalogue::<resonance_content::arte::document::Entry>()?
                .resolve(key)?,
        )?)
    }
    fn prepare_finishers(
        &self,
        owner: &resonance_content::characters::Key,
        options: &PrepareOptions,
        techniques: &BTreeMap<u16, battle::ActionKey>,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use resonance_battle::{
            ActorId, CastReplacement, CastReplacementTrigger, MartialFinisher, MartialTrigger,
        };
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
        character: Option<Character>,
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
        .equipment(character, weapon, shield, handles, |resource, trail| {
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
        character: Option<Character>,
        weapon: &battle_model::Weapon,
        shield: bool,
        handles: &mut Handles,
        mut prepare_trail: impl FnMut(
            ResourceId,
            &battle_model::Trail,
        ) -> Result<Option<super::RenderTrail>>,
    ) -> Result<EquipmentAttachments> {
        // Sheena's four card attachments share two prepared model parts.
        let slots: Vec<_> = if character == Some(Character::Sheena) && !shield {
            (0..4).map(|slot| (slot, slot / 2)).collect()
        } else {
            weapon.parts.keys().map(|&part| (part, part)).collect()
        };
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
            let playback = (character == Some(Character::Genis)).then(battle::weapon::owner_linked);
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
            let role = inputs
                .native_role(character)?
                .filter(|_| !setup.battle_form);
            let guard = table
                .member(character)?
                .special_guard
                .as_ref()
                .filter(|_| !setup.battle_form)
                .map(|guard| &guard.arte);
            let actions = actions.as_ref().context("missing party actions")?;
            let techniques = &actions.techniques;
            setup.arte_chain_limit =
                matches!(role, Some(Character::Zelos | Character::Kratos)).then_some(3);
            setup.techniques = battle::control::techniques(
                &inputs.files,
                catalogue,
                character,
                guard,
                techniques,
            )?;
            setup.disabled_techniques = member
                .disabled_techniques
                .iter()
                .map(|key| Ok(techniques.get(&inputs.arte_handle(key)?).copied()))
                .collect::<Result<Vec<_>>>()?
                .into_iter()
                .flatten()
                .collect();
            setup.companion = Some(battle::companion::prepare(table, role, member)?);
            let mut definition =
                battle::control::party(profile, actions.normals, battle::control::motions(model));
            definition.shortcuts = member
                .shortcuts
                .iter()
                .map(|key| {
                    key.as_ref()
                        .map(|key| inputs.arte_handle(key).map(TechniqueId))
                        .transpose()
                })
                .collect::<Result<Vec<_>>>()?
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid shortcut count"))?;
            if let Some(form) = member.battle_form() {
                setup.special_guard = Some(
                    *techniques
                        .get(&inputs.arte_handle(&form.guard)?)
                        .context("missing form guard")?,
                );
                for link in &form.overlimit_links {
                    setup.overlimit_links.push(resonance_battle::OverlimitLink {
                        after: link
                            .after
                            .iter()
                            .map(|key| inputs.arte_handle(key).map(TechniqueId))
                            .collect::<Result<_>>()?,
                        finisher: TechniqueId(inputs.arte_handle(&link.finisher)?),
                        hold_attack: link.hold_attack,
                    });
                }
            } else if let Some(guard) = guard {
                setup.special_guard = techniques.get(&inputs.arte_handle(guard)?).copied();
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
            self.native_role(&input.character)?,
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
        let enemy_slot = u8::try_from(spawn.resource)?;
        let definition = &self.enemy_definitions[&enemy_slot];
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
        let mut model = self
            .enemy_models
            .get(&enemy_slot)
            .map(|(captured, motions)| {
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
        if let Some(model) = &mut model {
            let captured = &self.enemy_models[&enemy_slot].0;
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
                        self.enemy_effects.get(&enemy_slot).map(Arc::as_ref),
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
        let original = self.native_role(&character)?;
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
                let mut component =
                    self.prepare_weapon(None, profile, source, weapon, false, &mut handles)?;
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
                let component =
                    self.prepare_weapon(original, profile, source, weapon, shield, &mut handles);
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
        let victory = &self.victory;
        let mut random = resonance_battle::Random::new(options.random_seed);
        let mut cosmetic_random = resonance_battle::Random::new(!options.random_seed);
        let mut handles = Handles {
            resource: ResourceId(1),
        };
        let common_id = handles.resource();
        let techniques_id = handles.resource();
        for cue in battle::audio::MENU_CUES {
            let _ = sound(battle::voice::Sound::Cue(cue))?;
        }
        let mut models = Vec::new();
        let mut render_trails = Vec::new();
        let mut rows = Vec::new();
        let mut bindings = battle::ActionDefinitions::default();
        let mut feedback = battle::feedback::Feedback {
            captions: Arc::new(self.ui.captions.clone()),
            target_changed: sound(battle::voice::Sound::from(BattleCue::TargetChanged))?,
            result_advancement: Some(resonance_battle::EffectAppearance {
                resource: common_id,
                member: CommonEffect::ResultAdvancement.raw(),
            }),
            result_advancement_sound: sound(Sound::from(BattleCue::ResultAdvancement))?,
            acquisition: Some(resonance_battle::EffectAppearance {
                resource: common_id,
                member: CommonEffect::Acquisition.raw(),
            }),
            acquisition_sound: sound(Sound::from(BattleCue::Acquisition))?,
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
        let mut performances = Vec::new();
        // A transformed Colette uses the form's voice and rig, even after gaining wings.
        let colette_transformed = self.party_actors.iter().any(|a| {
            a.form_unison.is_some()
                && self
                    .native_role(&a.character)
                    .is_ok_and(|role| role == Some(Character::Colette))
        });
        let angel_progress =
            u32::try_from(options.colette_state).context("negative Colette state")?;
        let colette_state = if colette_transformed {
            ColetteState::Normal
        } else {
            ColetteState::from(angel_progress)
        };
        let colette_has_wings = colette_state != ColetteState::Normal;
        let [_, presea_recovered] = options.victory_story_flags;
        let mut prepared_equipment = BTreeMap::new();
        let mut costume_weapons = BTreeMap::new();
        let mut event_bodies = BTreeMap::new();
        let mut postures = Vec::new();
        let mut ex_sources = BTreeMap::new();
        for (slot, input) in self.party_actors.iter().enumerate() {
            let character = input.character.clone();
            let original = self.native_role(&character)?;
            let profile = &table.member(&character)?.profile.body;
            let member = party.member(&character).context("missing party member")?;
            let native_role = original;
            let original = original.filter(|_| member.battle_form().is_none());
            let loadout = battle::party::loadout(menus, member, original)?;
            for key in member.equipped_ex(&menus.ex_skills) {
                for &effect in &menus.ex_skills.skills[key].effects {
                    ex_sources.entry(effect).or_insert(key);
                }
            }
            let motions = &input.motions;
            let initial = self.files.diagnostics().attempt(
                "party entry pose",
                entry::initial_playback(
                    &mut cosmetic_random,
                    &table.entry,
                    profile,
                    resonance_battle::Side::Party,
                    motions,
                    (i32::from(member.hp), loadout.attributes.max_hp),
                    member.ailments.petrified,
                )
                .with_context(|| format!("initial playback for character {character:?}")),
            )?;
            let resource = handles.resource();
            let setup = battle::party::Setup {
                position: input.position,
                heading: 0.,
                model: initial.map(|initial| model::ModelSetup {
                    resource,
                    initial,
                    suppress_root_translation: [false; 3],
                }),
            };
            let mut prepared = self.prepare_party_member(
                menus,
                slot,
                loadout,
                setup,
                options.devils_arms_unlocked,
                handles.resource,
                style.celebrate.then_some(victory),
            )?;
            if let Some(weapons) =
                self.select_costume_prop(slot, &mut prepared, &mut cosmetic_random)?
            {
                costume_weapons.insert(slot, weapons);
            }
            if let Some(eyes) = original.and_then(|role| {
                resonance_content::appearance::forced_face(role.into(), options.colette_state)
            }) && let Some(model) = &mut prepared.model
            {
                Arc::make_mut(model).forced_eye_frame = Some(eyes);
            }
            handles.resource = prepared.next_resource;
            // Keep the story model's own face, costume and equipped weapons.
            // Its clips are bound from the event scripts after preparation.
            let native_body = if let Some((source, profile)) = input.event_body.as_deref() {
                let mut actor = prepared.actor.clone();
                actor.body.scale = profile.model_scale;
                let setup = model::ModelSetup {
                    resource: handles.resource(),
                    initial: prepared
                        .model
                        .as_ref()
                        .context("missing battle form model")?
                        .initial,
                    suppress_root_translation: [false; 3],
                };
                let (mut native, body) = PartyArt {
                    files: &self.files,
                    profile,
                    source,
                }
                .body(BTreeMap::new(), &actor, setup)?;
                for (slot, shield) in [(0, false), (5, true)] {
                    if let Some(weapon) = member.equipment[slot]
                        .as_ref()
                        .and_then(|item| self.weapons.get(item))
                    {
                        let component = self.prepare_weapon(
                            native_role,
                            profile,
                            source,
                            weapon,
                            shield,
                            &mut handles,
                        )?;
                        models.extend(component.models);
                        Arc::make_mut(&mut native).weapons.extend(component.weapons);
                    }
                }
                event_bodies.insert(character.clone(), (profile.model_scale, native));
                models.push(body);
                models.last_mut()
            } else if member.battle_form().is_some() {
                None
            } else {
                prepared
                    .models
                    .iter_mut()
                    .find(|body| body.resource == resource)
            };
            if let Some(body) = native_body {
                CostumeDetails::new(native_role, &options.event_flags).apply(body);
            }
            prepared.actor.neutral_portrait = match original {
                Some(Character::Colette) => colette_state == ColetteState::Sealed,
                Some(Character::Presea) => !presea_recovered,
                _ => false,
            };
            if original == Some(Character::Colette) && colette_has_wings {
                prepared.actor.body.center_offset[1] += COLETTE_WING_CENTER_RISE;
            }
            if self.events.is_some() && native_role == Some(Character::Kratos) {
                prepared.actor.availability = resonance_battle::ActorAvailability::Absent;
            }
            models.append(&mut prepared.models);
            render_trails.append(&mut prepared.render_trails);
            let strategy = table.target_strategy(&character, member.strategy[0])?;
            let member = prepared;
            for performance in member.performances {
                for (_, event) in performance.timeline.iter().flatten() {
                    if let Some(cue) = event.sound() {
                        sound(cue)?.context("victory sound is unavailable")?;
                    }
                }
                performances.push(performance);
            }
            prepared_equipment.extend(
                member
                    .equipment
                    .into_iter()
                    .map(|(item, weapons)| ((slot, item), weapons)),
            );
            postures.push(battle::victory::prepare_posture(
                &self.files,
                member.character.clone(),
                member.model.as_deref(),
            )?);
            let spell_charge = member
                .loadout
                .spell_charge
                .then_some(SpellChargeDefinition {
                    automatic: original != Some(Character::Genis),
                    enabled: true,
                });
            rows.push(ActorRow {
                actor: member.actor,
                profile,
                actions: None,
                strategy,
                quick_item: member.loadout.quick_item,
                extended_overlimit: member.loadout.extended_overlimit,
                source: model::ModelSource::Party(character.clone()),
                model: member.model,
                setup: resonance_battle::ActorSetup {
                    floating_backstep: original == Some(Character::Colette) && colette_has_wings,
                    spell_charge,
                    aerial_spells: member.loadout.aerial_spells,
                    ..Default::default()
                },
            });
        }
        let mut unison_weapons = BTreeMap::new();
        let native_unison_scenes: BTreeSet<_> = self
            .unison
            .combinations
            .iter()
            .filter(|row| self.scenes.contains_key(&row.scene))
            .filter_map(|row| {
                row.native
                    .and_then(|native| BattleSequenceId::try_from(native.scene).ok())
                    .map(|sequence| (row.scene.clone(), sequence))
            })
            .filter(|(_, original)| {
                matches!(
                    original,
                    BattleSequenceId::PowBlade
                        | BattleSequenceId::PowDevastation
                        | BattleSequenceId::PowSpear
                )
            })
            .collect();
        for (scene_key, original) in native_unison_scenes {
            let scene = &self
                .scenes
                .get(&scene_key)
                .with_context(|| format!("uncaptured native Unison scene {scene_key}"))?
                .choreography;
            let single = scene
                .weapon
                .as_ref()
                .context("missing combination weapon")?;
            let mut weapon = single.clone();
            if original == BattleSequenceId::PowBlade {
                // Pow Blade equips the same hammer in both of Lloyd's hands.
                let part = weapon
                    .parts
                    .get(&0)
                    .context("missing Pow Blade hammer")?
                    .clone();
                weapon.parts.insert(1, part);
                if let Some(trail) = weapon.trails.get(&0).cloned() {
                    weapon.trails.insert(1, trail);
                }
                if let Some(animation) = weapon.uv_animation.get(&0).cloned() {
                    weapon.uv_animation.insert(1, animation);
                }
            }
            for (slot, input) in self.party_actors.iter().enumerate() {
                let native_role = self.native_role(&input.character)?;
                let (owner, prop) = match &input.form_unison {
                    Some(tracks) if tracks.get(&scene_key).is_some_and(|track| track.role == 0) => {
                        (None, single)
                    }
                    None if matches!(
                        (original, native_role),
                        (BattleSequenceId::PowBlade, Some(Character::Lloyd))
                            | (BattleSequenceId::PowDevastation, Some(Character::Presea))
                            | (
                                BattleSequenceId::PowSpear,
                                Some(Character::Zelos | Character::Kratos)
                            )
                    ) =>
                    {
                        (native_role, &weapon)
                    }
                    _ => continue,
                };
                let mut prepared = self.prepare_weapon(
                    owner,
                    rows[slot].profile,
                    &input.source,
                    prop,
                    false,
                    &mut handles,
                )?;
                models.append(&mut prepared.models);
                render_trails.append(&mut prepared.render_trails);
                unison_weapons
                    .entry(slot)
                    .or_insert_with(BTreeMap::new)
                    .insert((scene_key.clone(), original.raw()), prepared.weapons);
            }
        }
        let mut skill_weapons = BTreeMap::new();
        for (&catalogue, selected) in &self.skill_scenes {
            let Some(weapon) = &selected.choreography.weapon else {
                continue;
            };
            for (slot, input) in self.party_actors.iter().enumerate() {
                if !input.native_skills.contains(&catalogue) {
                    continue;
                }
                let mut prepared = self.prepare_weapon(
                    self.native_role(&input.character)?,
                    rows[slot].profile,
                    &input.source,
                    weapon,
                    false,
                    &mut handles,
                )?;
                models.append(&mut prepared.models);
                render_trails.append(&mut prepared.render_trails);
                skill_weapons.insert((input.character.clone(), catalogue), prepared.weapons);
            }
        }
        let mut technique_models = BTreeMap::new();
        // Party and enemy spells share this resident model bank.
        for (&slot, part) in self
            .technique_effects
            .iter()
            .filter_map(|bank| bank.art.as_ref())
            .flat_map(|art| &art.models)
        {
            let resource = handles.resource();
            if let Some((model, render)) =
                render::effect_model(&self.files, part, resource, false, &self.effect_models)?
            {
                technique_models.insert(slot, model);
                models.push(render);
            }
        }
        // Both thrown-weapon callbacks copy the owner's current primary weapon.
        // Prepare inventory variants too, so the existing effect binding follows swaps.
        let mut thrown_weapons = Vec::new();
        for (slot, input) in self.party_actors.iter().enumerate() {
            if input.form_unison.is_some() || rows[slot].model.is_none() {
                continue;
            }
            let Some((skill, model_slot)) = thrown_weapon(self.native_role(&input.character)?)
            else {
                continue;
            };
            if skill.is_some_and(|id| !input.native_skills.contains(&id)) {
                continue;
            }
            let mut variants = BTreeMap::new();
            let mut prepare_variant =
                |weapons: &[Arc<WeaponDefinition>], artwork: &battle_model::Weapon| -> Result<()> {
                    let Some(weapon) = weapons
                        .iter()
                        .find(|weapon| weapon.slot == Some(WeaponSlot(0)))
                    else {
                        return Ok(());
                    };
                    let part = artwork
                        .parts
                        .get(&0)
                        .context("thrown primary weapon artwork is missing")?;
                    if let Some((model, render)) = render::effect_model(
                        &self.files,
                        part,
                        handles.resource(),
                        true,
                        &self.effect_models,
                    )? {
                        variants.insert(weapon.primary_resource(), model);
                        models.push(render);
                    }
                    Ok(())
                };
            for ((owner, item), weapons) in &prepared_equipment {
                if *owner == slot && !weapons.is_empty() {
                    prepare_variant(weapons, &self.weapons[item])?;
                }
            }
            if let (Some(weapons), Some(art)) = (costume_weapons.get(&slot), &input.costume_weapon)
            {
                prepare_variant(weapons, art)?;
            }
            // A temporary weapon such as Pow Devastation's hammer is visible to
            // the same equipment binding while the scene is running.
            for ((key, _), weapons) in unison_weapons.get(&slot).into_iter().flatten() {
                prepare_variant(
                    weapons,
                    self.scenes[key]
                        .choreography
                        .weapon
                        .as_ref()
                        .context("temporary Unison weapon artwork is missing")?,
                )?;
            }
            for ((owner, id), weapons) in &skill_weapons {
                if owner == &input.character {
                    prepare_variant(
                        weapons,
                        self.skill_scenes[id]
                            .choreography
                            .weapon
                            .as_ref()
                            .context("temporary skill weapon artwork is missing")?,
                    )?;
                }
            }
            thrown_weapons.push((skill, model_slot, slot, variants));
        }
        let hammer_effect = technique_models.contains_key(&HAMMER_MODEL).then_some(
            resonance_battle::EffectAppearance {
                resource: techniques_id,
                member: TechniqueEffect::Hammer.raw(),
            },
        );
        feedback.hammer = hammer_effect;
        let mut enemy_banks = BTreeMap::new();
        let mut passive_effects = Vec::new();
        for (&enemy, definition) in &self.enemy_definitions {
            let bank = self.enemy_effects.get(&enemy);
            let resource = handles.resource();
            let mut prepared = BTreeMap::new();
            for (&slot, part) in bank
                .into_iter()
                .filter_map(|bank| bank.art.as_ref())
                .flat_map(|art| &art.models)
            {
                let model_resource = handles.resource();
                if let Some((model, render)) = render::effect_model(
                    &self.files,
                    part,
                    model_resource,
                    false,
                    &self.effect_models,
                )? {
                    prepared.insert(slot, model);
                    models.push(render);
                }
            }
            let mut members: BTreeSet<_> = definition
                .profile
                .passive_effects
                .iter()
                .map(|effect| effect.program)
                .collect();
            members.extend(definition.profile.idle_effect.map(|effect| effect.program));
            members.extend(
                definition
                    .profile
                    .movement_effect
                    .map(|effect| effect.program),
            );
            if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                effect,
                ..
            }) = &definition.actions.policy.behavior
            {
                members.insert(*effect);
            }
            if let Some((model, _)) = self.enemy_models.get(&enemy) {
                members.extend(model.source.uv_animation.iter().filter_map(
                    |(&slot, animation)| {
                        animation
                            .effect_every_ticks
                            .is_some()
                            .then_some(u16::from(slot))
                    },
                ));
                if model.source.weapon_variants.values().any(|variant| {
                    variant
                        .animation
                        .as_ref()
                        .is_some_and(|animation| animation.effect_every_ticks.is_some())
                }) {
                    members.insert(0);
                }
            }
            enemy_banks.insert(
                enemy,
                EffectResource {
                    bank: bank.cloned(),
                    resource,
                    members: members.into_iter().collect(),
                    models: prepared,
                },
            );
        }
        // Aliases retain the same captured bank. Allocate render resources only once per bank.
        let mut prepared_banks = BTreeMap::new();
        let mut prepare_scene =
            |bank: &Arc<resonance_content::battle_effect::SourceBank>| -> Result<EffectResource> {
                let id = Arc::as_ptr(bank);
                if let Some(prepared) = prepared_banks.get(&id) {
                    return Ok(EffectResource::clone(prepared));
                }
                let prepared = render::scene_bank(
                    &self.files,
                    bank,
                    handles.resource(),
                    || handles.resource(),
                    &mut models,
                    &self.effect_models,
                )?;
                prepared_banks.insert(id, prepared.clone());
                Ok(prepared)
            };
        let mut prepare_native =
            |scenes: &BTreeMap<_, super::EncounterScene<_>>| -> Result<BTreeMap<_, _>> {
                scenes
                    .iter()
                    .map(|(&id, scene)| Ok((id, scene.map_bank(&mut prepare_scene)?)))
                    .collect()
            };
        let spell_scenes = prepare_native(&self.spell_scenes)?;
        let skill_scenes = prepare_native(&self.skill_scenes)?;
        let authored_effects = self
            .authored_effects
            .iter()
            .map(|(id, bank)| Ok((id.clone(), prepare_scene(bank)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        let unison_scenes = self
            .scenes
            .iter()
            .map(|(key, scene)| {
                Ok((
                    key.clone(),
                    scene.map_bank(|bank| bank.as_ref().map(&mut prepare_scene).transpose())?,
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let presentation_effects = self
            .presentation_effects
            .iter()
            .map(|(key, bank)| Ok((key.clone(), prepare_scene(bank)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        let thrown_weapons = thrown_weapons
            .into_iter()
            .map(|(skill, model_slot, slot, variants)| {
                let resource = if let Some(id) = skill {
                    let bank = &skill_scenes
                        .get(&id)
                        .context("equipped-weapon skill scene is not prepared")?
                        .bank;
                    ensure!(
                        !bank.models.contains_key(&model_slot),
                        "equipped weapon overlaps a local skill scene model"
                    );
                    bank.resource
                } else {
                    techniques_id
                };
                Ok((resource, model_slot, slot, variants))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut enemy_resources = BTreeMap::new();
        let mut enemy_weapon_groups = BTreeMap::new();
        let mut result_enemies = Vec::new();
        let mut species_history = party.battles.species_history;
        let mut enemy_entry_rows = Vec::new();
        for (spawn_index, spawn) in self.enemies.spawns.iter().enumerate() {
            let enemy_slot = u8::try_from(spawn.resource)?;
            let enemy = &self.enemies.resources[spawn.resource];
            let monster = &enemy.monster;
            let source = &self.enemy_definitions[&enemy_slot];
            let resource = *enemy_resources
                .entry(enemy_slot)
                .or_insert_with(|| handles.resource());
            let prepared = self.prepare_enemy_member(
                spawn_index,
                resource,
                handles.resource,
                &mut cosmetic_random,
            )?;
            handles.resource = prepared.next_resource;
            for model in prepared.models {
                if let Some(existing) = models
                    .iter_mut()
                    .find(|existing| existing.resource == model.resource)
                {
                    match (&mut existing.instances, model.instances) {
                        (
                            render::RenderInstances::Fixed(total),
                            render::RenderInstances::Fixed(count),
                        ) => *total += count,
                        _ => anyhow::bail!("duplicate particle render resource"),
                    }
                } else {
                    models.push(model);
                }
            }
            render_trails.extend(prepared.render_trails);
            enemy_weapon_groups.insert(rows.len(), prepared.weapon_groups);
            let mut actor = prepared.actor;
            species_history.record(actor.species);
            for rule in &source.actions.policy.normalize_affinities {
                if rule
                    .flags
                    .iter()
                    .all(|flag| options.event_flags.contains(flag))
                {
                    if rule.neutral {
                        actor.equipment.affinities[0] = resonance_battle::Affinity::Normal;
                    }
                    for element in &rule.elements {
                        actor.equipment.affinities[*element as usize + 1] =
                            resonance_battle::Affinity::Normal;
                    }
                }
            }
            let model = prepared.model;
            enemy_entry_rows.push(source.entry_row);
            result_enemies.push(battle::results::PreparedEnemy {
                actor: resonance_battle::ActorId::from_index(rows.len())?,
                level: actor.equipment.stats.level,
                grade: monster.grade,
                steal: monster.steal.clone(),
                steal_chance: monster.steal_chance,
                reward: battle::rewards::EnemyReward::from_monster(
                    &enemy.monster_key,
                    monster,
                    spawn.variant,
                )?,
            });
            for (effect, idle_only) in source
                .profile
                .passive_effects
                .iter()
                .map(|effect| (effect, false))
                .chain(
                    source
                        .profile
                        .idle_effect
                        .iter()
                        .map(|effect| (effect, true)),
                )
            {
                passive_effects.push(resonance_battle::PassiveEffect {
                    actor: resonance_battle::ActorId::from_index(rows.len())?,
                    appearance: resonance_battle::EffectAppearance {
                        resource: enemy_banks[&enemy_slot].resource,
                        member: effect.program,
                    },
                    interval: effect.interval,
                    idle_only,
                    weapon: None,
                });
            }
            for weapon in model.iter().flat_map(|model| &model.weapons) {
                if let (Some(interval), Some(slot)) = (weapon.effect_interval, weapon.slot) {
                    passive_effects.push(resonance_battle::PassiveEffect {
                        actor: resonance_battle::ActorId::from_index(rows.len())?,
                        appearance: resonance_battle::EffectAppearance {
                            resource: enemy_banks[&enemy_slot].resource,
                            member: u16::from(slot.0),
                        },
                        interval,
                        idle_only: false,
                        weapon: Some(weapon.primary_resource()),
                    });
                }
            }
            rows.push(ActorRow {
                actor,
                quick_item: false,
                extended_overlimit: false,
                profile: &source.profile.body,
                actions: None,
                strategy: source
                    .target_strategy
                    .context("unsupported enemy target strategy")?,
                source: model::ModelSource::Enemy(enemy_slot),
                model,
                setup: resonance_battle::ActorSetup {
                    target_excluded: source.profile.hosted_body.is_some(),
                    movement_effect: source.profile.movement_effect.map(|effect| {
                        (
                            resonance_battle::EffectAppearance {
                                resource: enemy_banks[&enemy_slot].resource,
                                member: effect.program,
                            },
                            effect.interval,
                        )
                    }),
                    ..Default::default()
                },
            });
        }
        // All targets use the same history, including every spawn in this encounter.
        for row in &mut rows {
            row.actor.species_encounters = species_history.count(row.actor.species);
        }
        let enemy_positions =
            super::placement::enemy_positions(&self.enemies.spawns, &enemy_entry_rows, || {
                random.next_u16()
            })?;
        for (row, [x, z]) in rows[self.party_actors.len()..]
            .iter_mut()
            .zip(enemy_positions)
        {
            row.actor.position[0] = x;
            row.actor.position[2] = z;
        }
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
            self.enemy_definitions
                .iter()
                .map(|(&id, enemy)| (id, &enemy.profile)),
        )?
        .with_colette_state(colette_state)
        .with_battle_forms(&party.members);
        let mut authored_motions = battle::authored::MotionBindings::default();
        for (slot, row) in rows.iter_mut().enumerate() {
            let enemy_keys;
            let keys = match &row.source {
                model::ModelSource::Party(_) => &self.party_actors[slot].actions,
                model::ModelSource::Enemy(enemy) => {
                    enemy_keys = self.enemy_definitions[enemy]
                        .actions
                        .rows
                        .iter()
                        .filter_map(|row| row.execution.clone())
                        .collect();
                    &enemy_keys
                }
                _ => unreachable!(),
            };
            for key in keys {
                let selected = self
                    .actions
                    .get(key)
                    .context("selected action was not captured")?;
                match &mut row.model {
                    Some(model) => {
                        authored_motions.bind(&self.files, key, &selected.definition, model)?
                    }
                    None => ensure!(
                        selected.definition.motions.is_empty(),
                        "action {key} requires a model"
                    ),
                }
            }
        }
        let item_policies = Arc::new(battle::items::policies(menus)?);
        let mut resources = Resources {
            files: &self.files,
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
            techniques: EffectResource {
                bank: self.technique_effects.clone(),
                resource: techniques_id,
                members: hammer_effect.iter().map(|effect| effect.member).collect(),
                models: technique_models,
            },
            authored_effects,
            actions: &self.actions,
            authored_motions: &authored_motions,
            current_source: None,
            current_arte: None,
            unison_scenes,
            enemy_effects: enemy_banks,
            spell_scenes,
            skill_scenes,
            skill_weapons,
            prepared: Default::default(),
            feedback: &mut feedback,
            spells: BTreeMap::new(),
            sound: &mut sound,
        };
        resources.prepare()?;
        for resource in resources
            .enemy_effects
            .values()
            .filter(|resource| !resource.members.is_empty())
        {
            resources.prepared.effect(resource.clone())?;
        }
        for (row_index, row) in rows.iter_mut().enumerate() {
            match row.source.clone() {
                model::ModelSource::Party(character) => {
                    let null_motions = &self.party_actors[row_index].source.null_motions;
                    let actions = resources.party(
                        &character,
                        row.model.as_deref(),
                        null_motions,
                        party
                            .member(&character)
                            .and_then(|member| member.battle_form()),
                        &mut bindings,
                    )?;
                    let member = party.member(&character).context("missing party member")?;
                    for technique in member.techniques.iter().filter(|key| {
                        self.arte_handle(key)
                            .is_ok_and(|id| !actions.techniques.contains_key(&id))
                    }) {
                        self.files.diagnostics().report("battle technique preparation",
                            anyhow::anyhow!("learned technique {technique} for character {character:?} has no executable action"))?;
                    }
                    if !actions.techniques.values().any(|&key| {
                        matches!(bindings[key].execution, battle::ActionExecution::Casting(_))
                    }) {
                        row.setup.spell_charge = None;
                    }
                    if member.battle_form().is_none() {
                        self.prepare_finishers(
                            &character,
                            &options,
                            &actions.techniques,
                            &mut row.setup,
                        )?;
                    }
                    row.actions = Some(actions);
                }
                model::ModelSource::Enemy(enemy) => {
                    let source = &self.enemy_definitions[&enemy];
                    let weapon_groups = enemy_weapon_groups.remove(&row_index).unwrap_or_default();
                    let actions = resources.enemy(
                        enemy,
                        row.model.as_deref(),
                        source,
                        &weapon_groups,
                        &mut bindings,
                    )?;
                    let mut decision = battle::ai::definition(
                        &self.enemies.resources[usize::from(enemy)].key,
                        source,
                        &actions,
                        difficulty,
                        row.model.as_deref(),
                        &self.files,
                    )?;
                    decision.walk_motion =
                        model::common_motion(row.model.as_deref(), MotionRole::Walk);
                    if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                        actions,
                        idle_group,
                        effect,
                        anchors,
                        drop_on_hurt,
                        ..
                    }) = &source.actions.policy.behavior
                    {
                        let model = row.model.as_ref().context("missing enemy weapon model")?;
                        let body = &self.enemy_models[&enemy].0.source.body;
                        let anchor = |slot| -> Result<_> {
                            Ok(resonance_battle::MeleeAnchor {
                                group: None,
                                resource: model.resource,
                                bone: *body
                                    .attachments
                                    .get(&slot)
                                    .context("missing enemy weapon effect attachment")?,
                            })
                        };
                        decision.behavior = Some(resonance_battle::EnemyBehavior::ActionWeapons {
                            groups: weapon_groups,
                            actions: actions.clone(),
                            idle_group: *idle_group,
                            effect: resonance_battle::EffectAppearance {
                                resource: resources.enemy_effects[&enemy].resource,
                                member: *effect,
                            },
                            anchors: anchors
                                .iter()
                                .map(|&slot| anchor(slot))
                                .collect::<Result<_>>()?,
                            drop_on_hurt: drop_on_hurt
                                .map(|drop| Ok::<_, anyhow::Error>((drop, anchor(drop.slot.0)?)))
                                .transpose()?,
                        });
                    }
                    let variant = self.enemies.spawns[row_index - self.party_actors.len()].variant;
                    battle::enemy_stage::apply(
                        source,
                        variant,
                        row.model.as_deref(),
                        &mut decision,
                    )?;
                    if let Some(spell) = &source.periodic_spell
                        && variant >= usize::from(spell.from_variant)
                    {
                        row.setup.periodic_spell = Some(resonance_battle::PeriodicSpell {
                            interval_ticks: spell.interval_ticks,
                            choices: spell
                                .choices
                                .iter()
                                .map(|arte| resources.enemy_spell(arte))
                                .collect::<Result<_>>()?,
                        });
                    }
                    decision
                        .disabled_choices
                        .extend(battle::ai::disabled_by_flags(
                            &source.actions.rows,
                            &options.event_flags,
                        ));
                    row.setup.enemy_decision = Some(decision);
                }
                _ => unreachable!("encounter rows contain party and enemy actors"),
            }
        }
        let ids = (0..rows.len())
            .map(resonance_battle::ActorId::from_index)
            .collect::<Result<Vec<_>>>()?;
        let mut accessories: Vec<_> = self
            .party_actors
            .iter()
            .enumerate()
            .find(|(_, input)| {
                self.native_role(&input.character)
                    .is_ok_and(|role| role == Some(Character::Colette))
                    && colette_has_wings
            })
            .filter(|(slot, _)| rows[*slot].model.is_some())
            .map(|(slot, input)| -> Result<_> {
                let (wings, render) = render::wings(
                    &self.files,
                    &input.source,
                    ids[slot],
                    handles.resource(),
                    resources
                        .common
                        .bank
                        .as_deref()
                        .context("wing sparkle effects are missing")?,
                )?;
                models.push(render);
                Ok(wings)
            })
            .transpose()?
            .into_iter()
            .collect();
        for (slot, row) in rows.iter().enumerate() {
            let model::ModelSource::Enemy(enemy) = row.source else {
                continue;
            };
            let Some(body) = &row.model else { continue };
            let Some((source, _)) = self.enemy_models.get(&enemy) else {
                continue;
            };
            for binding in &source.source.attached_models {
                let wing = self
                    .enemy_effects
                    .get(&enemy)
                    .and_then(|bank| bank.art.as_ref())
                    .and_then(|art| art.models.get(&binding.model_slot))
                    .with_context(|| format!("enemy {enemy} attached model is not prepared"))?;
                let (accessory, render) = render::prepare_accessory(
                    &self.files,
                    &wing.layers,
                    &body.skeleton,
                    ids[slot],
                    handles.resource(),
                    if binding.wing_layers {
                        render::AccessoryStyle::EnemyWings
                    } else {
                        render::AccessoryStyle::Ordinary
                    },
                    binding,
                )?;
                accessories.push(accessory);
                models.push(render);
            }
        }
        let defense_members: Vec<_> = rows
            .iter()
            .zip(&ids)
            .filter_map(|(row, &actor)| match &row.source {
                model::ModelSource::Enemy(slot) => {
                    let key = &self.enemies.resources[usize::from(*slot)].key;
                    self.defense_system
                        .contains(key)
                        .then_some((actor, key.clone()))
                }
                _ => None,
            })
            .collect();
        let defense_system = if defense_members.is_empty() {
            None
        } else {
            let core = defense_members
                .iter()
                .find(|(_, key)| key == &self.defense_system.core.enemy)
                .context("Defense System core is absent")?
                .0;
            let source = self.defense_system.clone().try_map(Ok, |key| {
                voices.sound(&key, resonance_content::sound::Role::Effect)
            })?;
            Some(battle::defense_system::definition(
                &source,
                &defense_members,
                rows[core.index()]
                    .model
                    .as_deref()
                    .context("Defense System core model is absent")?,
                &mut *resources.sound,
            )?)
        };
        let mut hosted_participants = Vec::new();
        if defense_system.is_none()
            && let Some(host) = rows.get(self.party_actors.len())
            && host.profile.traits.hosts_participants
        {
            for (slot, row) in rows[self.party_actors.len()..].iter().enumerate().skip(1) {
                let Some(release) = row.profile.hosted_body else {
                    continue;
                };
                let model = host
                    .model
                    .as_deref()
                    .context("participant host body is not prepared")?;
                let marker = format!("pa{:02}_", slot - 1);
                let bone = model
                    .skeleton
                    .bones
                    .iter()
                    .position(|bone| bone.name.to_ascii_lowercase().starts_with(&marker))
                    .with_context(|| format!("participant host is missing {marker} attachment"))?;
                hosted_participants.push(resonance_battle::HostedParticipant {
                    actor: ids[self.party_actors.len() + slot],
                    host: ids[self.party_actors.len()],
                    anchor: resonance_battle::MeleeAnchor {
                        group: None,
                        resource: model.resource,
                        bone: bone.try_into()?,
                    },
                    release,
                    released_hurt: [
                        model::common_motion(row.model.as_deref(), MotionRole::Hurt),
                        model::motion(row.model.as_deref(), 4).or_else(|| {
                            model::common_motion(row.model.as_deref(), MotionRole::Hurt)
                        }),
                    ],
                });
            }
        }
        let empty_weapons = BTreeMap::new();
        let mut unison_members = Vec::new();
        for (slot, row) in rows.iter().enumerate() {
            let model::ModelSource::Party(character) = &row.source else {
                continue;
            };
            if !self.unison.members.contains_key(character) {
                continue;
            }
            let Some(model) = row.model.as_deref() else {
                continue;
            };
            unison_members.push(battle::unison::HostMember {
                form: self.party_actors[slot].form_unison.as_ref(),
                actor: ids[slot],
                character,
                model,
                null_motions: &self.party_actors[slot].source.null_motions,
                techniques: &row
                    .actions
                    .as_ref()
                    .context("missing prepared party actions")?
                    .techniques,
                temporary_weapons: unison_weapons.get(&slot).unwrap_or(&empty_weapons),
                short_weapon: row.actor.equipment.dagger_reach,
                selected: party
                    .member(character)
                    .context("missing Unison party owner")?
                    .unison_arte
                    .as_ref(),
            });
        }
        let immune_targets = rows
            .iter()
            .zip(&ids)
            .filter_map(|(row, &id)| {
                (row.actor.side == resonance_battle::Side::Enemy
                    && row.profile.traits.immune_to_unison)
                    .then_some(id)
            })
            .collect();
        use resonance_content::menu_data::ex_effect;
        let unison = if unison_members.len() < 2 {
            None
        } else {
            Some(battle::unison::prepare_host(
                &self.unison,
                &unison_members,
                immune_targets,
                ex_sources.contains_key(&ex_effect::RETAIN_UNISON_GAUGE),
                ex_sources.contains_key(&ex_effect::UNISON_DAMAGE),
                &mut resources,
                &mut bindings,
            )?)
        };
        let mut action_resources = resources.prepared;
        let ambient_effect = if let Some(interval) = self.stage.recurring_interval {
            let resource = handles.resource();
            action_resources.effect(EffectResource {
                bank: self.stage_effects.clone(),
                resource,
                members: vec![1],
                models: BTreeMap::new(),
            })?;
            Some(resonance_battle::AmbientEffect {
                appearance: resonance_battle::EffectAppearance {
                    resource,
                    member: 1,
                },
                interval,
                translation: self.stage.translation,
                yaw_degrees: self.stage.yaw_degrees,
            })
        } else {
            None
        };
        let party_roster: Vec<_> = ids
            .iter()
            .copied()
            .zip(rows.iter().filter_map(|row| match &row.source {
                model::ModelSource::Party(character) => Some(character.clone()),
                _ => None,
            }))
            .collect();
        let characters: Vec<_> = party_roster
            .iter()
            .map(|(_, character)| character.clone())
            .collect();
        let equipment = prepared_equipment
            .into_iter()
            .map(|((slot, item), component)| {
                Ok(((ids[slot], menus.item_ui_handle(&item)?), component))
            })
            .collect::<Result<_>>()?;
        let sources: Vec<_> = rows.iter().map(|row| row.source.clone()).collect();
        let level_difference = ((rows
            .iter()
            .take(self.party_actors.len())
            .map(|row| i32::from(row.actor.equipment.stats.level))
            .sum::<i32>()
            / self.party_actors.len() as i32)
            - (result_enemies
                .iter()
                .map(|enemy| i32::from(enemy.level))
                .sum::<i32>()
                / result_enemies.len() as i32))
            .clamp(-8, 8) as i8;
        let mut enemy_presentations = Vec::new();
        let mut enemy_conversations = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let model::ModelSource::Enemy(enemy) = source else {
                continue;
            };
            if let Some(mut presentation) = self.enemy_definitions[enemy].presentation.clone() {
                use resonance_content::battle_enemy::{EntranceCue, Opening};
                if let Some(conversation) = presentation.conversation.take()
                    && let Some(conversation) = prepare_conversation(
                        &conversation,
                        &sources,
                        &ids,
                        index,
                        |source, line| voices.absolute_keyed(source.clone(), line, &mut sound),
                    )?
                {
                    enemy_conversations.push(conversation);
                }
                let speaker_source = match &presentation.opening {
                    Some(Opening::Entrance(entrance)) => entrance
                        .staging
                        .as_ref()
                        .map(|staging| model::ModelSource::Party(staging.character.clone())),
                    _ => None,
                };
                let speaker = speaker_source
                    .as_ref()
                    .and_then(|speaker| sources.iter().position(|source| source == speaker))
                    .filter(|&slot| !rows[slot].setup.battle_form)
                    .map(|slot| ids[slot]);
                if speaker_source.is_some() && speaker.is_none() {
                    presentation.opening = match &presentation.opening {
                        Some(Opening::Entrance(entrance)) => entrance
                            .staging
                            .as_ref()
                            .and_then(|staging| staging.fallback.clone())
                            .map(Opening::Voice),
                        _ => None,
                    };
                }
                let speaker_model =
                    speaker.and_then(|speaker| rows[speaker.index()].model.as_ref());
                if let Some(Opening::Entrance(entrance)) = &presentation.opening {
                    for (_, cue) in &entrance.cues {
                        match cue {
                            EntranceCue::Pose { clip, .. } => ensure!(
                                rows[index]
                                    .model
                                    .as_ref()
                                    .is_some_and(|model| model.motions.contains_key(clip)),
                                "entrance pose is absent"
                            ),
                            EntranceCue::PartyPose { clip, .. } => ensure!(
                                speaker_model.is_some_and(|model| model.motions.contains_key(clip)),
                                "entrance speaker pose is absent"
                            ),
                            _ => {}
                        }
                    }
                }
                let own_voices = voices.available_voices(source)?.is_some();
                let speaker_voices = speaker_source
                    .as_ref()
                    .filter(|_| speaker.is_some())
                    .map(|source| voices.available_voices(source))
                    .transpose()?
                    .flatten()
                    .is_some();
                match &mut presentation.opening {
                    Some(Opening::Voice(voice)) if !own_voices => voice.sound = None,
                    Some(Opening::Entrance(entrance)) => {
                        entrance.cues.retain(|(_, cue)| match cue {
                            EntranceCue::Voice(_) => own_voices,
                            EntranceCue::PartyVoice(_) => speaker_voices,
                            _ => true,
                        })
                    }
                    _ => {}
                }
                let presentation = presentation.try_map(
                    Ok,
                    |key| {
                        sound(voices.sound(&key, resonance_content::sound::Role::ActionVoice)?)?
                            .context("required entrance sound was suppressed")
                    },
                    |effect| {
                        let resource = presentation_effects
                            .get(&effect.bank)
                            .context("entrance effect bank was not captured")?;
                        action_resources.effect_member(resource, effect.program)
                    },
                )?;
                enemy_presentations.push(resonance_battle::EnemyPresentation {
                    actor: ids[index],
                    definition: presentation,
                    model: rows[index]
                        .model
                        .as_ref()
                        .context("enemy presentation model absent")?
                        .resource,
                    speaker,
                    speaker_model: speaker_model.map(|model| model.resource),
                });
            }
        }
        let mut effect_banks = action_resources.prepare_effects(
            &self.effect_programs,
            &mut |id| (sound)(battle::voice::Sound::Cue(id)),
            self.files.diagnostics(),
        )?;
        for (resource, model_slot, slot, variants) in thrown_weapons {
            effect_banks
                .iter_mut()
                .find(|bank| bank.resource() == resource)
                .context("equipped-weapon effect bank is not prepared")?
                .bind_weapon_models(model_slot, ids[slot], WeaponSlot(0), variants);
        }
        if self.enemies.settings.entry_voice && self.events.is_none() {
            let mut choices = Vec::new();
            let major = rows
                .iter()
                .skip(self.party_actors.len())
                .any(|row| row.profile.size.wide_camera());
            for (index, row) in rows[..self.party_actors.len()].iter().enumerate() {
                if !row.actor.available() || row.actor.hp == 0 {
                    continue;
                }
                let Some(profile) = &voices.profile(row.source.clone())?.voices else {
                    continue;
                };
                for line in battle::voice::entry_lines(
                    profile,
                    party.battles.previous_formation.as_ref() == Some(self.setup.formation()?),
                    major,
                    self.party_actors.len(),
                    result_enemies.len(),
                    i32::from(level_difference),
                ) {
                    if let Some(voice) =
                        voices.absolute_keyed(row.source.clone(), line.as_ref(), &mut sound)?
                    {
                        choices.push((ids[index], voice));
                    }
                }
            }
            if !choices.is_empty() {
                let index = usize::from(cosmetic_random.next_u16()) % choices.len();
                feedback.entry_voice = Some(choices.swap_remove(index));
            }
        }

        let entry_choices = rows
            .iter()
            .enumerate()
            .map(|(index, row)| resonance_battle::EntryChoice {
                actor: ids[index],
                strategy: row.strategy,
            })
            .collect();
        let unison_ready = sound(Sound::from(BattleCue::Acquisition))?;
        feedback.unison_ready = unison_ready;
        feedback.overlimit_sound = unison_ready;
        feedback.takeoff = Some(resonance_battle::EffectAppearance {
            resource: common_id,
            member: CommonEffect::TakeoffLanding.raw(),
        });
        feedback.skill_ready = Some(resonance_battle::EffectAppearance {
            resource: common_id,
            member: CommonEffect::SkillReady.raw(),
        });
        feedback.counter = Some(resonance_battle::EffectAppearance {
            resource: common_id,
            member: CommonEffect::Counter.raw(),
        });
        for row in &mut rows {
            row.prepare_control(self, difficulty)?;
            row.prepare_feedback(&voices, common_id, unison_ready, &mut feedback, &mut sound)?;
        }
        prepare_assists(
            &self.files,
            party,
            &mut rows[..self.party_actors.len()],
            &ids,
        )?;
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
            .enemy_definitions
            .values()
            .any(|enemy| enemy.actions.policy.items_forbidden);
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
        if let Some(&key) = ex_sources.get(&ex_effect::SELF_CURE) {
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
        let stun_particle = self
            .common_effects
            .as_ref()
            .map(|source| {
                self.files.diagnostics().attempt(
                    "stun bird artwork",
                    source
                        .named_particle(resonance_content::battle_effect::document::STUN_BIRD)
                        .map(|(member, data)| {
                            (
                                common_id,
                                Arc::new(resonance_battle::ParticleDefinition {
                                    member: u16::from(member),
                                    model: None,
                                    data: data.clone(),
                                }),
                            )
                        }),
                )
            })
            .transpose()?
            .flatten();
        let effects = action_resources
            .effects
            .values()
            .filter_map(|effect| effect.bank.as_ref().map(|source| (effect, source)))
            .map(|(effect, source)| {
                let mut render = render::effects(
                    effect.resource,
                    source,
                    &effect.members,
                    // Elemental attack, casting and seal feedback use resident banks.
                    // Other banks retain the palettes selected by their programs.
                    tints.as_deref().filter(|_| {
                        effect.resource == common_id || effect.resource == techniques_id
                    }),
                    self.files.diagnostics(),
                )?;
                if effect.resource == common_id
                    && let Some((_, particle)) = &stun_particle
                {
                    render.members.insert(particle.member);
                }
                Ok(render)
            })
            .collect::<Result<_>>()?;
        let head_anchors = rows
            .iter()
            .map(|row| {
                let anchor = &row.profile.head_anchor;
                let bone = if let Some(model) = &row.model {
                    self.files
                        .diagnostics()
                        .attempt(
                            "battle head anchor",
                            (|| {
                                let bone =
                                    model.skeleton.bone(&anchor.bone).with_context(|| {
                                        format!("head joint {:?} is missing", anchor.bone)
                                    })?;
                                u8::try_from(bone).context("head joint exceeds u8")
                            })(),
                        )?
                        .unwrap_or(0)
                } else {
                    0
                };
                Ok(resonance_battle::HeadAnchor {
                    bone,
                    offset: anchor.offset,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let selected_artes = rows
            .iter()
            .flat_map(|row| {
                row.setup
                    .techniques
                    .iter()
                    .map(|technique| technique.catalogue)
            })
            .collect::<BTreeSet<_>>();
        let mut elemental_variants = Vec::new();
        for (key, entry) in self
            .files
            .catalogue::<resonance_content::arte::document::Entry>()?
            .iter()
        {
            let Some(base) = &entry.menu.elemental_base else {
                continue;
            };
            let variant = TechniqueId(self.arte_handle(key)?);
            if selected_artes.contains(&variant) {
                elemental_variants.push((
                    TechniqueId(self.arte_handle(base)?),
                    entry
                        .rules
                        .element
                        .context("elemental arte has no element")?,
                    variant,
                    entry.menu.elemental_uses,
                ));
            }
        }
        let model_definitions = rows.iter().map(|row| row.model.clone()).collect();
        let participants = rows.into_iter().map(|row| (row.actor, row.setup)).collect();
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
            level_difference,
            &mut sound,
        )?);
        let learning_members = battle::learning::read_inputs(
            catalogue.clone(),
            menus,
            party,
            core.initial_actors(),
            &party_roster,
            angel_progress,
        )?;
        core = core.with_technique_learning_members(learning_members)?;
        core = core.with_overlimit_boost(options.overlimit_boost);
        feedback.death = Some(battle::death::feedback(
            &voices, &sources, party, common_id, &mut sound,
        )?);
        feedback.contact_audio = Some(battle::contact_audio::prepare(
            &voices, &sources, &mut sound,
        )?);
        feedback.rescue_names = table.lethal_rescue_names.clone().into();
        feedback.landing = Some(resonance_battle::EffectAppearance {
            resource: common_id,
            member: CommonEffect::TakeoffLanding.raw(),
        });
        let mut victory_voices = BTreeMap::new();
        if style.celebrate {
            for (_, character) in &party_roster {
                let source = model::ModelSource::Party(character.clone());
                let Some(profile) = &voices.profile(source.clone())?.voices else {
                    continue;
                };
                let choices = profile
                    .victory
                    .iter()
                    .map(|pair| {
                        Ok([
                            voices.absolute_keyed(source.clone(), Some(&pair[0]), &mut sound)?,
                            voices.absolute_keyed(source.clone(), Some(&pair[1]), &mut sound)?,
                        ])
                    })
                    .collect::<Result<Vec<_>>>()?;
                if choices.iter().flatten().any(Option::is_some) {
                    victory_voices.insert(character.clone(), choices);
                }
            }
        }
        let mut groups = Vec::new();
        for group in victory.groups.iter().filter(|_| style.celebrate) {
            let Some(actor) = characters.iter().position(|id| id == &group.character) else {
                continue;
            };
            if !group.participants.iter().all(|id| {
                characters.contains(id)
                    && party.member(id).is_some_and(|m| m.battle_form().is_none())
            }) {
                continue;
            }
            group.validate()?;
            ensure!(
                !groups.iter().any(|row: &battle::results::PreparedGroup| row
                    .selection
                    .conflicts_with(&group.selection)),
                "ambiguous victory group priority"
            );
            ensure!(
                !groups
                    .iter()
                    .any(|row: &battle::results::PreparedGroup| row.id == VictoryGroupId(group.id)),
                "duplicate victory group identity"
            );
            if let Some(voice) =
                voices.absolute_keyed(sources[actor].clone(), group.voice.as_ref(), &mut sound)?
            {
                groups.push(battle::results::PreparedGroup {
                    id: VictoryGroupId(group.id),
                    leader: group.character.clone(),
                    participants: group.participants.clone(),
                    required_leader: group.required_leader.clone(),
                    requirements: group.requirements.clone(),
                    selection: group.selection.clone(),
                    voice,
                });
            }
        }
        let results = battle::results::Setup {
            enemies: result_enemies,
            species_history,
            formation_drops: self.enemies.formation_drops.clone(),
            level_difference,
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
            performances,
            postures,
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
                    let enemy = u8::try_from(spawn.resource).expect("validated enemy slot");
                    self.enemy_definitions[&enemy]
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
            event_bodies,
            models,
            accessories,
            effects,
            effect_banks,
            feedback,
            poison_effect: resonance_battle::EffectAppearance {
                resource: common_id,
                member: CommonEffect::Poison.raw(),
            },
            holy_song_effect: resonance_battle::EffectAppearance {
                resource: common_id,
                member: CommonEffect::HolySong.raw(),
            },
            stun_particle,
            head_anchors,
            ambient_effect,
            passive_effects,
            trails: render_trails,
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

/// Resolve saved assist targets against the admitted party and prepared actions.
fn prepare_assists(
    files: &resonance_content::prepared::Files,
    party: &resonance_events::party::Party,
    rows: &mut [ActorRow<'_>],
    ids: &[resonance_battle::ActorId],
) -> Result<()> {
    for (slot, owner) in party.formation.iter().take(rows.len()).enumerate() {
        let member = party.member(owner).context("missing assist owner")?;
        for (assist, selected) in member.assist_shortcuts.iter().enumerate() {
            let Some(selected) = selected else { continue };
            let Some(target) = party
                .formation
                .iter()
                .take(rows.len())
                .position(|owner| owner == &selected.character)
            else {
                continue;
            };
            let technique = TechniqueId(u16::try_from(
                files
                    .catalogue::<resonance_content::arte::document::Entry>()?
                    .resolve(&selected.technique)?,
            )?);
            if let Some(action) = rows[target]
                .setup
                .techniques
                .iter()
                .find(|row| row.catalogue == technique)
                .map(|row| row.action)
            {
                rows[slot].setup.assist_shortcuts[assist] = Some((ids[target], action));
            }
        }
    }
    Ok(())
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
