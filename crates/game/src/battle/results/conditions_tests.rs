//! Active conditions, saved ailments and Over Limit cross different lifecycle boundaries.
use super::{test_support::*, *};
use resonance_battle::{
    OverLimit, Side,
    conditions::{
        Condition::{AttackUp, Enchanted, Paralysis, PoisonMild, PoisonSevere},
        Conditions, Layers,
    },
};
use resonance_events::party::Poison;

impl Scenario {
    fn poisoned(&self, character: &CharacterKey) -> Result<bool> {
        Ok(self
            .live()
            .victory_context(&self.battle)?
            .party
            .iter()
            .find(|member| &member.character == character)
            .context("missing poison participant")?
            .poisoned)
    }

    fn reload_actor(
        &mut self,
        slot: usize,
        layers: Option<Layers>,
        charge: Option<OverLimit>,
    ) -> Result<()> {
        let id = self.actor_id(slot);
        let actor = self.actor(id);
        let conditions = layers.map_or_else(
            || {
                let mut active = actor.conditions.clone();
                active.reload_layers(active.layers(), Default::default());
                active
            },
            Conditions::new,
        );
        self.battle.refresh_result_member_conditions(
            id,
            actor.hp,
            actor.equipment.max_hp,
            actor.tp,
            actor.equipment.max_tp,
            charge.unwrap_or(actor.overlimit),
            actor.is_petrified(),
            conditions,
        )
    }

    fn from_save(formation: &[u8], saved: Party) -> Result<Self> {
        let mut native = Native::new(formation)?;
        native.party = saved;
        native.start()
    }
}

#[test]
#[ignore = "requires cooked party/profile/equipment assets; CPU only"]
fn strategy_and_equipment_preserve_live_conditions_and_enchantment() -> Result<()> {
    const WATER_ENCHANTMENT_ITEM: u16 = 44;
    let mut installed = Installed::new(&[4, 1], 2, &[])?;
    let party = &mut installed.party;
    party.members[3].ailments.paralysis = true;
    party.members[3]
        .queued_buffs
        .insert(resonance_events::party::StatBuff::AttackUp);
    give_item(party, &installed.source.session, WATER_ENCHANTMENT_ITEM, 1)?;
    let mut f = installed.start()?;
    let actor = f.leader();
    let initial = f.actor(actor).conditions.clone();
    f.advance_until(600, |f| {
        Ok(f.battle.phase() != BattlePhase::Entry
            && f.actor(actor).conditions.remaining(Paralysis) < initial.remaining(Paralysis))
    })?;
    // A live water enchantment must survive the same menu round trip as saved ailments.
    let item = native_item_id(&f.live().session, WATER_ENCHANTMENT_ITEM)?;
    f.use_item(actor, item)?;
    let before = f.actor(actor).conditions.clone();
    for condition in [Paralysis, AttackUp] {
        assert!(before.remaining(condition).unwrap() > 0);
        assert!(before.remaining(condition) < initial.remaining(condition));
    }
    assert!(before.base().contains(Enchanted));
    let elements = f.actor(actor).elements;
    assert_eq!(elements.enchantment, Some(resonance_battle::Element::Water));
    for page in [crate::menu::Page::Strategy, crate::menu::Page::Equip] {
        if page == crate::menu::Page::Strategy {
            f.open(page, 0)?;
            f.lifecycle.live_mut().finish_strategy(&mut f.battle)?;
        } else {
            refresh_equipment(f.lifecycle.live_mut(), &mut f.battle)?;
        }
        assert_eq!(f.actor(actor).conditions, before, "{page:?}");
        assert_eq!(f.actor(actor).elements, elements, "{page:?}");
    }
    f.step()?;
    for condition in [Paralysis, AttackUp] {
        assert_eq!(
            f.actor(actor).conditions.remaining(condition),
            before.remaining(condition).map(|ticks| ticks - 1)
        );
    }
    Ok(())
}

resonance_content::scenarios! {
    petrification_and_vitals_commit_without_actor_models(@owned mut native = Native::new(&[1, 3])?) {
        {
            native.party.members[2].ailments.petrified = true;
            let mut f = native.stage(|actors, _| actors[0].hp -= 1)?;
            f.lifecycle.live_mut().sync_party(&f.battle)?;
            let saved = f.escape_save()?;
        } => [
            saved.members[2].ailments.petrified,
            saved.members[0].hp => f.field.members[0].hp - 1,
        ];
        { let next = Scenario::from_save(&[1, 3], saved)?; } => [
            next.battle.actors()[1].availability => ActorAvailability::Petrified,
        ];
    }

    saved_poison_roundtrips_through_completion_and_fresh_entry(@owned mut native = Native::new(&[4, 1])?) {
        {
            native.party.members[3].ailments.poison = Poison::Both;
            let mut f = native.start()?;
        } => [
            f.battle.ledger().achievements[0].poisoned_at_entry,
            !f.battle.ledger().achievements[1].poisoned_at_entry,
        ];
        {
            let original = serde_json::to_value(&f.field)?;
            let saved = f.escape_save()?;
        } => [
            saved.members[3].ailments.poison => Poison::Both,
            serde_json::to_value(&f.field)? => original,
        ];
        {
            let next = Scenario::from_save(&[4, 1], saved)?;
            let actor = &next.battle.actors()[0];
        } => [
            actor.conditions.base().intersection(POISON) => POISON,
            actor.conditions.periodic_effects().len() => 2,
            actor.availability => ActorAvailability::Active,
            next.poisoned(&native_key(&next.live().session, 4)?)?,
            !next.battle.actors()[1].conditions.base().intersects(POISON),
        ];
    }

    #[ignore = "requires composed Poison/Petrify/Items/profile/script publications; CPU only"]
    real_panacea_and_miracle_clear_saved_poison_through_candidate_item_and_finish(
        @owned mut installed = Installed::new(&[4, 1], 2, &[])?; selector in [10, 12]
    ) {
        {
            installed.party.members[0].ailments.poison = Poison::Both;
            let mut f = installed.enter()?;
            let (user, owner) = f.live().setup.actors[0].clone();
            let (target, character) = f.live().setup.actors[1].clone();
            let (key, item) = f.item(selector)?;
            let candidate = f.lifecycle.live_mut();
            give_item(&mut candidate.party, &candidate.session, selector, 1)?;
            let uses = |p: &Party| p.battles.items.get(&owner).copied().unwrap_or(0);
            let poison = |p: &Party| p.member(&character).expect("missing participant").ailments.poison;
            let before = uses(f.party());
            let prior = f.actor(target).clone();
        } => [f.battle.item_target_eligible(item, target)?];
        {
            let request = Release { user, target, item };
            f.release(request)?;
            let current = f.actor(target);
        } => [
            !f.battle.is_diagnostic(),
            !current.conditions.base().intersects(POISON),
            current.tp => prior.tp,
            current.hp <= prior.hp,
            !f.battle.item_target_eligible(item, target)?,
            !f.poisoned(&character)?,
            f.battle.ledger().achievements[target].poisoned_at_entry,
            !f.party().items.contains_key(&key),
            f.battle.ledger().achievements[user].items => 1,
            uses(f.party()) => before,
        ];
        { f.lifecycle.live_mut().sync_party(&f.battle)?; } => [poison(f.party()) => Poison::None];
        { let saved = f.escape_save()?; } => [
            uses(&saved) => before + 1,
            poison(&saved) => Poison::None,
            poison(&f.field) => Poison::Both,
        ];
    }

    results_query_and_reward_grade_read_effective_poison_but_export_reads_base(
        @owned mut f = full_vitals_victory()?;
        (base, intrinsic, equipment_overlay, query, grade, saved) in [
            (None, None, false, false, 400, Poison::None),
            (Some(PoisonMild), None, false, true, 300, Poison::Mild),
            (None, Some(PoisonSevere), false, true, 300, Poison::None),
            (None, None, true, true, 300, Poison::None),
        ]
    ) {
        {
            let layers = Layers {
                base: base.map(Into::into).unwrap_or_default(),
                intrinsic: intrinsic.map(Into::into).unwrap_or_default(),
                equipment_overlay: if equipment_overlay { POISON } else { Default::default() },
                ..Default::default()
            };
            let (id, character) = f.live().setup.actors[0].clone();
            f.reload_actor(0, Some(layers), None)?;
        } => [f.poisoned(&character)? => query];
        {
            f.award()?;
            let member = f.party().member(&character).context("result member is missing")?;
        } => [
            f.live().results.as_ref().unwrap().grade => grade,
            member.ailments.poison => saved,
            f.actor(id).conditions.layers() => layers,
        ];
    }
}

fn full_vitals_victory() -> Result<Scenario> {
    let mut scene = Native::new(&[4, 1])?.stage(|actors, _| {
        for actor in actors {
            actor.hp = if actor.side == Side::Enemy {
                0
            } else {
                actor.equipment.max_hp
            };
            actor.tp = actor.equipment.max_tp;
        }
    })?;
    scene.victory()?;
    Ok(scene)
}

#[test]
fn construct_rewards_keeps_partial_charge_and_clears_full_or_active_overlimit() -> Result<()> {
    // Gauge at reward entry, remaining live charge, saved percentage.
    let gauges = [
        (OverLimit::new(999)?, 999, 99),
        (OverLimit::new(1000)?, 0, 0),
        (OverLimit::active(1250)?, 0, 0),
        (OverLimit::active(17)?, 0, 0),
    ];
    let mut f = Native::new(&[4, 1, 2, 3])?.stage(|actors, _| defeat(actors, Side::Enemy))?;
    f.victory()?;
    for (slot, (gauge, _, _)) in gauges.iter().enumerate() {
        f.reload_actor(slot, None, Some(*gauge))?;
    }
    f.award()?;
    for ((id, character), (_, live, saved)) in f.live().setup.actors.iter().zip(gauges) {
        let gauge = f.actor(*id).overlimit;
        assert_eq!(gauge.charge(), live, "{character}");
        assert!(!gauge.is_active());
        let member = f
            .live()
            .party
            .member(character)
            .context("missing recipient")?;
        assert_eq!(member.overlimit, saved, "{character}");
    }
    assert!(
        preserves!(f.lifecycle.live_mut().construct_rewards(&mut f.battle);
            f.battle.random_state(), f.party_value()?,
        )
        .is_err()
    );
    let restored: Party = serde_json::from_value(f.party_value()?)?;
    assert_eq!(restored.members[1].overlimit, 0);
    assert!(f.field.members.iter().all(|member| member.overlimit == 0));
    Ok(())
}
