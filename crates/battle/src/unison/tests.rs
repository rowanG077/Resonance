use super::*;
use crate::tests::prelude::*;
use crate::tests::scenario::{Step::Hold, formation};
use crate::{
    ActionDefinition, ActionRequest, AttackEntry, AttackEvent, BattleClock, BattleFrame,
    BattleInput,
    BattleResult::Victory,
    EntryCondition, MeleeDefinition,
    NormalAttack::{Finisher, Neutral},
    PreparedAttack, RecoveryBenefit, RecoveryTargets, ResourceId,
    knockdown::Recovery,
    tests::{self, action_request, counted_techniques},
};
use UnisonCompletion::{Cancelled, NoCombination};
use resonance_content::battle_action::Command as Op;
const BASE: ActionKey = ActionKey(0);
const PRIMARY: TechniqueId = TechniqueId(1);
const ICE: TechniqueId = TechniqueId(2);
const LEADER: ActorId = ActorId(0);
const PARTNER: ActorId = ActorId(1);
// Actor 2 is the enemy in the default two-person roster.
const ENEMY: ActorId = ActorId(2);
const STEP_FORWARD: AttackEvent = AttackEvent::Command(Op::forward(3.));

scenarios! {
    setup { let mut battle = fixture(false); }

    formation_rotation_keeps_each_unison_opener_with_its_character {
        let original = battle.unison.definition.clone().unwrap();
        battle.unison.reorder_party(&[PARTNER, LEADER]);
        let reordered = &battle.unison.configured().members;
        for (slot, source) in [1, 0].into_iter().enumerate() {
            assert_eq!(reordered[slot].actor, ActorId(source as u8));
            assert_eq!(reordered[slot].opener, original.members[source].opener);
        }
    }

    unison_cannot_bypass_activation_requirements {
        let definition = Arc::unwrap_or_clone(battle.unison.definition.take().unwrap());
        assert!(battle.can_assign_unison_arte(LEADER, PRIMARY));
        let tech = battle.rules_mut().technique_mut(0, BASE);
        tech.capabilities.requires_overlimit = true;
        assert!(!battle.can_assign_unison_arte(LEADER, PRIMARY));
        let error = battle.configure_unison(definition).unwrap_err();
        assert!(
            error.to_string().contains("unprepared Unison arte"),
            "{error}"
        );
    }

    windup_frames_the_initiator_then_returns_to_the_fight {
        let initiator = PARTNER;
        definition_mut(&mut battle).members[1].opener_contact_ticks = 8;
        battle.actors[1].control = Control::Manual;
        battle.actors[0].position = [-286., 0., 0.];
        battle.actors[1].position = [-32.5, 0., 0.];
        battle.actors[2].position = [286., 0., 0.];
        let camera = crate::camera::Camera::new(
            crate::CameraDefinition::fixture(true),
            &battle.actors,
            ActorId(2),
        )?;
        battle.camera = Some(camera);
        battle.play(Wait(30))?;
        let wide = battle.camera.as_ref().unwrap().frame();
        let start = battle.step(activate(initiator))?;
        assert!(start.camera.unwrap().focus[0] < wide.focus[0]);
        battle.play(Wait(u32::from(WINDUP_TICKS - 1)))?;
        let close = battle.idle()?.camera.unwrap();
        assert_eq!([close.focus[0], close.focus[2]], [-32.5, 0.]);
        assert!((close.radius - 1900.).abs() < 0.1);
        assert!(close.radius < wide.radius);

        let swing = battle.idle()?;
        assert_eq!(swing.unison.unwrap().phase, Opening);
        assert!(swing.camera.unwrap().focus[0] > close.focus[0]);
        battle.play(Wait(6))?;
        let pullback = battle.idle()?.camera.unwrap();
        // At this distance the recorded camera is already easing back at ordinary speed.
        assert!((pullback.eye[2] - 2273.).abs() < 3., "{pullback:?}");

        // Land the opener off the combat line with one update of scene framing left.
        battle.actors[2].position = [-32.5, 0., 100.];
        let opener = battle.unison.current().opener_action.unwrap();
        battle.resolve_test_melee(initiator, opener, hit(1, false).hit, 200.)?;
        let camera = battle.camera.as_mut().unwrap();
        camera.request_scene(crate::SpellCamera {
            bounds: resonance_content::battle_scene::CameraBounds {
                minimum_distance: 3000.,
                minimum_elevation: 60.,
            },
            duration: 1,
        });
        let selection = battle.idle()?;
        assert_eq!(selection.unison.unwrap().phase, Selecting);
        battle.play(Wait(u32::from(FIRST_SELECTION_TICKS) + 1))?;
        let held = battle.camera.as_ref().unwrap().frame();
        assert_eq!(held.yaw, pullback.yaw);
        assert!(held.focus[2] > pullback.focus[2] && held.pitch > pullback.pitch);

        let staged = battle.clone().step(select(1))?;
        assert_eq!(staged.unison.unwrap().phase, Staging);
        let timeout = battle.idle()?;
        assert!(timeout.unison.is_none());
        let timeout = timeout.camera.unwrap();
        for resumed in [staged.camera.unwrap(), timeout] {
            assert!(resumed.yaw > held.yaw && resumed.pitch > held.pitch);
        }
    } => [battle.idle()?.camera.unwrap().pitch < timeout.pitch];

    opener_restores_carried_visibility_on_a_miss_and_at_staging {
        let member = &mut definition_mut(&mut battle).members[0];
        member.opener_contact_ticks = 1;
        let opener = member.opener;
        let [sword, shield] = [0, 1].map(|slot| Some(crate::WeaponSlot(slot)));
        attack_mut(&mut battle, opener).events = vec![
            (
                0,
                AttackEvent::Command(Op::WeaponVisibility(vec![(sword, true), (shield, true)])),
            ),
            (
                0,
                AttackEvent::Command(Op::WeaponVisibility(vec![(sword, false)])),
            ),
        ];
        let mut body = tests::model_definition(1, [(1, 30.)]);
        tests::attach_weapon(&mut body, sword, true);
        tests::attach_weapon(&mut body, shield, false);
        battle.show_owner(body)?;
        let visible = |battle: &mut Battle| -> Result<_> {
            let mut frame = battle.snapshot();
            battle.advance_models(&mut frame, BattleClock::Held, false)?;
            Ok([frame.weapons[0].visible, frame.weapons[1].visible])
        };
        let action = opening(&mut battle);
        assert_eq!(visible(&mut battle)?, [false, true]);
        let mut miss = battle.clone();
        assert!(miss.idle()?.unison.is_none());
        // On a miss the opener finishes as an ordinary action.
        miss.play(Wait(8))?;
        assert_eq!(visible(&mut miss)?, [true, false]);

        battle.unison_opener_contact(LEADER, action, ActorId(2), true);
        advance_to_phase(&mut battle, Selecting, 1);
    } => [
        battle.step(select(1))?.unison.unwrap().phase => Staging,
        visible(&mut battle)? => [true, false],
    ];
}

// Deliberately synthetic timings and artwork: these cases exercise runtime ownership.
fn hit(power: u16, finisher_grade: bool) -> Arc<MeleeDefinition> {
    tests::fixed_melee(
        crate::HitRule {
            arte: true,
            finisher_grade,
            ..crate::tests::fixed_hit(power)
        },
        200.,
        200.,
    )
}

fn offensive(action: ActionKey, catalogue: u16) -> crate::PreparedTechnique {
    let mut row = tests::technique(action, catalogue);
    row.capabilities.offensive = true;
    row
}

fn fixture(combination: bool) -> Battle {
    party_fixture(combination, [0, 1])
}

fn party_fixture<const N: usize>(combination: bool, participants: [u8; N]) -> Battle {
    let count = usize::from(*participants.last().unwrap()) + 1;
    configure(party(count), combination, participants)
}

fn party(party_len: usize) -> crate::PreparedBattle {
    let leader = (Side::Party, Control::Manual);
    let partner = (Side::Party, Control::Auto);
    let rows = std::iter::once(leader)
        .chain(std::iter::repeat_n(partner, party_len - 1))
        .chain([(Side::Enemy, Control::Auto)])
        .enumerate()
        .map(|(i, (side, control))| (side, control, [i as f32 * 30., 0.]));
    let mut party = formation(1, Some(2.), rows);
    let strike = |grade| AttackEvent::strike(hit(50, grade), 1);
    let attack = ActionDefinition::timeline(12, 9, [(0, strike(false)), (2, strike(true))]);
    assert_eq!(party.resources.actions.insert(attack), BASE);
    let mut control = party.controls(1., tests::attack(1));
    Arc::make_mut(&mut control).turn_ticks = 1;
    for (i, actor) in party.actors.iter_mut().enumerate() {
        actor.tp = 0;
        if actor.side == Side::Party {
            actor.control_slot = crate::ControllerPort::from_index(i).unwrap();
            let setup = &mut party.resources.actor_setup[i];
            setup.control = Some(control.clone());
            setup.techniques.push(offensive(BASE, 1));
            setup.repertoire =
                crate::learning::Repertoire::new(counted_techniques(&[1], &[(1, 0)]));
        }
    }
    party.with_unison_gauge(0, true, true).unwrap()
}

fn configure<const N: usize>(
    mut prepared: crate::PreparedBattle,
    combination: bool,
    participants: [u8; N],
) -> Battle {
    let openers = participants.map(|_| prepared.resources.actions.insert(tests::action(8)));
    let mut battle = prepared.finish().unwrap();
    let effect = EffectAppearance::fixture(1, 1);
    battle
        .configure_unison(UnisonDefinition {
            members: participants
                .into_iter()
                .zip(openers)
                .map(|(index, opener)| UnisonMember {
                    actor: ActorId(index),
                    selected: Some(PRIMARY),
                    opener,
                    opener_contact_ticks: 3,
                    windup_motion: MotionBinding {
                        model: ResourceId(1),
                        clip: 1,
                    },
                    prelude_voice: None,
                    windup_voice: None,
                    artes: vec![UnisonArte {
                        action: BASE,
                        ingredient: PRIMARY,
                        duration: 24,
                        distance: 10.,
                        altitude: 0.,
                        draw_resolved_start: false,
                    }],
                    short_weapon: false,
                })
                .collect(),
            variant_durations: Default::default(),
            host: Host {
                placement: [[-1., 0., 0.], [1., 0., 0.], [0., 0., -1.], [0., 0., 1.]],
                minimum_distance: 1.,
                short_weapon_penalty: 0.,
                restore_height: 0.,
                windup_rate: Pose::default().rate,
                windup_color: [1, 2, 3],
                entry_recovery: 0,
                combination_recovery: 0,
                prelude: resonance_content::battle_unison::Prelude {
                    first_x: -10.,
                    spacing: 20.,
                    mirrored_scenes: vec![],
                    duration: 60,
                    camera_eye: [0., 100., 100.],
                    camera_target: [0.; 3],
                    color: [64; 3],
                },
            },
            immune_targets: Default::default(),
            retain_gauge: false,
            windup_effect: effect,
            windup_sound: Sound::Stream(1),
            recipes: if combination {
                vec![UnisonRecipe {
                    id: crate::UnisonRecipeId(1),
                    duration: 24,
                    camera_pitch: 0.,
                    mirrored: false,
                    ingredients: vec![[PRIMARY; 2]],
                    execution: Some(UnisonCombination {
                        roles: std::array::from_fn(|index| {
                            vec![UnisonRole {
                                actor: ActorId(participants[index]),
                                action: BASE,
                                placement: None,
                                visible: index == 0,
                                temporary_weapons: vec![],
                            }]
                        }),
                        color: Some([32; 3]),
                        voices: vec![],
                    }),
                }]
            } else {
                vec![]
            },
            damage_bonus: false,
        })
        .unwrap();
    battle
}

fn attack_mut(battle: &mut Battle, action: ActionKey) -> &mut PreparedAttack {
    tests::attack_mut(&mut battle.rules_mut().actions.entries[action.0])
}

impl UnisonFrame {
    fn participants(&self) -> Vec<ActorId> {
        self.selected_actions
            .iter()
            .map(|&(actor, _)| actor)
            .collect()
    }
}

impl State {
    fn current(&self) -> &Run {
        self.run.as_ref().expect("expected an active Unison")
    }
    fn configured(&self) -> &UnisonDefinition {
        self.definition
            .as_deref()
            .expect("expected a configured Unison")
    }
}

fn definition_mut(battle: &mut Battle) -> &mut UnisonDefinition {
    Arc::make_mut(battle.unison.definition.as_mut().unwrap())
}

fn set_spell(battle: &mut Battle, member: usize, spell: ActionDefinition, duration: u16) {
    let actor = battle.unison.configured().members[member].actor;
    let action = battle.rules_mut().actions.insert(spell);
    let technique = &mut battle.rules_mut().actor_setup[actor].techniques[0];
    technique.action = action;
    technique.capabilities.spell = true;
    let arte = &mut definition_mut(battle).members[member].artes[0];
    arte.action = action;
    arte.duration = duration;
}

fn opening(battle: &mut Battle) -> ActionId {
    let starts = battle.ledger.achievements[0].unison_starts;
    let frame = battle.step(activate(LEADER)).unwrap();
    assert_eq!(frame.unison.unwrap().phase, Windup);
    assert_eq!(battle.ledger.achievements[0].unison_starts, starts + 1);
    assert_eq!(battle.unison_gauge(), 0);
    advance_to_phase(battle, Opening, 70);
    battle.unison.current().opener_action.unwrap()
}

#[track_caller]
fn advance_to_phase(battle: &mut Battle, phase: UnisonPhase, max_ticks: usize) {
    battle
        .idle_until(max_ticks, |_, frame| {
            frame.unison.as_ref().unwrap().phase == phase
        })
        .unwrap_or_else(|error| panic!("Unison did not reach {phase:?}. {error}"));
}

fn arte_request(actor: ActorId) -> ActionRequest {
    action_request(actor.0, BASE, 2)
}

fn activate(actor: ActorId) -> BattleInput {
    BattleInput {
        unison: Some(UnisonInput::Activate(actor)),
        ..Default::default()
    }
}

fn select(pressed_slots: u8) -> BattleInput {
    BattleInput {
        unison: Some(UnisonInput::Select { pressed_slots }),
        ..Default::default()
    }
}

fn combination_mut(battle: &mut Battle) -> &mut UnisonCombination {
    definition_mut(battle).recipes[0]
        .execution
        .as_mut()
        .unwrap()
}

fn actor_positions(battle: &Battle) -> Vec<[f32; 3]> {
    battle.actors.iter().map(|actor| actor.position).collect()
}

fn draw_snapshot(battle: &mut Battle) -> Result<BattleFrame> {
    let mut frame = battle.snapshot();
    let clock = frame.clock;
    battle.advance_models(&mut frame, clock, true)?;
    Ok(frame)
}

fn contact(battle: &mut Battle, action: ActionId) {
    battle
        .resolve_test_melee(LEADER, action, hit(1, false).hit, 200.)
        .unwrap();
}

fn reach_selection(battle: &mut Battle) {
    let opener = opening(battle);
    contact(battle, opener);
    advance_to_phase(battle, Selecting, 4);
}

fn select_members(battle: &mut Battle, slots: &[u8]) {
    reach_selection(battle);
    for &slot in slots {
        battle.step(select(1 << slot)).unwrap();
    }
}

fn complete_unison(mut battle: Battle, slots: &[u8]) -> UnisonCompletion {
    select_members(&mut battle, slots);
    advance_to_phase(&mut battle, Restoring, 140);
    battle.idle().unwrap();
    battle.last_unison_completion().unwrap().clone()
}

scenarios! {
    setup { let mut battle = fixture(true); }

    failed_unison_placement_releases_the_scene_and_weapons_without_completion {
        let sword = Some(crate::WeaponSlot(0));
        let mut body = model_definition(1, [(1, 30.)]);
        tests::attach_weapon(&mut body, sword, true);
        battle.show_owner(body)?;
        select_members(&mut battle, &[0]);
        assert_eq!(battle.unison.current().phase, Staging);
        battle.models.set_weapon_visibility(LEADER, sword, false)?;
        assert!(!draw_snapshot(&mut battle)?.weapons[0].visible);

        // The target has no model, so placement fails after taking the scene snapshot.
        let error = battle.idle().unwrap_err();
        assert!(error.to_string().contains("Unison placement"), "{error}");
        let frame = draw_snapshot(&mut battle)?;
    } => [
        frame.unison.is_none(),
        frame.weapons[0].visible,
        battle.last_unison_completion().is_none(),
        battle.idle().is_err(),
    ];

    unison_advances_past_maximum_and_extended_deadlines {
        let definition = definition_mut(&mut battle);
        definition.host.entry_recovery = u16::MAX - definition.members[0].artes[0].duration;
        definition.host.prelude.duration = u16::MAX;
        definition.recipes[0].duration = u16::MAX;
        definition.host.combination_recovery = 20;
        select_members(&mut battle, &[0]);
        advance_to_phase(&mut battle, Executing, 1);

        // The second participant joins on the last tick of the first recovery.
        let max = u32::from(u16::MAX);
        let run = battle.unison.run.as_mut().unwrap();
        assert_eq!(run.deadline, max);
        run.elapsed = max;
        battle.step(select(2))?;
        for (phase, deadline) in [
            (Executing, 2 * max),
            (CombinationPose, max),
            (Combined, max + 20),
        ] {
            let run = battle.unison.run.as_mut().unwrap();
            assert_eq!((run.phase, run.deadline), (phase, deadline));
            run.elapsed = deadline;
            let last = battle.idle()?.unison.unwrap();
            assert_eq!((last.phase, last.elapsed), (phase, deadline + 1));
            battle.idle()?;
        }
        observe!(battle.unison.current().phase => Restoring, battle.idle()?.unison.is_none());
    }

    canonical_ingredient_selects_the_matching_recipe_in_role_order {
        let definition = definition_mut(&mut battle);
        // The first actor's selected technique is still 1, but matches ingredient 7.
        definition.members[0].artes[0].ingredient = TechniqueId(7);
        let mut recipe = definition.recipes[0].clone();
        recipe.id = UnisonRecipeId(2);
        recipe.ingredients = vec![[TechniqueId(7), PRIMARY]];
        definition.recipes.push(recipe);
    } => [complete_unison(battle, &[1, 0]) => executed(2, [0, 1])];

    interchangeable_roles_use_distinct_actors_in_input_order {
        let [first, second] = &mut combination_mut(&mut battle).roles;
        first.push(second[0].clone());
        second.push(first[0].clone());
    } => [complete_unison(battle, &[1, 0]) => executed(1, [1, 0])];

    elemental_spell_keeps_the_base_recipe_and_finishes_its_longer_volley {
        attack_mut(&mut battle, BASE).events.clear();
        let mut shot = tests::contact_projectile(false, false);
        shot.motion.origin = crate::ProjectileOrigin::TargetFloor;
        shot.volume().hit.kind = crate::DamageKind::Magic;
        let mut spell = tests::cast(1, 9);
        Arc::make_mut(&mut tests::cast_mut(&mut spell).release).projectiles =
            vec![crate::SpellProjectile::new(0, Arc::new(shot))];
        set_spell(&mut battle, 1, spell, 60);
        battle.actors[1].equipment.stats.intelligence = 20;
        let caster = PARTNER;
        let base = battle.prepared.actor_setup[1].techniques[0];
        let mut spell = battle.prepared.actions[base.action].clone();
        let release = Arc::make_mut(&mut tests::cast_mut(&mut spell).release);
        release.duration = 70;
        release.projectiles[0].at = 60;
        // The enemy aim leaves no ally selection. A previous order healed the leader.
        battle.runtime[caster].support_target = LEADER;
        release.recovery.push(tests::recovery(
            60,
            RecoveryTargets::Target,
            RecoveryBenefit::Hp {
                percent: 10,
                lucky: false,
            },
        ));
        let variant = crate::PreparedTechnique {
            action: battle.rules_mut().actions.insert(spell),
            catalogue: ICE,
            element: Some(crate::Element::Ice),
            ..base
        };
        battle.rules_mut().actor_setup[1].techniques.push(variant);
        battle
            .rules_mut()
            .elemental_variants
            .insert(variant.catalogue, (base.catalogue, crate::Element::Ice, 1));
        battle.actors[1].equipment.base_element = variant.element;
        definition_mut(&mut battle)
            .variant_durations
            .insert(variant.action, 100);
        // Both spells are learned on the doll, but only the base is assignable.
        let mut doll = battle.clone();
        doll.rules_mut().actor_setup[1].battle_form = true;
        doll.runtime[caster].repertoire = crate::learning::Repertoire::new(counted_techniques(&[1, 2], &[(2, 49)]));
        assert!(doll.can_assign_unison_arte(caster, base.catalogue));
        assert!(!doll.can_assign_unison_arte(caster, variant.catalogue));

        battle.runtime[caster].repertoire = crate::learning::Repertoire::new(counted_techniques(&[1], &[(2, 49)]));
        let artes = &mut definition_mut(&mut battle).members[1].artes;
        artes.push(UnisonArte {
            action: variant.action,
            ingredient: variant.catalogue,
            duration: 100,
            ..artes[0]
        });

        for mut battle in [battle, doll] {
            reach_selection(&mut battle);
            let hp = battle.actors[2].hp;
            battle.step(select(1))?;
            battle.step(select(2))?;
            let run = battle.unison.current();
            assert_eq!(run.deadline, 100);
            assert_eq!(battle.technique_uses(caster, base.catalogue), Some(1));
            assert_eq!(battle.technique_uses(caster, variant.catalogue), Some(49));
            advance_to_phase(&mut battle, CombinationPose, 110);
            assert!(battle.actors[2].hp < hp, "late projectile did not hit");
            assert_eq!([battle.actors[0].hp, battle.actors[1].hp], [50, 60]);
        }
    }
}

fn executed(recipe: u8, actors: [u8; 2]) -> UnisonCompletion {
    UnisonCompletion::CombinationExecuted {
        id: UnisonRecipeId(recipe),
        actors: actors.map(ActorId),
    }
}

#[test]
fn shared_ingredient_skips_unbound_actors_and_respects_role_order() {
    // All three selected the same arte, but only 0 and 1 have combination tracks.
    for slots in [[2, 0, 1], [1, 2, 0]] {
        observe!(complete_unison(party_fixture(true, [0, 1, 2]), &slots) => executed(1, [0, 1]));
    }
}

#[test]
fn combination_skips_a_caster_defeated_by_their_own_spell() {
    let mut battle = party_fixture(true, [0, 1, 2]);
    let mut spell = tests::cast(1, 9);
    let release = Arc::make_mut(&mut tests::cast_mut(&mut spell).release);
    release.defeat_caster_at = Some(1);
    release.recovery = vec![tests::recovery(
        1,
        RecoveryTargets::OtherAllies,
        RecoveryBenefit::Tp { amount: 1 },
    )];
    set_spell(&mut battle, 0, spell, 48);
    let first = &mut combination_mut(&mut battle).roles[0];
    first.push(UnisonRole {
        actor: ActorId(2),
        ..first[0].clone()
    });

    assert_eq!(complete_unison(battle.clone(), &[0, 1]), NoCombination);
    assert_eq!(complete_unison(battle, &[0, 1, 2]), executed(1, [2, 1]));
}

#[test]
fn pending_combination_requires_two_ingredients_and_keeps_the_first_match() {
    let mut battle = party_fixture(true, [0, 1, 2]);
    let pending = UnisonCompletion::CombinationPending {
        id: UnisonRecipeId(1),
        actors: [ActorId(2), PARTNER],
    };
    assert_eq!(complete_unison(battle.clone(), &[2, 1]), pending);
    definition_mut(&mut battle).recipes[0].execution = None;
    assert_eq!(complete_unison(battle, &[2, 1, 0]), pending);
    assert_eq!(complete_unison(fixture(true), &[1]), NoCombination);
}

scenarios! {
    unison_uses_party_slots_across_a_nonparticipant(battle = party_fixture(false, [0, 2])) {
        {
            reach_selection(battle);
            let skipped = battle.step(select(0b010))?.unison.unwrap();
        } => [skipped.blocked_slots => !0b101, skipped.selected_actions.is_empty()];
        { let staged = battle.step(select(0b100))?.unison.unwrap(); } =>
            [staged.participants() => [ActorId(2)], staged.blocked_slots => !0b001];
        { battle.idle()?; } => [battle.actors[2].position[2] < 0.];
    }

    sleeping_teammate_cannot_join_another_actors_unison(battle = party_fixture(false, [0, 1, 2])) {
        {
            battle.actors[1].apply_rolled_ailment(crate::conditions::Condition::Sleep, 0, false);
            reach_selection(battle);
            let frame = battle.step(select(0b110))?.unison.unwrap();
        } => [frame.participants() => [ActorId(2)], frame.blocked_slots => !0b001];
    }
}

#[test]
fn partial_unison_support_keeps_normal_artes_and_allows_clearing() -> Result<()> {
    let mut battle = party_fixture(false, [0, 2]);
    definition_mut(&mut battle).members[1].artes.clear();
    for actor in [PARTNER, ActorId(2)] {
        assert!(!battle.can_assign_unison_arte(actor, PRIMARY));
        battle.prepare_unison_arte(actor, None)?.commit();
        assert_eq!(battle.unison_arte(actor), None);
        battle.actors[actor].tp = 9;
        let technique = battle.prepared_technique(actor, PRIMARY).unwrap();
        let request = action_request(actor.0, technique.action, 3);
        assert_eq!(battle.admit_command(request, None, false).err(), None);
    }
    Ok(())
}

#[test]
fn opener_avoids_spell_damage_but_can_be_interrupted_by_a_forced_reaction() -> Result<()> {
    let ally = LEADER;
    let initiator = PARTNER;
    for force in [false, true] {
        let mut battle = fixture(false);
        battle.actors[initiator].control = Control::Manual;
        let mut spell = tests::contact_projectile(false, true);
        spell.lifetime = None;
        // Give the lingering spell one contact point at each party member.
        spell.motion.contact_path = vec![vec![
            battle.actor(initiator)?.position,
            battle.actor(ally)?.position,
        ]];
        let contact = spell.volume();
        contact.hit.cooldown = 1;
        contact.hit.kind = crate::DamageKind::Magic;
        contact.hit.force_reaction = force;
        battle.emit_at(spell.into(), ActionId(99), ENEMY, initiator, [0.; 3], 0.)?;

        // Age the projectile past its birth frame so it hits as soon as windup ends.
        battle.idle()?;
        let hp = battle.actor(initiator)?.hp;
        let ally_hp = battle.actor(ally)?.hp;
        battle.step(activate(initiator))?;
        advance_to_phase(&mut battle, Opening, 70);
        observe!(battle.actor(initiator)?.hp => hp, battle.actor(ally)?.hp < ally_hp);
        if force {
            assert_eq!(battle.activity(initiator), Activity::Hurt);
            continue;
        }
        assert_eq!(battle.activity(initiator), Activity::Action);

        // After a miss, the sixtieth ordinary actor update ends protection.
        battle.play(Wait(58))?;
        assert_eq!(battle.last_unison_completion(), Some(&Cancelled));
        assert_eq!(battle.actor(initiator)?.hp, hp);
        battle.idle()?;
        observe!(battle.actor(initiator)?.hp < hp, battle.activity(initiator) => Activity::Hurt);
    }
    Ok(())
}

#[test]
fn companion_kill_during_unison_leaves_the_hud_with_the_opener_until_it_returns() -> Result<()> {
    let mut encounter = fixture(false);
    let target = ENEMY;
    encounter.enemy_presentation = crate::enemy_presentation::State::new(
        &mut encounter.actors,
        vec![crate::EnemyPresentation {
            actor: target,
            definition: resonance_content::battle_enemy::Presentation {
                opening: None,
                conversation: None,
                defeat: resonance_content::battle_voice::TimedVoice {
                    sound: None,
                    ticks: 3,
                },
            },
        }],
        false,
    );
    for (opener_ticks, expected_hold_ticks) in [(3, 4), (30, 0)] {
        let mut battle = encounter.clone();
        definition_mut(&mut battle).members[0].opener_contact_ticks = opener_ticks;
        battle.actors[1].tp = 9;
        battle.actors[target].hp = 1;
        assert!(battle.start_actor_command(arte_request(PARTNER),)?);
        opening(&mut battle);
        let mut frame = battle.snapshot();
        assert!(!frame.actors[target].available());
        assert_eq!(frame.unison.as_ref().unwrap().phase, Opening);
        for _ in 0..opener_ticks {
            frame = battle.idle()?;
            observe!(frame.clock => BattleClock::Running, !frame.enemy_defeat_started);
            if frame.unison.is_none() {
                break;
            }
            assert!(frame.recognized_result.is_none());
        }
        assert!(frame.unison.is_none());
        // A full gauge cannot start a new opener once the boss defeat takes over.
        battle.add_unison_gauge(crate::MAX_UNISON_GAUGE);
        frame = battle.step(activate(LEADER))?;
        assert!(frame.unison.is_none());
        let mut hold_ticks = 0;
        for _ in 0..20 {
            assert_eq!(frame.recognized_result, Some(Victory));
            hold_ticks += usize::from(frame.clock == BattleClock::DefeatHold);
            frame = battle.idle()?;
        }
        observe!(hold_ticks => expected_hold_ticks, !frame.enemy_defeat_started);
    }
    Ok(())
}

fn elemental_unison(entry: ActionDefinition, prior: u16, learned: bool) -> (Battle, ActionKey) {
    let mut prepared = party(2);
    let ice = prepared.resources.actions.insert(entry);
    let mut variant = offensive(ice, 2);
    variant.element = Some(crate::Element::Ice);
    prepared.resources.actor_setup[0].techniques.push(variant);
    prepared.actors[0].equipment.base_element = variant.element;
    prepared = prepared
        .trained(
            LEADER,
            if learned { &[1, 2] } else { &[1] },
            &[(1, prior), (2, 49)],
        )
        .unwrap();
    let prepared = prepared
        .with_elemental_variants([(PRIMARY, crate::Element::Ice, ICE, 200)])
        .unwrap();
    let mut battle = configure(prepared, true, [0, 1]);
    definition_mut(&mut battle).host.entry_recovery = 12;
    (battle, ice)
}

fn lucky(minimum_uses: u16) -> EntryCondition {
    EntryCondition::Lucky {
        minimum_uses,
        luck_divisor: 8u16.try_into().unwrap(),
    }
}

// A roll that can replace an elemental substitution happens at launch.
// A roll on the chosen track happens during playback, after the camera starts.
enum EntryRoll {
    None,
    Launch,
    Playback,
}

#[track_caller]
fn select_track(battle: &mut Battle, roll: EntryRoll, duration: u16) -> Result<()> {
    select_members(battle, &[0]);
    let mut expected = battle.random;
    if matches!(roll, EntryRoll::Launch) {
        expected.next_u16();
    }
    let orbit = Orbit::new(&mut expected, CAMERA_PITCH);
    if matches!(roll, EntryRoll::Playback) {
        expected.next_u16();
    }
    battle.idle()?;
    observe!(battle.unison.current().camera.unwrap().yaw => orbit.yaw, battle.random => expected);
    battle.idle()?;
    let run = battle.unison.current();
    assert_eq!(run.deadline, u32::from(duration) + 12);
    Ok(())
}

#[track_caller]
fn assert_uses(battle: &Battle, primary: u16) {
    assert_eq!(battle.technique_uses(LEADER, PRIMARY), Some(primary));
    assert_eq!(battle.technique_uses(LEADER, ICE), Some(49));
}

#[test]
fn elemental_unison_uses_the_chosen_track_before_adding_recovery() -> Result<()> {
    for (manual, airborne, luck, duration) in [
        (false, false, 800, 80),
        (true, false, 800, 80),
        (true, false, 0, 30),
        (false, true, 0, 80),
    ] {
        let condition = if airborne {
            EntryCondition::Airborne
        } else {
            lucky(0)
        };
        let mut entry = tests::action(30);
        tests::attack_mut(&mut entry).entry = Some(AttackEntry {
            condition,
            alternate: PreparedAttack::new(80).into(),
        });
        let (mut battle, ice) = elemental_unison(entry, 199, manual);
        battle.actors[0].equipment.luck = luck;
        let member = &mut definition_mut(&mut battle).members[0];
        if airborne {
            member.artes[0].altitude = 50.;
        }
        if manual {
            member.selected = Some(ICE);
            member.artes[0].action = ice;
        }
        let roll = if airborne {
            EntryRoll::None
        } else {
            EntryRoll::Playback
        };
        select_track(&mut battle, roll, duration)?;
        let selection = &battle.unison.current().selections[0];
        let sequence = selection.track(&battle).unwrap();
        assert_eq!((sequence.actor, sequence.action), (LEADER, ice));
        assert_eq!(selection.arte.ingredient, PRIMARY);
        assert_eq!(battle.actors[0].tp, 0);
        if !manual {
            assert_uses(&battle, 200);
            assert!(battle.technique_acquisitions().is_empty());
        }
    }
    Ok(())
}

#[test]
fn elemental_unison_waits_for_the_landing_projectile() -> Result<()> {
    let land = AttackEvent::land(None, None, None);
    let launch = AttackEvent::projectile(tests::contact_projectile(false, false).into());
    let entry = ActionDefinition::timeline(30, 0, [(1, land), (1, launch)]);
    let (mut battle, _) = elemental_unison(entry, 199, false);
    definition_mut(&mut battle).members[0].artes[0].altitude = 10000.;
    select_members(&mut battle, &[0]);
    // The usual deadline is 30 ticks plus 12 for recovery.
    battle.play(Wait(45))?;
    assert!(battle.actors[0].airborne());
    battle.actors[0].position[1] = 0.;
    let frame = battle.idle()?;
    assert_cue!(frame.cues, Cue::ProjectileStarted { .. });
    advance_to_phase(&mut battle, Restoring, 20);
    Ok(())
}

#[test]
fn elemental_unison_keeps_the_successful_steal_timeline() -> Result<()> {
    use crate::item::{Provider, StealRequest, Stolen};
    struct Loot;
    impl Provider for Loot {
        fn steal(&mut self, _: StealRequest) -> Result<Option<Stolen>> {
            Ok(Some(Stolen::Gald(1)))
        }
    }

    let mut entry = tests::action(30);
    tests::attack_mut(&mut entry).events.push((
        1,
        AttackEvent::Steal(Arc::new(crate::StealDefinition {
            gald: true,
            luck_divisor: 8u16.try_into()?,
            success: PreparedAttack::new(80).into(),
            success_voice: None,
            failure_voice: None,
        })),
    ));
    let (mut battle, _) = elemental_unison(entry, 199, false);
    select_members(&mut battle, &[0]);
    battle.idle()?;
    let run = battle.unison.current();
    let id = run.selections[0].tracked_action.unwrap();
    battle.sequence_mut(&id).unwrap().struck = Some((ActorId(2), 0));
    let cues = battle.update(Default::default(), &mut Loot)?;
    assert_cue!(cues, Cue::Stole { .. });
    assert_eq!(battle.unison.current().deadline, 42);
    battle.idle()?;
    assert_eq!(battle.unison.current().deadline, 92);
    Ok(())
}

#[test]
fn unison_hammer_rolls_once_and_keeps_the_lucky_toss_until_its_last_hit() -> Result<()> {
    use EntryRoll::{Launch, Playback};
    for (prior, minimum_uses, luck, ice_weapon, roll, toss, duration) in [
        (199, 200, 0, true, Launch, false, 30),
        (199, 200, 800, true, Launch, true, 40),
        (199, 201, 800, true, EntryRoll::None, false, 30),
        (999, 1000, 800, true, EntryRoll::None, false, 30),
        (199, 200, 800, false, Playback, true, 40),
        (199, 200, 0, false, Playback, false, 24),
        // The hammer is eligible one use before elemental substitution.
        (198, 199, 800, true, Playback, true, 40),
    ] {
        let (mut battle, ice) = elemental_unison(tests::action(30), prior, false);
        if !ice_weapon {
            battle.actors[0].equipment.base_element = None;
        }
        battle.actors[0].equipment.luck = luck;
        let contact = AttackEvent::strike(hit(50, false), 1);
        let alternate = ActionDefinition::timeline(40, 7, [(38, contact)]);
        let base = &mut battle.rules_mut().actions.entries[0];
        base.set_cost(7);
        tests::attack_mut(base).replace_track(PreparedAttack {
            entry: Some(AttackEntry {
                alternate: alternate.track(),
                condition: lucky(minimum_uses),
            }),
            // A failed roll must keep the authored 24-tick placement.
            ..PreparedAttack::new(60)
        });
        let uses = (prior + 1).min(999);
        select_track(&mut battle, roll, duration)?;
        if toss || ice_weapon {
            let sequence = battle.unison.current().selections[0]
                .track(&battle)
                .unwrap();
            assert_eq!(sequence.action, if toss { BASE } else { ice });
            let ActionDefinition::Attack(attack) = &sequence.definition else {
                unreachable!()
            };
            observe!(attack.end_at => duration, attack.entry.is_none());
        }
        assert_uses(&battle, uses);
        if toss {
            let hp = battle.actors[2].hp;
            battle.play(Wait(42))?;
            assert!(battle.actors[2].hp < hp, "late contact lost");
        }
    }
    Ok(())
}

scenarios! {
    setup { let mut battle = fixture(false); }

    // Include the last hurt and recovery visits: acceptance owns the still-live
        // combo even when less recovery remains than the opener's contact startup.
    normal_finisher_keeps_the_combo_through_unison_opening_and_selection(
        delay in [0, 4, 8, 24, 30, 31]
    ) {
        let mut contact = hit(1, false);
        let rule = &mut Arc::make_mut(&mut contact).hit;
        rule.arte = false;
        rule.hitstun = 30;
        let controls = battle.prepared.actor_setup[0].control.as_ref().unwrap();
        let normals = controls.normals;
        for normal in [Neutral, Finisher] {
            let attack = attack_mut(&mut battle, normals[normal as usize].action);
            attack.end_at = 30;
            attack.chain_at = Some(2);
            attack.events = vec![(0, AttackEvent::strike(Arc::clone(&contact), 1))];
        }
        let opener = battle.unison.configured().members[0].opener;
        let attack = attack_mut(&mut battle, opener);
        attack.end_at = 30;
        attack.events = vec![(13, AttackEvent::strike(contact, 9))];
        definition_mut(&mut battle).members[0].opener_contact_ticks = 30;
        let neutral = normals[Neutral as usize].action;
        let start = LEADER.request(neutral, ENEMY);
        assert!(battle.start_actor_command(start)?);
        battle.idle()?;
        assert_eq!(battle.actors[2].reaction.combo_hits, 1);
        let mut input = crate::ControlInput::neutral(LEADER);
        input.attack.pressed = true;
        battle.step(input.into())?;
        if battle.actors[2].reaction.combo_hits != 2 {
            battle.idle_until(8, |b, _| b.actors[2].reaction.combo_hits == 2)?;
        }
        assert_eq!(battle.actors[2].reaction.combo_hits, 2);
        let action = battle.runtime[0].task().action().unwrap();
        assert_eq!(action.definition.normal_attack(), Some(Finisher));
        for _ in 0..delay { battle.idle()?; }
        let remaining = |battle: &Battle| match battle.runtime[2].task() {
            ActorTask::Hurt { remaining } => Some(*remaining),
            ActorTask::AfterHit => None,
            _ => panic!("ordinary combo recovered before activation"),
        };
        let before = remaining(&battle);
        let opener = opening(&mut battle);
        observe!(battle.actors[2].reaction.combo_hits => 2, remaining(&battle) => before);
        let mut saw_opener = false;
        battle.idle_until(35, |battle, frame| {
            let (hits, damage) = combo(battle);
            assert!(hits >= 2 && damage >= 2);
            saw_opener |= frame.has_cue(|cue| {
                matches!(cue,
                    Cue::Hit {actor, source: crate::ContactSource::Melee {action,..}, ..}
                    if *actor == ENEMY && *action == opener
                )
            });
            frame.unison.as_ref().unwrap().phase == Selecting
        })?;
        observe!(saw_opener, combo(&battle).0 => 3);
        battle.trace(std::iter::repeat_n((Tick, (Selecting, 3)), 20), |b, f| {
            (f.unison.as_ref().unwrap().phase, combo(b).0)
        })?;
        battle.step(select(1))?;
        battle.idle()?;
    } => [battle.actors[2].reaction.combo_hits => 4];

    conversation_immunity_preserves_authored_immunity_and_excludes_opening_contacts(
        immune in [false, true]
    ) {
        let target = ENEMY;
        if immune {
            definition_mut(&mut battle).immune_targets.insert(target);
        }
        battle.enemy_conversations =
            crate::enemy_conversation::State::new(vec![crate::EnemyConversation {
                actor: target,
                hp_percent: 100,
                timing: resonance_content::battle_enemy::ConversationTiming::Continuous,
                lines: vec![crate::EnemyConversationLine {
                    speaker: target,
                    sound: None,
                    ticks: 1,
                }],
            }]);
        battle.advance_enemy_conversations(None);
        let opener = opening(&mut battle);
        contact(&mut battle, opener);
        battle
            .idle_until(10, |_, frame| frame.unison.is_none())
            .unwrap();
        assert!(!battle.unison.active());
        battle.play(Wait(4)).unwrap();
        observe!(
            !battle.enemy_conversations.active(target),
            battle.unison.configured().immune_targets.contains(&target) => immune,
        );
    }

    opening_combo_handoff_releases_on_miss_and_excludes_finished_or_immune_targets(
        (expired, immune) in [(false, false), (true, false), (false, true)]
    ) {
        let target = ENEMY;
        contact(&mut battle, ActionId(100));
        contact(&mut battle, ActionId(101));
        battle.idle()?;
        assert!(matches!(
            battle.runtime[2].task(),
            ActorTask::Hurt { remaining: 1 }
        ));
        if expired {
            battle.play(Wait(3)).unwrap();
            assert_eq!(battle.actors[2].reaction.combo_hits, 0);
        }
        if immune {
            definition_mut(&mut battle).immune_targets.insert(target);
        }
        // Another victim's recovery must keep running during this opener.
        battle.begin_hurt(PARTNER, 1);
        battle.actors[1].reaction.combo_hits = 2;
        battle.actors[1].reaction.combo_damage = 10;
        definition_mut(&mut battle).members[0].opener_contact_ticks = 30;
        let opener = opening(&mut battle);
        let held = !expired && !immune;
        assert_eq!(battle.unison.holds_opening_combo(target), held);
        assert!(!battle.unison.holds_opening_combo(PARTNER));
        // An ineffective geometric contact cannot claim a different victim.
        battle.unison_opener_contact(LEADER, opener, PARTNER, false);
        assert!(!battle.unison.holds_opening_combo(PARTNER));
        battle
            .idle_until(30, |battle, frame| {
                if frame.unison.is_none() {
                    return true;
                }
                if held {
                    assert_eq!(combo(battle), (2, 2));
                    assert!(matches!(
                        battle.runtime[2].task(),
                        ActorTask::Hurt { remaining: 1 }
                    ));
                }
                false
            })
            .unwrap();
        assert!(!battle.unison.holds_opening_combo(target));
        assert_eq!(battle.actors[1].reaction.combo_hits, 0);
        if held {
            assert_eq!(battle.actors[2].reaction.combo_hits, 2);
            assert!(matches!(
                battle.runtime[2].task(),
                ActorTask::Hurt { remaining: 0 }
            ));
            battle.play(Wait(2)).unwrap();
        }
        observe!(combo(&battle) => (0, 0), battle.activity(target) => Activity::Idle);
    }
}

scenarios! {
    setup { let mut battle = fixture(false); }

    free_run_ends_before_the_unison_opener_aims {
        battle.rules_mut().control_mut(0).turn_ticks = 8;
        // A narrow strike in front of the fighter must land within the opener's deadline.
        let mut strike = tests::fixed_melee(tests::fixed_hit(1), 5., 5.);
        Arc::make_mut(&mut strike).attachments = crate::MeleeVolume::Fixed([0., 0., 60.]);
        let opener = battle.unison.configured().members[0].opener;
        attack_mut(&mut battle, opener).events = vec![(0, AttackEvent::strike(strike, 1))];
        battle.play(Hold(tests::free_run(LEADER, [0, 70]), 8))?;
        let position = battle.actors[LEADER].position;
        opening(&mut battle);
        let phase = battle.play(Wait(3))?.unison.map(|run| run.phase);
    } => [
        position[2] < 0., battle.actors[LEADER].position => position,
        phase => Some(Selecting),
    ];

    unison_returns_a_free_running_partner_to_the_target_line {
        battle.actors[PARTNER].control = Control::Manual;
        battle.actors[ENEMY].set_test_hp(1000, 1000);
        let opener = opening(&mut battle);
        contact(&mut battle, opener);
        battle.play(Hold(tests::free_run(PARTNER, [0, 70]), 3))?;
        assert!(battle.actors[PARTNER].position[2] < 0.);
        battle.step(select(1))?;
        advance_to_phase(&mut battle, Restoring, 140);
        battle.idle()?;
        let toward = battle.direction_to(PARTNER, ENEMY);
        assert_vector_close(battle.actors[PARTNER].movement.direction, toward, 0.001);
    }

    a_stopped_initiator_keeps_the_gauge_until_thaw {
        battle.actors[0].time_stop = 2;
        assert!(battle.step(activate(LEADER))?.unison.is_none());
        assert_eq!(battle.unison_gauge(), crate::MAX_UNISON_GAUGE);
        battle.idle()?;
        opening(&mut battle);
    }

    a_party_scene_blocks_a_teammates_unison_opener {
        let scene = battle.allocate_action_id().unwrap();
        battle.begin_action_scene(scene, PARTNER, 30);
        observe!(!try_activation(&mut battle), battle.unison_gauge() => crate::MAX_UNISON_GAUGE);
        battle.end_action_scene(PARTNER, scene);
        opening(&mut battle);
    }

    opener_requires_its_own_action_and_effective_contact {
        let action = opening(&mut battle);
        contact(&mut battle, ActionId(action.0 + 1));
        assert!(battle.unison.current().geometric_contact.is_none());
        battle.actors[2].equipment.affinities[0] = crate::Affinity::Immune;
        contact(&mut battle, action);
        let run = battle.unison.current();
        observe!(run.geometric_contact => Some(ActorId(2)), run.effective_contact.is_none());
        let hp = battle.actors[2].hp;
        battle.actors[2].equipment.affinities[0] = crate::Affinity::Absorb;
        battle.actors[2].reaction.armor.threshold = 10;
        contact(&mut battle, action);
    } => [
        battle.actors[2].hp < hp,
        battle.unison.current().effective_contact => Some(ActorId(2)),
    ];

    selected_unison_movers_separate_unless_the_move_passes_through(
        pass_through in [false, true]
    ) {
        let attack = attack_mut(&mut battle, BASE);
        attack.events = vec![
            (4, STEP_FORWARD),
            (4, AttackEvent::pass_through(pass_through)),
        ];
        select_members(&mut battle, &[0]);
        advance_to_phase(&mut battle, Executing, 4);

        // Only the chosen fighter and target occupy the scene. The hidden ally's
        // ordinary battle position can coincide with either staged position.
        battle.actors[1].position = battle.actors[0].position;
        for actor in &mut battle.actors {
            actor.body.collider = Some(crate::Collider::sphere(100.));
        }
        let hidden = battle.actors[1].position;
        let gap = |battle: &Battle| {
            let from = battle.actors[0].position;
            let to = battle.actors[2].position;
            (to[0] - from[0]).hypot(to[2] - from[2])
        };
        let initial_gap = gap(&battle);
        let target = ENEMY;
        assert_eq!(battle.target(LEADER), Some(target));
        assert!(!battle.suppress_recoil(PARTNER, target, 400.));
        battle.actors[2]
            .reaction
            .contact_feedback(crate::GuardResult::None);
        battle.idle()?;
        assert_eq!(battle.actors[2].reaction.hit_shake_remaining(), 9);
        assert_eq!(battle.actors[2].reaction.impact_ticks, 3);
        battle
            .idle_until(8, |b, _| b.actors[0].movement.forward_step > 0.)
            .unwrap();
        assert_close(battle.actors[0].movement.forward_step, 3., 0.001);
        assert_close(
            gap(&battle) - initial_gap,
            if pass_through { -3. } else { 6. },
            0.001,
        );
    } => [battle.actors[1].position => hidden];
}

fn try_activation(battle: &mut Battle) -> bool {
    battle
        .step_unison(Some(UnisonInput::Activate(LEADER)))
        .unwrap();
    battle.unison.active()
}

#[test]
fn finisher_arte_blocks_unison_until_its_chain_ends() {
    use crate::ArteFamily::*;
    for family in [
        None,
        Some(Basic),
        Some(Advanced),
        Some(Arcane),
        Some(Finisher),
    ] {
        let mut battle = fixture(false);
        battle.actors[0].tp = 10;
        battle
            .rules_mut()
            .technique_mut(0, BASE)
            .capabilities
            .family = family;
        let request = arte_request(LEADER);
        assert!(battle.start_actor_command(request).unwrap());
        let input = activate(LEADER);
        let blocked = family == Some(crate::ArteFamily::Finisher);
        assert_eq!(battle.step(input).unwrap().unison.is_none(), blocked);
        if blocked {
            assert_eq!(battle.unison_gauge(), crate::MAX_UNISON_GAUGE);
            // A subsequent familyless arte does not release the finisher lock.
            let mut capabilities = battle.prepared.actor_setup[0].techniques[0].capabilities;
            capabilities.family = None;
            battle.runtime[0].combo.record(BASE, Some(capabilities));
            assert!(!try_activation(&mut battle));
            battle.interrupt_actor(LEADER);
            battle.enter_idle(LEADER);
            assert!(try_activation(&mut battle));
        }
    }
}

// The last actor is the victim in the two-member party scenarios.
fn combo(battle: &Battle) -> (i32, i32) {
    let reaction = &battle.actors[2].reaction;
    (reaction.combo_hits, reaction.combo_damage)
}

fn check_scene_cleanup(frame: &BattleFrame, previous: UnisonPhase, phase: Option<UnisonPhase>) {
    let reset = matches!(
        (previous, phase),
        (Staging, Some(Executing)) | (Executing, Some(CombinationPose)) | (Restoring, None)
    );
    let starts = frame
        .cues
        .iter()
        .position(|cue| matches!(cue, Cue::Started { .. } | Cue::EffectDuringPause(_)));
    let (before, after) = frame.cues.split_at(starts.unwrap_or(frame.cues.len()));
    for cue in [Cue::ClearEffects, Cue::ClearStageTint] {
        assert_eq!(
            before.contains(&cue),
            reset,
            "{cue:?} at {previous:?} -> {phase:?}"
        );
        assert!(!after.contains(&cue), "{cue:?} after the move started");
    }
}

scenarios! {
    setup { let mut battle = fixture(true); }

    magic_in_a_combined_attack_does_not_inherit_the_last_spells_charge {
        attack_mut(&mut battle, BASE).events.clear();
        battle.actors[0].equipment.stats.intelligence = 100;
        battle.actors[2].hp = 2000;
        let mut contact = hit(1, false);
        let rule = &mut Arc::make_mut(&mut contact).hit;
        rule.kind = crate::DamageKind::Magic;
        rule.power = crate::Power::Normal;
        let combined = ActionDefinition::timeline(12, 0, [(4, AttackEvent::strike(contact, 1))]);
        let action = battle.rules_mut().actions.insert(combined);
        combination_mut(&mut battle).roles[0][0].action = action;
        select_members(&mut battle, &[0, 1]);
        advance_to_phase(&mut battle, Combined, 110);
        for previous_charge in [0, 100, 150] {
            let mut attempt = battle.clone();
            attempt.actors[0].casting_state.power_percent = previous_charge;
            let before = attempt.actors[2].hp;
            attempt.play(Wait(6))?;
            let damage = before - attempt.actors[2].hp;
            assert!(
                (96..=104).contains(&damage),
                "previous charge {previous_charge}, damage {damage}"
            );
        }
    }

    either_ingredient_can_adjust_both_opening_draws_without_moving_contact(
        opt_in in [None, Some(0_usize), Some(1)]
    ) {
        let definition = definition_mut(&mut battle);
        if let Some(index) = opt_in {
            definition.members[index].artes[0].draw_resolved_start = true;
        }
        let execution = definition.recipes[0].execution.as_mut().unwrap();
        for (roles, side) in execution.roles.iter_mut().zip([-1., 1.]) {
            roles[0].visible = true;
            roles[0].placement = Some(UnisonPlacement {
                direction: [side, 0., 0.],
                distance: 10.,
            });
        }
        attack_mut(&mut battle, BASE).events.clear();
        reach_selection(&mut battle);
        show_unison_models(&mut battle)?;
        battle.step(select(1))?;
        battle.step(select(2))?;
        advance_to_phase(&mut battle, Combined, 100);
        let frame = draw_snapshot(&mut battle)?;
        for (model, side) in frame.models[..2].iter().zip([-1., 1.]) {
            let mark = [side * 10., 0., 0.];
            let resolved = [side * 14., 0., 0.];
            let body = battle.unison.entry_body(model.actor).unwrap();
            observe!(body.position => mark, frame.actors[model.actor].position => resolved);
            let shown = if opt_in.is_some() { resolved } else { mark };
            assert_eq!(model.world[3][..3], shown);
        }
    }
}

scenarios! {
    combined_attack_stops_ingredient_recoil_and_keeps_its_last_stride(battle = fixture(true)) {
        {
            // The performer moves from the left to the far side of the target at entry.
            // Its new body overlaps by two units, and its previous center directs the push along X.
            let execution = combination_mut(battle);
            execution.roles[0][0].placement = Some(UnisonPlacement {
                direction: [0., 0., 1.],
                distance: 10.,
            });
            battle.actors[2].body.collider = Some(crate::Collider::sphere(10.));
            let mut contact = hit(1, false);
            Arc::make_mut(&mut contact).hit.recoil.impulse = [10., 24.];
            attack_mut(battle, BASE).events = vec![(10, AttackEvent::strike(contact, 1))];
            select_members(battle, &[0, 1]);
            advance_to_phase(battle, CombinationPose, 40);
            let target = &battle.actors[2];
        } => [
            target.movement.forward_step > 2.,
            [target.movement.forward, target.movement.vertical] => [0.; 2],
        ];
        { advance_to_phase(battle, Combined, 70); } => [battle.actors[2].position => [2., 0., 0.]];
        { battle.idle()?; } => [battle.actors[2].position => [2., 0., 0.]];
        {
            // The combined strike still launches a target whose defeat is deferred.
            battle.actors[2].hp = 1;
            battle.play(Wait(12))?;
            let target = &battle.actors[2];
        } => [target.hp => 0, target.available() && target.position[1] > 0.];
    }
}

fn show_unison_models(battle: &mut Battle) -> Result<()> {
    let mut model = tests::model_definition(1, [(0, 100.), (1, 3.)]);
    model.idle_motions = [Some(0); 2];
    model.body_spheres.push(crate::BodySphere {
        bone: 0,
        radius: 2.,
    });
    let body = Arc::new(model);
    battle.show_models(battle.actor_ids().map(|id| (id, Arc::clone(&body))))
}

// Restoration depends on the state of the recipient on the final tick.
// Use the same two performers and the same damage track for every outcome.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ending {
    Defeat,
    Stand,
    GetUp,
    FollowUp,
}
use Ending::*;

fn check_recovery(battle: &mut Battle, ending: Ending, peak: (i32, i32)) -> Result<u32> {
    let ticks = if ending == GetUp { 30 } else { 60 };
    let reaction = &battle.actors[ENEMY].reaction;
    let contributors = battle.contributor_hits(ENEMY).to_vec();
    assert_eq!(battle.activity(ENEMY), Activity::KnockedDown);
    assert!(reaction.stagger.initialized && reaction.stagger.window > 0);
    let ActorTask::Knockdown(Recovery::Down { remaining }) = battle.runtime[ENEMY].task() else {
        panic!("expected a fresh down window");
    };
    assert_eq!(*remaining, ticks - 1);
    if ending == FollowUp {
        let mut rule = hit(7, false).hit;
        rule.hits_down = true;
        rule.hitstun = 5;
        let cues = battle.resolve_test_melee(LEADER, ActionId(999), rule, 200.)?;
        let (hits, damage) = (peak.0 + 1, peak.1 + 7);
        observe!(
            combo(battle) => (hits, damage),
            battle.contributor_hits(ENEMY)[0] => contributors[0] + 1,
            cues.contains(&Cue::Combo { actor: ENEMY, hits, damage }),
        );
        battle.until_activity(ENEMY, Activity::Idle, 30)?;
        assert_eq!(*battle.contributor_hits(ENEMY), [0; 3]);
        return Ok(damage as u32);
    }
    // Without a follow-up the get-up task owns the counter until idle.
    let timeout = ticks + crate::knockdown::GET_UP_DURATION + 2;
    battle.idle_until(timeout as usize, |b, _| {
        if b.activity(ENEMY) == Activity::Idle {
            return true;
        }
        assert_eq!(combo(b), peak);
        assert_eq!(b.contributor_hits(ENEMY), contributors);
        false
    })?;
    Ok(peak.1 as u32)
}

fn check_unison_draw(
    battle: &Battle,
    frame: &BattleFrame,
    previous: [f32; 3],
    moving: &mut [bool; 2],
    charge: &mut [f32; 2],
) {
    let current = frame.actors[LEADER].position;
    let shown = &frame.models[0].world[3][..3];
    let bodies = [LEADER, PARTNER, ENEMY].map(|id| battle.unison.includes_body(id));
    let Some(run) = &frame.unison else {
        assert_eq!(shown, current);
        return;
    };
    if matches!(run.phase, Executing | Combined) && current != previous {
        moving[usize::from(run.phase == Combined)] = true;
        for (coordinate, expected) in shown.iter().zip(previous) {
            assert_close(*coordinate, expected, 0.001);
        }
    }
    if run.phase == CombinationPose {
        assert_eq!(shown, current);
        assert_eq!(run.hidden, [ENEMY].into_iter().collect());
        assert_eq!(bodies, [false; 3]);
        for (model, last) in frame.models.iter().zip(charge) {
            assert_eq!(model.clip, 1, "charge pose reverted during the light scene");
            assert!(model.frame >= *last);
            *last = model.frame;
        }
    }
    if run.phase == Combined {
        assert!(run.hidden.contains(PARTNER) && !run.hidden.contains(ENEMY));
        assert_eq!(bodies, [true, false, true]);
    }
}

/// Both fighters use the same staged attack. A surviving enemy forces
/// two long gaps between hits, exercising the hold across both phases.
fn stage_pair(battle: &mut Battle, ending: Ending) -> Result<()> {
    let selected = |b: &Battle| b.unison.configured().members[1].selected_arte(b);
    assert!(selected(battle).is_some());
    battle.prepare_unison_arte(PARTNER, None)?.commit();
    assert!(selected(battle).is_none());
    battle.prepare_unison_arte(PARTNER, Some(PRIMARY))?.commit();
    attack_mut(battle, BASE).events.push((4, STEP_FORWARD));

    let target = &mut battle.actors[ENEMY];
    if ending != Defeat {
        target.set_test_hp(10_000, 10_000);
        target.reaction.stagger.duration = if ending == GetUp { 30 } else { 60 };
        target.reaction.profile.can_knock_down = ending != Stand;
    }
    let opener = opening(battle);
    let reaction = &mut battle.actors[ENEMY].reaction;
    reaction.combo_hits = 3;
    reaction.combo_damage = 30;
    battle.contributor_hits_mut(ENEMY)[0] = 3;
    contact(battle, opener);
    advance_to_phase(battle, Selecting, 4);
    if ending == Defeat {
        show_unison_models(battle)?;
    } else {
        // With no get-up animation the countdown includes the restoration tick.
        battle.trace(std::iter::repeat_n((Tick, (4, 31)), 60), |b, _| combo(b))?;
    }
    battle.actors[PARTNER].reaction.protection.item();
    battle.actors[ENEMY].reaction.protection.recover();
    crate::control::snap_heading(&mut battle.actors[ENEMY], [0., 0., 1.]);
    let staged = battle.step(select(0b11))?.unison.unwrap();
    let enemy = &battle.actors[ENEMY];
    observe!(
        staged.phase => Staging, staged.participants() => [LEADER],
        battle.actors.iter().all(|a| a.reaction.protection == crate::Protection::default()),
        enemy.heading => 0., combo(battle) => (4,31),
        battle.contributor_hits(ENEMY)[0] => 4,
    );
    Ok(())
}

#[test]
fn unison_preserves_the_combo_through_defeat_or_ordinary_recovery() -> Result<()> {
    for combination in [false, true] {
        for ending in [Defeat, Stand, GetUp, FollowUp] {
            let mut battle = fixture(combination);
            let lethal = ending == Defeat;
            let down = matches!(ending, GetUp | FollowUp);
            let positions = actor_positions(&battle);
            stage_pair(&mut battle, ending)?;
            let mut peak = (4, 31);
            let mut charge = [0.; 2];
            let mut moving = [false; 2];
            let mut phases = Vec::new();
            let mut marked = false;
            let mut followup = false;
            let mut defeated = 0;
            for _ in 0..180 {
                let run = battle.unison.current();
                let previous = run.phase;
                let before = battle.actors[LEADER].position;
                let join = match previous {
                    Staging => lethal,
                    Executing => !lethal && run.elapsed == 20,
                    _ => false,
                };
                let input = if join {
                    select(2)
                } else {
                    BattleInput::default()
                };
                let mut frame = battle.step(input)?;
                let phase = frame.unison.as_ref().map(|scene| scene.phase);
                check_scene_cleanup(&frame, previous, phase);
                if phase != Some(previous)
                    && let Some(next) = phase
                {
                    phases.push(next);
                }
                if join {
                    assert_eq!(
                        frame.unison.as_ref().unwrap().participants(),
                        [LEADER, PARTNER]
                    );
                }
                if lethal && previous == Staging {
                    let enemy = &battle.actors[ENEMY];
                    observe!(enemy.heading => -90., enemy.facing_direction => [-1., 0., 0.]);
                    let placed = draw_snapshot(&mut battle)?;
                    for model in &placed.models[..2] {
                        let position = placed.actors[model.actor].position;
                        assert_ne!(position, positions[model.actor.index()]);
                        assert_eq!(model.world[3][..3], position);
                    }
                } else if lethal {
                    let clock = frame.clock;
                    battle.advance_models(&mut frame, clock, true)?;
                    check_unison_draw(&battle, &frame, before, &mut moving, &mut charge);
                }
                let enemy = &battle.actors[ENEMY];
                if phase == Some(Restoring) && !lethal {
                    let reaction = &enemy.reaction;
                    assert!(!reaction.stagger.initialized);
                    assert!(
                        !reaction.contact_recovery_command && !reaction.contact_recovery_sampled
                    );
                }
                if (phase.is_some() || down) && enemy.available() {
                    let next = combo(&battle);
                    assert!(
                        next.0 >= peak.0 && next.1 >= peak.1,
                        "combo lost at {phase:?}: {peak:?} -> {next:?}"
                    );
                    peak = next;
                }
                followup |= frame
                    .hits_on(ENEMY)
                    .any(|hit| hit.hp_change == 0 && hit.is_damage());
                defeated += tests::count_cues!(frame.cues, Cue::Defeated { actor: ENEMY });
                if enemy.hp == 0 && enemy.available() {
                    marked |= battle.unison.current().pending_defeat == Some(true);
                    observe!(battle.recognize_result().is_none(), battle.ledger.kills() => [0, 0, 0]);
                }
                if phase.is_none() {
                    break;
                }
            }
            let mut expected = vec![Executing];
            if combination {
                expected.extend([CombinationPose, Combined]);
            }
            expected.push(Restoring);
            let completion = if combination {
                executed(1, [0, 1])
            } else {
                NoCombination
            };
            let damage = if down {
                check_recovery(&mut battle, ending, peak)?
            } else {
                peak.1 as u32
            };
            observe!(format_args!("{ending:?}, combined={combination}");
                phases => expected;
                !battle.unison.active();
                marked => lethal;
                followup => lethal;
                defeated => usize::from(lethal);
                peak.0 > 4;
                combo(&battle) => (0, 0);
                battle.ledger.maximum_combo_damage => damage;
                moving => [lethal, lethal && combination];
                charge => [if lethal && combination { 3. } else { 0. }; 2];
                battle.last_unison_completion() => Some(&completion);
            );
            for actor in [LEADER, PARTNER] {
                assert_eq!(battle.actors[actor].tp, 0);
                assert_eq!(battle.technique_uses(actor, PRIMARY), Some(1));
            }
            if lethal {
                let result = battle.recognize_result();
                let enemy = &battle.actors[ENEMY];
                observe!(
                    battle.ledger.maximum_combo => if combination { 8 } else { 6 },
                    battle.ledger.kills() => if combination { [1, 0, 0] } else { [0, 1, 0] }, i64::from(battle.ledger.grade()) >= START_GRADE + 50,
                    result => Some(Victory),
                    actor_positions(&battle) => positions,
                    enemy.heading => 0., enemy.facing_direction => [0., 0., 1.],
                );
            } else {
                assert_eq!(battle.activity(ENEMY), Activity::Idle);
            }
        }
    }
    Ok(())
}
