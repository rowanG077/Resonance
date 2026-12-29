//! Prepare the first four formation members as independent battle actors.
mod conditional_stats;
use symphonia_constants::ItemCategory;
#[cfg(test)]
pub(super) mod projection_tests;
use super::model::ModelSetup;
use anyhow::{Context, Result, ensure};
use resonance_battle::{Actor, Affinity, CombatStats, Control, Side};
use resonance_content::battle_profile::Combat;
use resonance_content::menu_data::{MenuData, ex_effect as ex};
use resonance_events::party::{Member, Party};
#[cfg(test)]
use std::sync::Arc;

pub use symphonia_constants::PartyCharacterId as Character;

#[derive(Debug, Clone)]
pub struct Setup {
    pub position: [f32; 3],
    pub heading: f32,
    pub model: Option<ModelSetup>,
}

/// Native weapon bonuses count original character roles in the active formation.
pub(crate) fn native_formation(
    catalogue: &resonance_content::resources::Catalogue<resonance_content::characters::Entry>,
    formation: &[resonance_content::characters::Key],
) -> Result<Vec<u8>> {
    let mut roles = Vec::new();
    for key in formation.iter().take(4) {
        if let Some(role) = catalogue.get(key)?.native_role {
            roles.push(u8::from(role));
        }
    }
    Ok(roles)
}

/// Construct one roster member's combat state independently of artwork.
#[expect(
    clippy::too_many_arguments,
    reason = "Preparation borrows independently owned content and runtime resources."
)]
pub(super) fn prepare_actor(
    recoil: &super::recoil::Parameters,
    menus: &MenuData,
    party: &Party,
    slot: usize,
    loadout: &Loadout,
    position: [f32; 3],
    heading: f32,
    devils_arms_unlocked: bool,
    profile: &resonance_content::battle_profile::ProfileBody,
    collider: resonance_content::battle_profile::StandingCollider,
    native_formation: &[u8],
) -> Result<Actor> {
    let owner = party
        .formation
        .get(slot)
        .context("missing battle character")?;
    let member = party.member(owner).context("missing party member")?;
    let control = match party.settings.battle_controls[slot] {
        0 => Control::Manual,
        1 => Control::SemiAuto,
        2 => Control::Auto,
        _ => anyhow::bail!("invalid battle control for slot {slot}"),
    };
    let mut actor = actor(loadout, member, control, position, heading)?;
    use resonance_events::battle::Rules;
    let floor_bonus = |increase, decrease| {
        i8::from(party.battle_rules.modifiers & increase != 0)
            - i8::from(party.battle_rules.modifiers & decrease != 0)
    };
    actor.combat_adjustments = resonance_battle::CombatAdjustments {
        attack: party.battle_rules.attack_adjustment,
        defense: party.battle_rules.defense_adjustment,
        intelligence: party.battle_rules.intelligence_adjustment,
        attack_quarters: floor_bonus(Rules::ATTACK_UP, Rules::ATTACK_DOWN),
        defense_eighths: floor_bonus(Rules::DEFENSE_UP, Rules::DEFENSE_DOWN),
        // Both floor flags reduce accuracy, even the one labelled as an increase.
        accuracy_quarters: u8::from(party.battle_rules.modifiers & Rules::ACCURACY_UP != 0)
            + u8::from(party.battle_rules.modifiers & Rules::ACCURACY_DOWN != 0),
    };
    collider.validate()?;
    actor.body.collider = Some(resonance_battle::Collider::standing(
        collider.radius,
        collider.height,
    ));
    // Project the battle-entry technique balance without changing the suspended party.
    actor.equipment.contact.technique_balance = member.activated_technique_balance(menus)?;
    actor.equipment.stats = loadout.battle_stats(
        native_formation,
        devils_arms_unlocked,
        party.battles.kills.get(owner).copied().unwrap_or_default(),
    );
    super::profile::apply(recoil, profile, &mut actor)?;
    actor.control_slot = resonance_battle::ControllerPort::from_index(slot)?;
    // Guard recovery depends on position strategy and character identity, not formation slot.
    actor.guard.recovery_bonus = recoil.guard_recovery_bonus(member.strategy[2], owner)?;
    actor.guard.reduction = actor
        .guard
        .reduction
        .saturating_add(loadout.guard_reduction_bonus)
        .min(100);
    Ok(actor)
}

fn validate_member(menus: &MenuData, member: &Member) -> Result<()> {
    member.validate_ex(Some(&menus.ex_skills))?;
    ensure!(
        member.overlimit <= 100 && member.level > 0,
        "invalid party level or Over Limit"
    );
    ensure!(
        menus
            .titles
            .get(&member.title)
            .is_some_and(|title| title.character == member.character),
        "missing or foreign party title"
    );
    for key in member.equipment.iter().flatten() {
        let item = menus
            .items
            .get(key)
            .with_context(|| format!("missing equipped item {key}"))?;
        ensure!(
            !item.properties.unsupported_modifier,
            "equipment item {key} has unavailable modifier"
        );
    }
    Ok(())
}

/// Runtime behavior derived from the equipped skills and gear. Discovery history is irrelevant.
pub struct Loadout {
    pub attributes: resonance_battle::EquipmentAttributes,
    pub(super) gear: super::conditions::GearEffects,
    conditions: resonance_battle::conditions::Traits,
    guard_reduction_bonus: u8,
    pub arte_chain_limit: Option<u8>,
    pub spell_charge: Option<resonance_battle::SpellChargeDefinition>,
    pub aerial_spells: bool,
    pub quick_item: bool,
    pub extended_overlimit: bool,
    pub(super) happiness: bool,
    pub(super) spirit_healer: bool,
    pub(super) maximum_vital_growth: [bool; 2],
    pub(super) increase_experience: bool,
    pub(super) tough_experience: bool,
    pub(super) experience_plus: bool,
    pub(super) item_finder: bool,
    pub(super) gald_finder: bool,
    battle_cry: bool,
    chivalry: bool,
    guilt: bool,
    kills_damage: bool,
}

/// Reward eligibility also queries inactive members, whose battle resources are not prepared.
pub(super) fn happiness(member: &Member) -> bool {
    member.has_ex_effect(ex::HAPPINESS)
}

pub fn loadout(
    menus: &MenuData,
    member: &Member,
    session: &resonance_content::session::SessionData,
) -> Result<Loadout> {
    let owner = session
        .catalogue::<resonance_content::characters::Entry>()?
        .get(&member.character)?;
    let profile = member
        .battle_form()
        .map(|form| &form.profile)
        .or(owner.battle.as_ref());
    let combat = match profile {
        Some(key) => {
            session
                .catalogue::<resonance_content::battle_rules::Character>()?
                .get(key)?
                .combat
        }
        None => Combat::default(),
    };
    profile_loadout(menus, member, combat)
}

pub(super) fn profile_loadout(
    menus: &MenuData,
    member: &Member,
    combat: Combat,
) -> Result<Loadout> {
    validate_member(menus, member)?;
    let compound = |effect| member.has_ex_effect(effect);
    let traits = member.equipment_traits(menus);
    let gear = super::conditions::GearEffects::equipped(menus, member);
    let weapon = member.equipment[0]
        .as_ref()
        .and_then(|key| menus.items.get(key));
    let weapon_species = weapon.and_then(|item| item.properties.species_bonus);
    let stats = member.stats(menus);
    let mut affinities = [Affinity::Normal; 9];
    affinities[0] = affinity(traits.neutral_resistance);
    for (target, value) in affinities[1..].iter_mut().zip(traits.resistance) {
        *target = affinity(value);
    }
    // S. Guard protects against both physical and magical ailments.
    let s_guard = compound(ex::PHYSICAL_AILMENT_GUARD_COMPOUND);
    let (normal_base, arte_chain_limit) = combo_limits(
        combat,
        member.battle_form().map(|form| form.normal_combo_limit),
        member.has_ex_effect(ex::SIX_HIT_COMBO),
    );
    Ok(Loadout {
        conditions: resonance_battle::conditions::Traits {
            physical_ailment_guard: s_guard || compound(ex::PHYSICAL_AILMENT_GUARD),
            magical_ailment_guard: s_guard || compound(ex::MAGICAL_AILMENT_GUARD),
            extended_duration: compound(ex::EXTENDED_CONDITIONS),
        },
        attributes: resonance_battle::EquipmentAttributes {
            weapon: member.equipment[0].clone(),
            max_hp: i32::from(stats.hp),
            max_tp: stats.tp,
            luck: stats.luck,
            guaranteed_steal: compound(ex::STEAL_SUCCESS),
            stats: CombatStats {
                slash: i32::from(stats.slash),
                thrust: i32::from(stats.thrust),
                defense: i32::from(stats.defense),
                intelligence: i32::from(stats.intelligence),
                accuracy: i32::from(stats.accuracy),
                evasion: i32::from(stats.evasion),
                level: member.level,
            },
            base_element: traits.attack_element,
            affinities,
            dagger_reach: combat.dagger_reach
                && weapon.is_some_and(|item| item.category == ItemCategory::Dagger),
            casting: resonance_battle::CastingTraits {
                speed_cast: member.has_ex_effect(ex::SPEED_CAST),
                angel_song: member.has_ex_effect(ex::ANGEL_SONG),
                rhythm: member.has_ex_effect(ex::RHYTHM),
                spell_save: member.has_ex_effect(ex::SPELL_SAVE),
                reprise: compound(ex::REPRISE),
                nimble: compound(ex::NIMBLE),
                reducer: compound(ex::REDUCER),
                random: compound(ex::RANDOM_CAST),
                lucky_magic: compound(ex::LUCKY_MAGIC),
                quick: compound(ex::QUICK_CAST),
            },
            reaction_ex: resonance_battle::ContactEx {
                follow_up: member.has_ex_effect(ex::FOLLOW_UP),
                combo_hp: compound(ex::COMBO_HP),
                combo_tp: compound(ex::COMBO_TP),
                down_tp: compound(ex::DOWN_TP),
                damage_tp: compound(ex::DAMAGE_TP),
                reflect_damage: compound(ex::REFLECT_DAMAGE),
                hammer_revenge: compound(ex::HAMMER_REVENGE),
                aid_revenge: compound(ex::AID_REVENGE),
            },
            damage: resonance_battle::DamageTraits {
                weapon_species,
                alone: member.has_ex_effect(ex::ALONE),
                rear_guard: member.has_ex_effect(ex::REAR_GUARD),
                // The guard check looks only at the defender's four EX slots.
                charge_guard_break: member.active_skills().iter().flatten().any(|key| {
                    menus.ex_skills.skills[key]
                        .effects
                        .contains(&ex::CHARGE_GUARD_BREAK)
                }),
                guard_damage_boost: compound(ex::GUARD_DAMAGE_BOOST),
                special_guard_reduction: compound(ex::SPECIAL_GUARD_REDUCTION),
                low_hp_special_guard: compound(ex::LOW_HP_SPECIAL_GUARD),
                special_guard_survival: compound(ex::SPECIAL_GUARD_SURVIVAL),
                physical_stability: compound(ex::PHYSICAL_STABILITY),
                elemental_stability: compound(ex::ELEMENTAL_STABILITY),
                casting_stability: compound(ex::CASTING_STABILITY)
                    || compound(ex::CASTING_STABILITY_COMPOUND),
                stored_spell_stability: compound(ex::STORED_SPELL_STABILITY),
                elemental_damage_reduction: compound(ex::ELEMENTAL_DAMAGE_REDUCTION),
                run_magic_stability: compound(ex::RUN_MAGIC_STABILITY),
                charged_neutral_stability: compound(ex::CHARGED_NEUTRAL_STABILITY),
                charged_run_stability: compound(ex::CHARGED_RUN_STABILITY),
                stability: compound(ex::STABILITY),
                // Critical Up adds five after the equipment bonuses.
                critical_chance_bonus: traits
                    .critical_chance_bonus
                    .saturating_add(if compound(ex::CRITICAL_BONUS) { 5 } else { 0 })
                    .min(100),
                physical_arte_boost: compound(ex::PHYSICAL_ARTE_BOOST),
                // Duplicate damage-boosting rings do not stack.
                physical_damage_boost: gear.physical_damage_boost,
                physical_damage_reduction: gear.physical_damage_reduction,
                magic_damage_boost: gear.magic_damage_boost,
                damage_reduction: member.has_ex_effect(ex::DAMAGE_REDUCTION),
                ailment_resistance: member.has_ex_effect(ex::AILMENT_RESISTANCE),
                physical_counter: compound(ex::PHYSICAL_COUNTER),
                elemental_physical_boost: compound(ex::ELEMENTAL_PHYSICAL_BOOST),
                variable_attack: compound(ex::VARIABLE_ATTACK),
                suppress_small_hits: compound(ex::SUPPRESS_SMALL_HITS),
                nullify_damage: member.has_ex_effect(ex::NULLIFY_DAMAGE)
                    || compound(ex::NULLIFY_DAMAGE_COMPOUND),
            },
            combo_traits: resonance_battle::ComboTraits {
                sky_combo: member.has_ex_effect(ex::SKY_COMBO),
                aerial_arte: member.has_ex_effect(ex::AERIAL_ARTE)
                    || compound(ex::AERIAL_ARTE_COMPOUND),
                ability_plus: member.has_ex_effect(ex::ABILITY_PLUS),
                super_chain: member.has_ex_effect(ex::SUPER_CHAIN),
                flash: member.has_ex_effect(ex::FLASH),
                counter_combo: compound(ex::COUNTER_COMBO),
                jump_combo: compound(ex::JUMP_COMBO),
                landing: compound(ex::LANDING),
                super_blast: compound(ex::SUPER_BLAST),
                combo_force: compound(ex::COMBO_FORCE),
            },
            recovery: resonance_battle::RecoveryTraits {
                boost: member.has_ex_effect(ex::BOOST),
                lucky: compound(ex::LUCKY_RECOVERY),
                life_drain: compound(ex::LIFE_DRAIN),
                spirit_drain: compound(ex::SPIRIT_DRAIN),
                lethal: resonance_battle::LethalRescueTraits {
                    resurrect: member.has_ex_effect(ex::RESURRECT),
                    angel_tear: compound(ex::ANGEL_TEAR),
                    equipment: [5, 3, 4].map(|slot| {
                        use resonance_battle::RescueEquipment;
                        use resonance_content::menu_data::EquipmentRescue;
                        let key = member.equipment[slot].as_ref()?;
                        menus.items[key]
                            .properties
                            .rescue
                            .map(|rescue| match rescue {
                                EquipmentRescue::Chance => RescueEquipment::Chance,
                                EquipmentRescue::Consumable => {
                                    RescueEquipment::Consumable(slot as u8)
                                }
                            })
                    }),
                },
                common: resonance_battle::CommonRecoveryTraits {
                    low_hp: member.has_ex_effect(ex::LOW_HP_RECOVERY),
                    last_hit: compound(ex::LAST_HIT_RECOVERY),
                    self_cure: compound(ex::SELF_CURE),
                    idle_hp_tp: compound(ex::IDLE_HP_TP),
                    idle_hp: compound(ex::IDLE_HP),
                    idle_tp: compound(ex::IDLE_TP),
                },
            },
            contact: resonance_battle::ContactTraits {
                technique_balance: member.active_balance(),
                endure: member.has_ex_effect(ex::ENDURE),
                hard_hit: compound(ex::HARD_HIT),
                air_brake: compound(ex::AIR_BRAKE),
                prolong: member.has_ex_effect(ex::PROLONG),
            },
            control_ex: resonance_battle::ControlExTraits {
                counter: compound(ex::COUNTER),
                rebound: compound(ex::REBOUND),
                roll: compound(ex::ROLL),
                aerial_guard: compound(ex::AERIAL_GUARD),
                timed_guard: compound(ex::TIMED_GUARD),
                double_jump: compound(ex::DOUBLE_JUMP),
                charge: member.has_ex_effect(ex::CHARGE),
                lucky_charge: compound(ex::LUCKY_CHARGE),
                taunt_hp: compound(ex::TAUNT_HP),
                taunt_vitals: compound(ex::TAUNT_VITALS),
            },
            spell_revenge: compound(ex::SPELL_REVENGE),
            quick_escape: compound(ex::QUICK_ESCAPE),
            taunt_guard: compound(ex::TAUNT_GUARD),
            taunt_cancel: compound(ex::TAUNT_CANCEL),
            quick_turn: compound(ex::QUICK_TURN),
            backstep_guard: compound(ex::BACKSTEP_GUARD),
            normal_guard: compound(ex::NORMAL_GUARD),
            tp_cost_reduction: compound(ex::TP_COST_REDUCTION),
            taunt_enabled: member.has_ex_effect(ex::TAUNT),
            speed_multiplier: 1.0
                + (gear.movement_bonus + i32::from(member.has_ex_effect(ex::DASH))) as f32 * 0.1,
            normal_combo_limit: normal_base
                .saturating_add(u8::from(member.has_ex_effect(ex::ADDITIONAL_COMBO)))
                .saturating_add(u8::from(member.has_ex_effect(ex::ADD_COMBO_2))),
            stun_ex_bonus: member.has_ex_effect(ex::STUN_BONUS),
            free_arte_chance: member
                .equipment
                .iter()
                .flatten()
                .map(|key| menus.items[key].properties.free_arte_chance)
                .max()
                .unwrap_or_default(),
            combo_damage: member
                .equipment
                .iter()
                .flatten()
                .map(|key| menus.items[key].properties.combo_damage)
                .filter(|curve| curve.limit > 0)
                .collect(),
        },
        guard_reduction_bonus: if member.has_ex_effect(ex::GUARD_REDUCTION) {
            5
        } else {
            0
        },

        arte_chain_limit,
        spell_charge: member.has_ex_effect(ex::SPELL_CHARGE).then_some(
            resonance_battle::SpellChargeDefinition {
                automatic: combat.automatic_spell_charge,
                enabled: true,
            },
        ),
        aerial_spells: compound(ex::AERIAL_SPELL),
        quick_item: member.has_ex_effect(ex::QUICK_ITEM),
        extended_overlimit: compound(ex::EXTENDED_OVERLIMIT),
        happiness: happiness(member),
        spirit_healer: compound(ex::SPIRIT_HEALER),
        maximum_vital_growth: [compound(ex::HP_GROWTH), compound(ex::TP_GROWTH)],
        increase_experience: compound(ex::INCREASE_EXPERIENCE),
        tough_experience: compound(ex::TOUGH_EXPERIENCE),
        experience_plus: compound(ex::EXPERIENCE_PLUS),
        item_finder: compound(ex::ITEM_FINDER),
        gald_finder: compound(ex::GALD_FINDER),
        battle_cry: compound(ex::BATTLE_CRY),
        chivalry: compound(ex::CHIVALRY),
        guilt: member.has_ex_effect(ex::GUILT),
        kills_damage: weapon.is_some_and(|item| item.properties.kills_damage),
        gear,
    })
}

impl Loadout {
    pub(crate) fn battle_stats(
        &self,
        formation: &[u8],
        devils_arms_unlocked: bool,
        kills: u16,
    ) -> CombatStats {
        conditional_stats::project(
            self.attributes.stats,
            self.kills_damage,
            kills,
            devils_arms_unlocked,
            self.battle_cry,
            self.chivalry,
            self.guilt,
            formation,
        )
    }

    /// Refresh gear layers without replacing live condition clocks or profile layers.
    pub(super) fn equipment_attributes(
        &self,
        member: &Member,
        live_conditions: &resonance_battle::conditions::Conditions,
        entering: bool,
    ) -> Result<(
        resonance_battle::EquipmentAttributes,
        resonance_battle::conditions::Conditions,
    )> {
        let current = live_conditions.clone().with_traits(self.conditions);
        let conditions = if entering {
            super::conditions::prepare_reload(
                &current,
                member.ailments,
                &member.queued_buffs,
                &self.gear,
                self.attributes.recovery.boost,
            )?
        } else {
            self.gear.refresh(&current)?
        };
        Ok((self.attributes.clone(), conditions))
    }
}

pub(super) fn actor(
    loadout: &Loadout,
    member: &Member,
    control: Control,
    position: [f32; 3],
    heading: f32,
) -> Result<Actor> {
    let (attributes, conditions) =
        loadout.equipment_attributes(member, &Default::default(), true)?;
    ensure!(
        attributes.max_hp > 0
            && i32::from(member.hp) <= attributes.max_hp
            && member.tp <= attributes.max_tp,
        "invalid party battle vitals"
    );
    ensure!(
        position.iter().all(|v| v.is_finite()) && heading.is_finite(),
        "invalid battle placement"
    );
    Ok(Actor {
        availability: if member.hp == 0 {
            resonance_battle::ActorAvailability::Dead
        } else if member.ailments.petrified {
            resonance_battle::ActorAvailability::Petrified
        } else {
            resonance_battle::ActorAvailability::Active
        },
        overlimit: resonance_battle::OverLimit::new(u16::from(member.overlimit) * 10)?,
        hp: i32::from(member.hp),
        tp: member.tp,
        conditions,
        position,
        heading,
        facing_direction: resonance_battle::direction_from_heading(heading),
        ..Actor::new(Side::Party, control, attributes)
    })
}

fn affinity(value: i16) -> Affinity {
    // Combine resistance values before choosing the damage affinity.
    match value {
        ..=-2 => Affinity::Weak,
        -1..=1 => Affinity::Normal,
        2..=4 => Affinity::Resistant,
        5..=6 => Affinity::Immune,
        _ => Affinity::Absorb,
    }
}

/// Slasher overrides the normal count. For dolls it also requires Super Blast
/// to link past the third normal unless the profile sets its own limit.
fn combo_limits(combat: Combat, form_limit: Option<u8>, slasher: bool) -> (u8, Option<u8>) {
    let normals = if slasher {
        6
    } else {
        form_limit.unwrap_or(combat.normal_combo_limit)
    };
    let links = combat
        .arte_chain_limit
        .or((slasher && form_limit.is_some()).then_some(3));
    (normals, links)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slasher_respects_explicit_arte_link_limits_on_dolls() {
        let combat = Combat::default();
        assert_eq!(combo_limits(combat, Some(4), false), (4, None));
        assert_eq!(combo_limits(combat, Some(4), true), (6, Some(3)));
        assert_eq!(combo_limits(combat, None, true), (6, None));
        for limit in [2, 5] {
            let custom = Combat {
                arte_chain_limit: Some(limit),
                ..combat
            };
            assert_eq!(combo_limits(custom, Some(4), true), (6, Some(limit)));
        }
    }

    #[test]
    #[ignore = "requires current cooked encounter and equipment assets; CPU only"]
    fn prepared_profile_conditions_survive_live_equipment_changes() -> Result<()> {
        use crate::battle::encounter::fixtures::native_formation;
        use resonance_battle::conditions::{
            Condition::{
                AilmentResistance, AttackUp, CastingSpeed, Curse, Paralysis, PoisonMild,
                RegenerateHp,
            },
            ConditionSet,
        };
        use resonance_battle::{
            ActorId, BattleInput, EquipmentReplacement, Playback, PreparedBattle,
        };
        use resonance_content::{battle_profile, session::SessionData};
        let root = std::env::var_os("RESONANCE_TEST_ASSETS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/cooked")
            });

        let base = resonance_content::library::Library::open(&root, &[])?;
        let owner = base.native_key::<resonance_content::characters::Entry>(1)?;
        let weapon = base.native_key::<resonance_content::items::Entry>(135)?;
        let accessory = base.native_key::<resonance_content::items::Entry>(367)?;
        let profile_key = base
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&owner)?
            .battle
            .clone()
            .context("Lloyd battle profile missing")?;
        let mut lloyd = base
            .catalogue::<resonance_content::battle_rules::Character>()?
            .get(&profile_key)?
            .clone();
        lloyd.body_collider = battle_profile::StandingCollider {
            radius: 42.,
            height: 180.,
        };
        lloyd.profile.initial_conditions = AttackUp.into();
        lloyd.profile.intrinsic_conditions = ConditionSet::of(&[CastingSpeed, AilmentResistance]);
        lloyd.profile.immunities = ConditionSet::of(&[Paralysis, Curse]);
        let mut item = base
            .catalogue::<resonance_content::items::Entry>()?
            .get(&accessory)?
            .clone();
        item.properties = resonance_content::menu_data::EquipmentProperties {
            ailment_resistance: true,
            immunities: [resonance_content::menu_data::EquipmentAilment::Paralysis].into(),
            hp_regeneration: 1,
            ..Default::default()
        };
        let modification = tempfile::tempdir()?;
        for (path, value) in [
            (profile_key.entry_path(), serde_json::to_vec(&lloyd)?),
            (accessory.entry_path(), serde_json::to_vec(&item)?),
        ] {
            let path = modification.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, value)?;
        }
        let library = resonance_content::library::Library::open(
            &root,
            &[resonance_content::library::Mod {
                name: "profile fixture".into(),
                root: modification.path().into(),
            }],
        )?;
        let files = resonance_content::preparation::capture(
            &library,
            &[],
            || false,
            resonance_content::diagnostics::Diagnostics::new(true),
        )?;
        let menus = MenuData::load(&files)?;
        let mut data = SessionData::load(&files)?;
        data.rules = Some(Arc::new(menus.clone()));
        let mut party = Party::new(&data, Default::default())?;
        party.formation = vec![owner.clone()];
        let index = party.member_index(&owner).map_err(anyhow::Error::msg)?;
        party.members[index].equipment = [Some(weapon), None, None, None, None, Some(accessory)];
        party.members[index].ailments.poison = resonance_events::party::Poison::Mild;
        party.members[index].ex_skills = std::array::from_fn(|_| None);
        let inputs = crate::battle::encounter::Assets::capture(
            &mut library.snapshot(),
            &menus,
            &data,
            &party,
            native_formation(
                &library,
                1,
                13,
                resonance_events::battle::DefeatPolicy::ResumeEvent,
            )?,
            files.diagnostics().clone(),
            &|| false,
        )?;
        let member = inputs.prepare_party_member(
            &menus,
            0,
            loadout(&menus, &party.members[index], &data)?,
            Setup {
                position: [0.; 3],
                heading: 0.,
                model: Some(ModelSetup {
                    resource: resonance_battle::ResourceId(1),
                    initial: Playback {
                        clip: 0,
                        frame: 0.,
                        rate: 0.5,
                        repeat: true,
                    },
                    suppress_root_translation: [true; 3],
                }),
            },
            false,
            resonance_battle::ResourceId(100),
            None,
        )?;
        assert_eq!(
            member.actor.body.collider,
            Some(resonance_battle::Collider::standing(42., 180.))
        );
        assert_eq!(member.actor.body_radius(), 42. * member.actor.body.scale);
        assert_eq!(member.actor.body_top(), 180. * member.actor.body.scale);
        let mut battle = PreparedBattle::new(
            vec![(member.actor, Default::default())],
            Default::default(),
            1,
        )?
        .finish()?;
        let profile = ConditionSet::of(&[CastingSpeed, AilmentResistance]);
        assert_eq!(
            battle.actors()[0].conditions.effective(),
            profile.union(ConditionSet::of(&[AttackUp, PoisonMild, RegenerateHp]))
        );
        let initial_duration = battle.actors()[0].conditions.remaining(AttackUp).unwrap();
        for _ in 0..3 {
            battle.step(BattleInput::default())?;
        }
        let before = battle.actors()[0].conditions.clone();
        assert!(
            before
                .remaining(AttackUp)
                .is_some_and(|remaining| remaining < initial_duration)
        );
        party.members[index].equipment[5] = None;
        let (attributes, conditions) = loadout(&menus, &party.members[index], &data)?
            .equipment_attributes(&party.members[index], &before, false)?;
        battle.replace_equipment_batch(vec![EquipmentReplacement {
            actor: ActorId::from_index(0)?,
            attributes,
            conditions,
            equipment: None,
        }])?;
        let after = &battle.actors()[0].conditions;
        assert_eq!(
            after.effective(),
            profile.union(ConditionSet::of(&[AttackUp, PoisonMild]))
        );
        assert_eq!(after.immunity(), ConditionSet::of(&[Paralysis, Curse]));
        assert_eq!(after.active_effects(), before.active_effects());
        assert_eq!(after.periodic_effects().len(), 1);
        assert_eq!(after.periodic_effects()[0], before.periodic_effects()[0]);
        Ok(())
    }
}
