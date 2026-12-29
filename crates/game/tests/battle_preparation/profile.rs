use super::*;
use resonance_battle::conditions::{Condition::*, ConditionSet};
use resonance_content::battle_profile;

pub(super) fn profile() -> battle_profile::Profile<resonance_content::sound::Key> {
    battle_profile::Profile {
        body: resonance_content::test_support::enemy_profile_body(),
        voices: None,
    }
}

#[test]
fn shared_combat_profile_follows_an_owner_without_a_native_role_across_weapon_swaps() -> Result<()>
{
    use crate::menu_fixture::{character, item, write};
    use resonance_content::{battle_rules::ProfileKey, characters::Entry};
    let (files, profiles) = voice::snapshot_with(true, |root| {
        let key = ProfileKey::new("battle/profiles/voice-test-6")?;
        let mut profile: resonance_content::battle_rules::Character =
            serde_json::from_slice(&std::fs::read(root.join(key.entry_path()))?)?;
        profile.combat = serde_json::from_value(serde_json::json!({
            "normal_combo_limit": 4,
            "arte_chain_limit": 2,
            "dagger_reach": true
        }))?;
        write(root, &key.entry_path(), &profile)?;
        let path = character(1).entry_path();
        let mut owner: Entry = serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
        owner.native_role = None;
        owner.native_actor_slot = None;
        owner.battle = Some(key);
        write(root, &path, &owner)
    })?;
    assert_eq!(
        profiles.member(&character(1))?.combat,
        profiles.member(&character(6))?.combat
    );
    let session = SessionData::load(&files)?;
    let mut menus = MenuData::load(&files)?;
    menus.items.get_mut(&item(2)).unwrap().category = symphonia_constants::ItemCategory::Dagger;
    let mut party = resonance_events::party::Party::new(&session, Default::default())?;
    let member = &mut party.members[0];
    for (weapon, short) in [(1, false), (2, true), (1, false)] {
        member.equipment[0] = Some(item(weapon));
        let loadout = battle::party::loadout(&menus, member, &session)?;
        assert_eq!(loadout.attributes.dagger_reach, short);
        assert_eq!(loadout.attributes.normal_combo_limit, 4);
        assert_eq!(loadout.arte_chain_limit, Some(2));
    }
    Ok(())
}

#[test]
fn party_templates_use_prepared_hp_and_preserve_session_statistics() -> Result<()> {
    let files = files();
    let recoil = battle::recoil::Parameters::load(&files)?;
    let template = profile();
    for (max_hp, break_pressure) in [
        (1, 3),
        (99, 3),
        (100, 4),
        (328, 6),
        (9999, 102),
        (3_276_500, 32_768),
        (i32::MAX, 21_474_839),
    ] {
        let mut session = actor();
        session.equipment.max_hp = max_hp;
        session.hp = max_hp;
        session.equipment.stats.slash = 321;
        let mut ready = session.clone();
        battle::profile::apply(&recoil, &template, &mut ready)?;
        assert_eq!(ready.guard.break_pressure, break_pressure);
        assert_eq!(ready.guard.reduction, 75);
        assert!(ready.guard.allow_airborne);
        assert!(!ready.guard.auto_disabled);
        assert_eq!(ready.hp, session.hp);
        assert_eq!(ready.tp, session.tp);
        assert_eq!(ready.equipment.stats, session.equipment.stats);
        assert_eq!(ready.control, session.control);
        assert!(ready.reaction.recover_in_air);
        assert_eq!(
            ready.reaction.profile.vertical,
            resonance_battle::VerticalRecoil::Scale(0.75)
        );
        assert!(ready.reaction.profile.clear_pending);
    }
    let mut changed = profile();
    changed.traits = battle_profile::ProfileTraits {
        auto_guard_disabled: true,
        fixed_height: true,
        ..Default::default()
    };
    let mut ready = actor();
    battle::profile::apply(&recoil, &changed, &mut ready)?;
    assert!(ready.guard.auto_disabled);
    assert!(!ready.guard.allow_airborne && !ready.reaction.recover_in_air);
    Ok(())
}

#[test]
fn authored_information_is_applied_without_clearing_learned_knowledge() -> Result<()> {
    let recoil = battle::recoil::Parameters::load(&files())?;
    let mut template = profile();
    template.traits.initial_weakness_known = true;
    let mut ready = actor();
    ready.resistance_known = true;
    battle::profile::apply(&recoil, &template, &mut ready)?;
    assert!(ready.weakness_known && ready.resistance_known);
    template.traits.initial_weakness_known = false;
    battle::profile::apply(&recoil, &template, &mut ready)?;
    assert!(ready.weakness_known && ready.resistance_known);
    Ok(())
}

#[test]
fn condition_profiles_compose_saved_and_gear_layers_but_cannot_freeze_actors() -> Result<()> {
    use resonance_battle::conditions::{Conditions, Layers};
    let mut template = profile();
    template.initial_conditions = ConditionSet::of(&[AttackUp, Weak]);
    template.intrinsic_conditions = CastingSpeed.into();
    template.immunities = Curse.into();
    let mut owner = actor();
    owner.conditions = Conditions::new(Layers {
        base: PoisonMild.into(),
        intrinsic: AilmentResistance.into(),
        immunity: Paralysis.into(),
        ..Default::default()
    });
    let files = files();
    battle::profile::apply(
        &battle::recoil::Parameters::load(&files)?,
        &template,
        &mut owner,
    )?;
    let layers = owner.conditions.layers();
    assert_eq!(layers.base, ConditionSet::of(&[PoisonMild, AttackUp, Weak]));
    assert_eq!(layers.intrinsic, AilmentResistance.into());
    assert!(layers.equipment_overlay.is_empty());
    assert_eq!(
        owner.conditions.effective(),
        ConditionSet::of(&[PoisonMild, AttackUp, Weak, CastingSpeed, AilmentResistance])
    );
    assert_eq!(
        owner.conditions.immunity(),
        ConditionSet::of(&[Paralysis, Curse])
    );
    for intrinsic in [false, true] {
        let mut invalid = template.clone();
        if intrinsic {
            invalid.intrinsic_conditions = Petrified.into();
        } else {
            invalid.initial_conditions = Petrified.into();
        }
        let before = owner.conditions.clone();
        assert!(
            battle::profile::apply(
                &battle::recoil::Parameters::load(&files)?,
                &invalid,
                &mut owner
            )
            .is_err()
        );
        assert_eq!(owner.conditions, before);
    }
    Ok(())
}
