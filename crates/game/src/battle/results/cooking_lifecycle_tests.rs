//! Meals share admission with their prompt and publish one complete result transaction.
use super::item_tests::{PreparedFixture, native_battle, native_fixture};
use super::*;
use resonance_battle::{Control, Side, conditions::Condition};
use resonance_content::menu_data::{
    CookingData, FoodPreferences, Ingredient, MealEffect, Recipe, RecipeCook, RecipeGrade,
};
use resonance_events::party::{CookingError, Poison, StatBuff};

fn recipe() -> RecipeKey {
    super::super::rewards::tests::key(0)
}
fn ingredient() -> ItemKey {
    super::super::rewards::tests::key(1)
}
fn meal(party: &mut Party, menus: &mut MenuData) {
    menus.cooking = CookingData {
        recipes: [(
            recipe(),
            Recipe {
                order: 0,
                required: vec![Ingredient::Item(ingredient())],
                cooks: party
                    .members
                    .iter()
                    .map(|member| {
                        (
                            member.character.clone(),
                            RecipeCook {
                                base_stars: 1,
                                grades: std::array::from_fn(|_| RecipeGrade {
                                    effects: MealEffect::ALL.to_vec(),
                                    recovery: 40,
                                    extras: vec![],
                                }),
                            },
                        )
                    })
                    .collect(),
            },
        )]
        .into(),
        groups: Default::default(),
        preferences: party
            .members
            .iter()
            .map(|member| {
                (
                    member.character.clone(),
                    FoodPreferences {
                        likes: vec![],
                        dislikes: vec![],
                    },
                )
            })
            .collect(),
        bonus_skill: None,
        affinity_owner: None,
    };
    party.formation = party.members[..3]
        .iter()
        .map(|member| member.character.clone())
        .collect();
    party.cooking.chef = party.members[0].character.clone();
    party.cooking.known.insert(recipe());
    party.cooking.recipe = Some(recipe());
    party.items = [(ingredient(), 3)].into();
    for member in &mut party.members {
        member.hp = 1;
        member.tp = 0;
        member.luck = 0;
    }
    party.members[1].ailments.poison = Poison::Both;
    party.members[2].hp = 0;
}

#[test]
fn required_slots_cannot_spend_the_same_ingredient_twice() -> Result<()> {
    let (_, _, _, mut party) = super::super::rewards::tests::reward_fixture();
    let (mut menus, _) = super::super::party::projection_tests::fixture()?;
    meal(&mut party, &mut menus);
    let bread = ingredient();
    let other = ItemKey::new("items/other")?;
    let group = resonance_content::cooking::GroupKey::new("cooking/groups/either")?;
    menus
        .items
        .insert(other.clone(), menus.items[&bread].clone());
    menus.cooking.groups.insert(
        group.clone(),
        resonance_content::menu_data::IngredientGroup {
            category: 0,
            items: vec![bread.clone(), other.clone()],
        },
    );
    menus.cooking.recipes.get_mut(&recipe()).unwrap().required =
        vec![Ingredient::Any(group), Ingredient::Item(bread.clone())];
    party.items = [(bread.clone(), 1)].into();
    assert_eq!(
        party
            .cook(&menus, || panic!("rejected meal rolled"))
            .unwrap_err(),
        CookingError::MissingIngredients
    );
    assert_eq!(party.items[&bread], 1);
    party.items.insert(other.clone(), 1);
    let cooked = party.cook(&menus, || 0).unwrap();
    assert_eq!(cooked.ingredients, [other, bread]);
    assert!(party.items.is_empty());
    Ok(())
}

#[test]
fn meal_admission_and_outcomes_do_not_depend_on_random_seeds() -> Result<()> {
    let (_, _, _, mut party) = super::super::rewards::tests::reward_fixture();
    let (mut menus, _) = super::super::party::projection_tests::fixture()?;
    meal(&mut party, &mut menus);
    // The chef may be in reserve; formation position is independent of character ID.
    party.formation = party.members[1..8]
        .iter()
        .chain(&party.members[..1])
        .map(|m| m.character.clone())
        .collect();
    assert_eq!(
        party
            .cooking_chef_index(&menus)
            .map(|index| &party.members[index].character),
        Ok(&party.members[0].character)
    );
    for reason in [
        CookingError::UnavailableCook,
        CookingError::UnknownRecipe,
        CookingError::MissingIngredients,
        CookingError::Full,
    ] {
        let mut rejected = party.clone();
        match reason {
            CookingError::UnavailableCook => {
                rejected.formation.pop();
            }
            CookingError::UnknownRecipe => rejected.cooking.known.clear(),
            CookingError::MissingIngredients => rejected.items.clear(),
            CookingError::Full => rejected.cooking.full = true,
        }
        let before = serde_json::to_value(&rejected)?;
        assert_eq!(rejected.cooking_chef_index(&menus), Err(reason));
        assert_eq!(
            rejected
                .cook(&menus, || panic!("rejected meal drew randomness"))
                .unwrap_err(),
            reason
        );
        assert_eq!(serde_json::to_value(&rejected)?, before);
    }
    party.members[0].hp = 0;
    assert_eq!(
        party.cooking_chef_index(&menus),
        Err(CookingError::UnavailableCook)
    );
    party.members[0].hp = 1;
    party.members[0].ailments.petrified = true;
    assert_eq!(
        party.cooking_chef_index(&menus),
        Err(CookingError::UnavailableCook)
    );
    party.members[0].ailments.petrified = false;
    party.members[1].ailments.petrified = true;
    for (rolls, success, has_effects) in [
        ([0, 0], true, true),
        ([99, 50], false, true),
        ([99, 0], false, false),
    ] {
        let mut attempt = party.clone();
        let mut rolls = rolls.into_iter();
        let dish = attempt
            .cook(&menus, || rolls.next().unwrap_or(0))
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(dish.success, success);
        assert_eq!(attempt.cooking.last_success, success);
        assert_eq!(dish.effects.is_empty(), !has_effects);
        assert_eq!(attempt.items[&ingredient()], 2);
        assert_eq!(
            attempt.members[0].cooking[&recipe()],
            if success { 1 } else { 2 }
        );
        assert_eq!(attempt.members[0].hp > 1, has_effects);
        assert_eq!(attempt.members[1].ailments.petrified, !has_effects);
        assert_eq!(
            attempt.members[1].ailments.poison == Poison::None,
            has_effects
        );
        assert_eq!(attempt.members[2].hp > 0, has_effects);
        assert_eq!(attempt.members[1].queued_buffs.is_empty(), !has_effects);
        assert_eq!(attempt.cooking_chef_index(&menus), Err(CookingError::Full));
        assert_eq!(
            attempt
                .cook(&menus, || panic!("second meal drew randomness"))
                .unwrap_err(),
            CookingError::Full
        );
        assert_eq!(attempt.items[&ingredient()], 2);
    }
    Ok(())
}

#[test]
fn result_meal_publishes_once_after_all_recipients_are_ready() -> Result<()> {
    let PreparedFixture {
        mut candidate,
        mut battle,
        field,
        ..
    } = native_fixture(
        &[1, 2, 3],
        |party, _, menus| {
            meal(party, menus);
            // A practiced, lucky chef guarantees success without fixing a random sequence.
            party.members[0].cooking.insert(recipe(), 6);
            party.members[0].luck = 200;
            party.members[0].base_stats[1] = 250;
            Ok(())
        },
        |mut actors, _| {
            for actor in &mut actors {
                if actor.side == Side::Enemy {
                    actor.hp = 0;
                    actor.availability = ActorAvailability::Dead;
                }
            }
            actors[2].availability = ActorAvailability::Absent;
            // Combat-only conditions must not become persistent meal effects.
            actors[0].conditions = resonance_battle::conditions::Conditions::new(
                resonance_battle::conditions::Layers {
                    base: Condition::Flare.into(),
                    intrinsic: Condition::Guard.into(),
                    ..Default::default()
                },
            );
            native_battle(actors)
        },
    )?;
    assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
    battle.retire_combat()?;
    let (chef, character) = candidate.setup.actors[0].clone();
    candidate.selection = Some(Selection {
        actor: chef,
        character: character.clone(),
        pose: None,
        group: None,
        voice: None,
    });
    candidate.prepare_results(&mut battle)?;
    assert_eq!(candidate.party.members[0].tp, 20);
    assert_eq!(battle.actors()[chef.index()].tp, 20);
    assert_eq!(
        candidate
            .results
            .as_ref()
            .unwrap()
            .cook_prompt
            .as_ref()
            .map(|chef| &chef.character),
        Some(&character)
    );
    let notices = candidate.results.as_ref().unwrap().notices.clone();
    let field_before = serde_json::to_value(&field)?;

    // A bad later recipient rejects every write, including spending and random advancement.
    let maximum = candidate.party.members[2].base_stats[0];
    candidate.party.members[2].base_stats[0] = 0;
    let before = serde_json::to_value(&candidate.party)?;
    let random = candidate.gameplay_random;
    let frame = battle.snapshot();
    assert!(
        candidate
            .cook(&mut battle)
            .unwrap_err()
            .to_string()
            .contains("invalid cooking reload vitals")
    );
    assert_eq!(serde_json::to_value(&candidate.party)?, before);
    assert_eq!(candidate.gameplay_random, random);
    assert_eq!(battle.snapshot(), frame);
    assert_eq!(candidate.results.as_ref().unwrap().notices, notices);
    candidate.party.members[2].base_stats[0] = maximum;

    candidate.update_cooking(&mut battle)?;
    assert!(candidate.party.cooking.full);
    assert_eq!(candidate.party.items[&ingredient()], 2);
    assert_eq!(candidate.party.members[0].overlimit, 5);
    assert!(candidate.party.members[0].tp > 20);
    assert_eq!(battle.actors()[chef.index()].overlimit.saved_percent(), 5);
    let results = candidate.results.as_ref().unwrap();
    assert_eq!(&results.notices[..notices.len()], notices);
    assert_eq!(
        results.notices.last(),
        Some(&ResultNotice::Cooking {
            character: character.clone(),
            recipe: recipe(),
            success: true
        })
    );
    assert_eq!(results.cook_prompt, None);
    for (id, character) in &candidate.setup.actors {
        let actor = &battle.actors()[id.index()];
        let member = candidate
            .party
            .member(character)
            .context("meal recipient is missing")?;
        assert_eq!(actor.hp, i32::from(member.hp));
        assert_eq!(actor.tp, member.tp);
        assert!(actor.hp > 0);
        assert_eq!(
            actor.availability,
            if character == &candidate.party.members[Character::Genis.index()].character {
                ActorAvailability::Absent
            } else {
                ActorAvailability::Active
            }
        );
        assert_eq!(member.ailments, Default::default());
        assert!(member.queued_buffs.contains(&StatBuff::AttackUp));
    }
    assert!(
        !battle.actors()[chef.index()]
            .conditions
            .effective()
            .intersects(ConditionSet::of(&[Condition::Flare, Condition::Guard]))
    );
    let party = serde_json::to_value(&candidate.party)?;
    let random = candidate.gameplay_random;
    let frame = battle.snapshot();
    let notices = candidate.results.as_ref().unwrap().notices.clone();
    candidate.update_cooking(&mut battle)?;
    assert_eq!(serde_json::to_value(&candidate.party)?, party);
    assert_eq!(candidate.gameplay_random, random);
    assert_eq!(battle.snapshot(), frame);
    assert_eq!(candidate.results.as_ref().unwrap().notices, notices);
    assert_eq!(serde_json::to_value(&field)?, field_before);

    let menus = candidate.menus.clone();
    let session = candidate.session.clone();
    candidate.accept_victory()?;
    let outcome = battle.finish_result()?.outcome.context("missing result")?;
    let completed = candidate.finish(&battle, &outcome)?;
    assert_eq!(completed.gameplay_random, random);
    assert_eq!(completed.party.items[&ingredient()], 2);
    assert!(completed.party.cooking.full);
    assert_eq!(completed.party.members[0].cooking[&recipe()], 7);
    let member = &completed.party.members[1];
    let loadout = super::super::party::loadout(&menus, member, &session)?;
    let next = super::super::party::actor(&loadout, member, Control::Manual, [0.; 3], 0.)?;
    assert!(next.hp > 0 && !next.is_petrified());
    assert!(next.conditions.base().contains(Condition::AttackUp));
    assert_eq!(member.ailments.poison, Poison::None);
    Ok(())
}
