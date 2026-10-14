use super::*;
use crate::tests::{
    assert_cue,
    scenario::{Step::Tick, formation},
};
use crate::{
    ActionDefinition, Activity, AttackEntry, AttackEvent, BattleClock, BattleFrame, BattleInput,
    BattleResult::Victory,
    Control, EntryCondition, MeleeDefinition,
    NormalAttack::{Finisher, Neutral},
    PreparedAttack, RecoveryBenefit, RecoveryTargets, ResourceId,
    knockdown::Recovery,
    state::ActorTask,
    tests::{self, action_request, assert_close, counted_techniques, step_idle},
};
use UnisonCompletion::{Cancelled, NoCombination};
use UnisonPhase::*;
const BASE: ActionKey = ActionKey(0);
const PRIMARY: TechniqueId = TechniqueId(1);
const ICE: TechniqueId = TechniqueId(2);
const LEADER: ActorId = ActorId(0);
const PARTNER: ActorId = ActorId(1);
// Actor 2 is the enemy in the default two-person roster.
const ENEMY: ActorId = ActorId(2);
const STEP_FORWARD: AttackEvent = AttackEvent::Move {
    forward: Some(3.),
    vertical: None,
};

#[test]
fn formation_rotation_keeps_each_unison_opener_with_its_character() {
    let mut battle = fixture(false);
    let original = battle.unison.definition.clone().unwrap();
    battle.unison.reorder_party(&[PARTNER, LEADER]);
    let reordered = &battle.unison.configured().members;
    for (slot, source) in [1, 0].into_iter().enumerate() {
        assert_eq!(reordered[slot].actor, ActorId(source as u8));
        assert_eq!(reordered[slot].opener, original.members[source].opener);
    }
}

// Deliberately synthetic timings and artwork: these cases exercise runtime ownership.
fn hit(power: u16, finisher_grade: bool) -> Arc<MeleeDefinition> {
    tests::fixed_melee(
        crate::HitRule {
            arte: true,
            power: crate::Power::Fixed(power),
            finisher_grade,
            ..tests::hit()
        },
        200.,
        200.,
    )
}

fn strike(definition: Arc<MeleeDefinition>, duration: u16) -> AttackEvent {
    AttackEvent::Contact {
        definition,
        duration,
    }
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
    let mut attack = tests::attack(12);
    attack.events = vec![
        (0, strike(hit(50, false), 1)),
        (2, strike(hit(50, true), 1)),
    ];
    let attack = ActionDefinition::attack(attack, 9);
    assert_eq!(party.resources.actions.insert(attack), BASE);
    let mut control = party.controls(1., tests::attack(1));
    Arc::make_mut(&mut control).turn_ticks = 1;
    let mut learned = Vec::new();
    for (i, actor) in party.actors.iter_mut().enumerate() {
        actor.tp = 0;
        if actor.side == Side::Party {
            actor.control_slot = crate::ControllerPort::from_index(i).unwrap();
            let setup = &mut party.resources.actor_setup[i];
            setup.control = Some(control.clone());
            setup.techniques.push(offensive(BASE, 1));
            learned.push(counted_techniques(ActorId(i as u8), &[1], &[(1, 0)]));
        }
    }
    party
        .with_technique_learning_members(learned)
        .unwrap()
        .with_unison_gauge(0, true, true)
        .unwrap()
}

fn configure<const N: usize>(
    mut prepared: crate::PreparedBattle,
    combination: bool,
    participants: [u8; N],
) -> Battle {
    let openers = participants.map(|_| prepared.resources.actions.insert(tests::action(8)));
    let mut battle = prepared.finish().unwrap();
    let effect = EffectAppearance {
        resource: ResourceId(1),
        member: 1,
    };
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
                    windup_pose: Default::default(),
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
            placement: [[-1., 0., 0.], [1., 0., 0.], [0., 0., -1.], [0., 0., 1.]],
            minimum_distance: 1.,
            short_weapon_penalty: 0.,
            restore_height: 0.,
            immune_targets: Default::default(),
            retain_gauge: false,
            windup_effect: effect,
            windup_sound: Sound::Stream(1),
            windup_color: Some([1, 2, 3]),
            entry_recovery: 0,
            recipes: if combination {
                vec![UnisonRecipe {
                    id: crate::UnisonRecipeId(1),
                    duration: 24,
                    camera_pitch: 0.,
                    prelude_x: [-10., 10.],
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
            combination_prelude: UnisonPrelude {
                duration: 60,
                camera: CameraPose {
                    eye: [0., 100., 100.],
                    focus: [0.; 3],
                    pitch: 0.,
                    yaw: 0.,
                    radius: 100.,
                },
                color: Some([64; 3]),
                effect,
                sound: Sound::Stream(1),
                voices: vec![],
            },
            damage_bonus: false,
        })
        .unwrap();
    battle
}

fn attack_mut(battle: &mut Battle, action: ActionKey) -> &mut PreparedAttack {
    tests::attack_mut(Arc::make_mut(
        &mut battle.prepared.actions.entries[action.0],
    ))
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
    let action = battle.prepared.actions.insert(spell);
    let technique = &mut battle.prepared.actor_setup[actor.index()].techniques[0];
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

fn resolve_melee(
    battle: &mut Battle,
    actor: ActorId,
    action: ActionId,
    hit: &MeleeDefinition,
) -> Result<Vec<Cue>> {
    let mut contacts = crate::contact::Contacts::default();
    contacts.melee(actor, action, hit, &[])?;
    let mut cues = Vec::new();
    contacts.resolve(battle, &mut cues, &[])?;
    Ok(cues)
}

fn contact(battle: &mut Battle, action: ActionId) {
    resolve_melee(battle, LEADER, action, &hit(1, false)).unwrap();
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

#[test]
fn unison_advances_past_maximum_and_extended_deadlines() -> Result<()> {
    let mut battle = fixture(true);
    let definition = definition_mut(&mut battle);
    definition.entry_recovery = u16::MAX - definition.members[0].artes[0].duration;
    definition.combination_prelude.duration = u16::MAX;
    definition.recipes[0].duration = u32::from(u16::MAX) + 20;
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
    assert_eq!(battle.unison.current().phase, Restoring);
    assert!(battle.idle()?.unison.is_none());
    Ok(())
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
        assert_eq!(
            complete_unison(party_fixture(true, [0, 1, 2]), &slots),
            executed(1, [0, 1])
        );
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
fn canonical_ingredient_selects_the_matching_recipe_in_role_order() {
    let mut battle = fixture(true);
    let definition = definition_mut(&mut battle);
    // The first actor's selected technique is still 1, but matches ingredient 7.
    definition.members[0].artes[0].ingredient = TechniqueId(7);
    let mut recipe = definition.recipes[0].clone();
    recipe.id = UnisonRecipeId(2);
    recipe.ingredients = vec![[TechniqueId(7), PRIMARY]];
    definition.recipes.push(recipe);
    assert_eq!(complete_unison(battle, &[1, 0]), executed(2, [0, 1]));
}

#[test]
fn interchangeable_roles_use_distinct_actors_in_input_order() {
    let mut battle = fixture(true);
    let [first, second] = &mut combination_mut(&mut battle).roles;
    first.push(second[0].clone());
    second.push(first[0].clone());
    assert_eq!(complete_unison(battle, &[1, 0]), executed(1, [1, 0]));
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

#[test]
fn unison_uses_party_slots_across_a_nonparticipant() -> Result<()> {
    let mut battle = party_fixture(false, [0, 2]);
    reach_selection(&mut battle);
    let skipped = battle.step(select(0b010))?.unison.unwrap();
    assert_eq!(skipped.blocked_slots, !0b101);
    assert!(skipped.selected.is_empty());
    let staged = battle.step(select(0b100))?.unison.unwrap();
    assert_eq!(staged.selected, [ActorId(2)]);
    assert_eq!(staged.blocked_slots, !0b001);
    battle.idle()?;
    assert!(battle.actors[2].position[2] < 0.);
    Ok(())
}

#[test]
fn sleeping_teammate_cannot_join_another_actors_unison() -> Result<()> {
    let mut battle = party_fixture(false, [0, 1, 2]);
    battle.actors[1].apply_rolled_ailment(crate::conditions::Condition::Sleep, 0, false);
    reach_selection(&mut battle);
    let frame = battle.step(select(0b110))?.unison.unwrap();
    assert_eq!(frame.selected, [ActorId(2)]);
    assert_eq!(frame.blocked_slots, !0b001);
    Ok(())
}

#[test]
fn unison_cannot_bypass_activation_requirements() {
    let mut battle = fixture(false);
    let definition = Arc::unwrap_or_clone(battle.unison.definition.take().unwrap());
    assert!(battle.can_assign_unison_arte(LEADER, PRIMARY));
    battle
        .prepared
        .technique_mut(0, BASE)
        .capabilities
        .requires_overlimit = true;
    assert!(!battle.can_assign_unison_arte(LEADER, PRIMARY));
    let error = battle.configure_unison(definition).unwrap_err();
    assert!(
        error.to_string().contains("unprepared Unison arte"),
        "{error}"
    );
}

#[test]
fn partial_unison_support_keeps_normal_artes_and_allows_clearing() -> Result<()> {
    let mut battle = party_fixture(false, [0, 2]);
    definition_mut(&mut battle).members[1].artes.clear();
    for actor in [PARTNER, ActorId(2)] {
        assert!(!battle.can_assign_unison_arte(actor, PRIMARY));
        battle.prepare_unison_arte(actor, None)?.commit();
        assert_eq!(battle.unison_arte(actor), None);
        battle.actors[actor.index()].tp = 9;
        let technique = battle.prepared_technique(actor, PRIMARY).unwrap();
        let request = action_request(actor.0, technique.action, 3);
        assert_eq!(battle.action_rejection(request)?, None);
    }
    Ok(())
}

#[test]
fn windup_frames_the_initiator_then_returns_to_the_fight() -> Result<()> {
    let mut battle = fixture(false);
    let initiator = PARTNER;
    definition_mut(&mut battle).members[1].opener_contact_ticks = 8;
    battle.actors[1].control = Control::Manual;
    battle.actors[0].position = [-286., 0., 0.];
    battle.actors[1].position = [-32.5, 0., 0.];
    battle.actors[2].position = [286., 0., 0.];
    let camera = crate::camera::Camera::new(
        crate::CameraDefinition {
            leader: LEADER,
            stage_pitch: 0.,
            auto_zoom: true,
            yaw_limits: None,
        },
        &battle.actors,
        ActorId(2),
    )?;
    battle.camera = Some(camera);
    step_idle(&mut battle, 30)?;
    let wide = battle.camera.as_ref().unwrap().frame();
    let start = battle.step(activate(initiator))?;
    assert!(start.camera.unwrap().focus[0] < wide.focus[0]);
    step_idle(&mut battle, u32::from(WINDUP_TICKS - 1))?;
    let close = battle.idle()?.camera.unwrap();
    assert_eq!([close.focus[0], close.focus[2]], [-32.5, 0.]);
    assert!((close.radius - 1900.).abs() < 0.1);
    assert!(close.radius < wide.radius);

    let swing = battle.idle()?;
    assert_eq!(swing.unison.unwrap().phase, Opening);
    assert!(swing.camera.unwrap().focus[0] > close.focus[0]);
    step_idle(&mut battle, 6)?;
    let pullback = battle.idle()?.camera.unwrap();
    // At this distance the recorded camera is already easing back at ordinary speed.
    assert!((pullback.eye[2] - 2273.).abs() < 3., "{pullback:?}");

    // Land the opener off the combat line with one update of scene framing left.
    battle.actors[2].position = [-32.5, 0., 100.];
    let opener = battle.unison.current().opener_action.unwrap();
    resolve_melee(&mut battle, initiator, opener, &hit(1, false))?;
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
    step_idle(&mut battle, u32::from(FIRST_SELECTION_TICKS) + 1)?;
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
    assert!(battle.idle()?.camera.unwrap().pitch < timeout.pitch);
    Ok(())
}

#[test]
fn elemental_spell_keeps_the_base_recipe_and_finishes_its_longer_volley() -> Result<()> {
    let mut battle = fixture(true);
    attack_mut(&mut battle, BASE).events.clear();
    let mut shot = tests::contact_projectile(false, false);
    shot.motion.origin = crate::ProjectileOrigin::TargetFloor;
    shot.contact.as_mut().unwrap().hit.kind = crate::DamageKind::Magic;
    let mut spell = tests::cast(1, 9);
    Arc::make_mut(&mut tests::cast_mut(&mut spell).release).projectiles =
        vec![crate::SpellProjectile::new(0, Arc::new(shot))];
    set_spell(&mut battle, 1, spell, 60);
    battle.actors[1].equipment.stats.intelligence = 20;
    let caster = PARTNER;
    let base = battle.prepared.actor_setup[1].techniques[0];
    let mut spell = (*battle.prepared.actions[base.action]).clone();
    let release = Arc::make_mut(&mut tests::cast_mut(&mut spell).release);
    release.duration = 70;
    release.projectiles[0].at = 60;
    // The enemy aim leaves no ally selection. A previous order healed the leader.
    battle.runtime[caster.index()].support_target = LEADER;
    release.recovery.push(tests::recovery(
        60,
        RecoveryTargets::Target,
        RecoveryBenefit::Hp {
            percent: 10,
            lucky: false,
        },
    ));
    let variant = crate::PreparedTechnique {
        action: battle.prepared.actions.insert(spell),
        catalogue: ICE,
        element: Some(crate::Element::Ice),
        ..base
    };
    battle.prepared.actor_setup[1].techniques.push(variant);
    battle
        .prepared
        .elemental_variants
        .insert(variant.catalogue, (base.catalogue, crate::Element::Ice, 1));
    battle.actors[1].equipment.base_element = variant.element;
    definition_mut(&mut battle)
        .variant_durations
        .insert(variant.action, 100);
    // Both spells are learned on the doll, but only the base is assignable.
    let mut doll = battle.clone();
    doll.prepared.actor_setup[1].battle_form = true;
    doll.learning_members[1] = counted_techniques(caster, &[1, 2], &[(2, 49)]);
    assert!(doll.can_assign_unison_arte(caster, base.catalogue));
    assert!(!doll.can_assign_unison_arte(caster, variant.catalogue));

    battle.learning_members[1] = counted_techniques(caster, &[1], &[(2, 49)]);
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
    Ok(())
}

#[test]
fn opener_restores_carried_visibility_on_a_miss_and_at_staging() -> Result<()> {
    let mut battle = fixture(false);
    let member = &mut definition_mut(&mut battle).members[0];
    member.opener_contact_ticks = 1;
    let opener = member.opener;
    let [sword, shield] = [0, 1].map(|slot| Some(crate::WeaponSlot(slot)));
    attack_mut(&mut battle, opener).events = vec![
        (
            0,
            AttackEvent::WeaponVisibility(vec![(sword, true), (shield, true)]),
        ),
        (0, AttackEvent::WeaponVisibility(vec![(sword, false)])),
    ];
    let mut body = tests::model_definition(1, [(1, 30.)]);
    tests::attach_weapon(&mut body, sword, true);
    tests::attach_weapon(&mut body, shield, false);
    battle.set_models(tests::models(
        battle.actors(),
        [Some(Arc::new(body)), None, None],
    )?);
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
    step_idle(&mut miss, 8)?;
    assert_eq!(visible(&mut miss)?, [true, false]);

    battle.unison_opener_contact(LEADER, action, ActorId(2), true);
    advance_to_phase(&mut battle, Selecting, 1);
    assert_eq!(battle.step(select(1))?.unison.unwrap().phase, Staging);
    assert_eq!(visible(&mut battle)?, [true, false]);
    Ok(())
}

#[test]
fn opener_avoids_spell_damage_but_can_be_interrupted_by_a_forced_reaction() -> Result<()> {
    let ally = LEADER;
    let initiator = PARTNER;
    for force in [false, true] {
        let mut battle = fixture(false);
        battle.actors[initiator.index()].control = Control::Manual;
        let mut spell = tests::contact_projectile(false, true);
        spell.lifetime = None;
        // Give the lingering spell one contact point at each party member.
        spell.motion.contact_path = vec![vec![
            battle.actor(initiator)?.position,
            battle.actor(ally)?.position,
        ]];
        let contact = spell.contact.as_mut().unwrap();
        contact.cooldown = 1;
        contact.hit.kind = crate::DamageKind::Magic;
        contact.hit.reaction.force = force;
        battle.emit_at(
            Arc::new(spell),
            ActionId(99),
            ActorId(2),
            initiator,
            [0.; 3],
            0.,
        )?;

        // Age the projectile past its birth frame so it hits as soon as windup ends.
        battle.idle()?;
        let hp = battle.actor(initiator)?.hp;
        let ally_hp = battle.actor(ally)?.hp;
        battle.step(activate(initiator))?;
        advance_to_phase(&mut battle, Opening, 70);
        assert_eq!(battle.actor(initiator)?.hp, hp);
        assert!(battle.actor(ally)?.hp < ally_hp);
        if force {
            assert_eq!(battle.activity(initiator), Activity::Hurt);
            continue;
        }
        assert_eq!(battle.activity(initiator), Activity::Action);

        // After a miss, the sixtieth ordinary actor update ends protection.
        step_idle(&mut battle, 58)?;
        assert_eq!(battle.last_unison_completion(), Some(&Cancelled));
        assert_eq!(battle.actor(initiator)?.hp, hp);
        battle.idle()?;
        assert!(battle.actor(initiator)?.hp < hp);
        assert_eq!(battle.activity(initiator), Activity::Hurt);
    }
    Ok(())
}

#[test]
fn companion_kill_during_unison_leaves_the_hud_with_the_opener_until_it_returns() -> Result<()> {
    let mut encounter = fixture(false);
    let target = ENEMY;
    encounter.enemy_presentation = crate::enemy_presentation::State::new(
        &mut encounter.actors,
        &[crate::EnemyPresentation {
            actor: target,
            definition: resonance_content::battle_enemy::Presentation {
                opening: None,
                conversation: None,
                defeat: resonance_content::battle_voice::TimedVoice {
                    sound: None,
                    ticks: 3,
                },
            },
            model: ResourceId(0),
            speaker: None,
            speaker_model: None,
        }],
        false,
    );
    for (opener_ticks, expected_hold_ticks) in [(3, 4), (30, 0)] {
        let mut battle = encounter.clone();
        definition_mut(&mut battle).members[0].opener_contact_ticks = opener_ticks;
        battle.actors[1].tp = 9;
        battle.actors[target.index()].hp = 1;
        assert!(battle.start_actor_command(arte_request(PARTNER), &mut vec![],)?);
        opening(&mut battle);
        let mut frame = battle.snapshot();
        assert!(!frame.actors[target.index()].available());
        assert_eq!(frame.unison.as_ref().unwrap().phase, Opening);
        for _ in 0..opener_ticks {
            frame = battle.idle()?;
            assert_eq!(frame.clock, BattleClock::Running);
            assert!(!frame.enemy_defeat_started);
            if frame.unison.is_none() {
                break;
            }
            assert!(frame.recognized_result.is_none());
        }
        assert!(frame.unison.is_none());
        // A full gauge cannot start a new opener once the boss defeat takes over.
        battle.add_unison_gauge(crate::MAX_UNISON_GAUGE, &mut vec![]);
        frame = battle.step(activate(LEADER))?;
        assert!(frame.unison.is_none());
        let mut hold_ticks = 0;
        for _ in 0..20 {
            assert_eq!(frame.recognized_result, Some(Victory));
            hold_ticks += usize::from(frame.clock == BattleClock::DefeatHold);
            frame = battle.idle()?;
        }
        assert_eq!(hold_ticks, expected_hold_ticks);
        assert!(!frame.enemy_defeat_started);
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
    prepared.technique_learning_members[0] = counted_techniques(
        LEADER,
        if learned { &[1, 2] } else { &[1] },
        &[(1, prior), (2, 49)],
    );
    let prepared = prepared
        .with_elemental_variants([(PRIMARY, crate::Element::Ice, ICE, 200)])
        .unwrap();
    let mut battle = configure(prepared, true, [0, 1]);
    definition_mut(&mut battle).entry_recovery = 12;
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
    assert_eq!(battle.unison.current().camera.unwrap().yaw, orbit.yaw);
    assert_eq!(battle.random, expected);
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
            alternate: Arc::new(tests::action(80)),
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
        let sequence = battle.sequence(&selection.tracked_action.unwrap()).unwrap();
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
    let mut entry = tests::action(30);
    let shot = tests::contact_projectile(false, false);
    tests::attack_mut(&mut entry).events = vec![
        (
            1,
            AttackEvent::Land {
                pose: None,
                effect: None,
                settle: None,
                recovery_pose: None,
            },
        ),
        (1, AttackEvent::projectile(Arc::new(shot))),
    ];
    let (mut battle, _) = elemental_unison(entry, 199, false);
    definition_mut(&mut battle).members[0].artes[0].altitude = 10000.;
    select_members(&mut battle, &[0]);
    // The usual deadline is 30 ticks plus 12 for recovery.
    step_idle(&mut battle, 45)?;
    assert!(battle.actors[0].airborne());
    battle.actors[0].position[1] = 0.;
    let frame = battle.idle()?;
    assert_cue!(frame.cues, Cue::ProjectileStarted { .. });
    advance_to_phase(&mut battle, Restoring, 20);
    Ok(())
}

#[test]
fn elemental_unison_keeps_the_successful_steal_timeline() -> Result<()> {
    use crate::item::{ItemLoan, Provider, Release, ScanLoan, StealRequest, Stolen};
    struct Loot;
    impl Provider for Loot {
        fn steal(&mut self, _: StealRequest) -> Result<Option<Stolen>> {
            Ok(Some(Stolen::Gald(1)))
        }
        fn acquire_item(&mut self, _: Release) -> Result<ItemLoan<'_>> {
            unreachable!()
        }
        fn acquire_scan(&mut self, _: Release) -> Result<ScanLoan<'_>> {
            unreachable!()
        }
    }

    let mut entry = tests::action(30);
    tests::attack_mut(&mut entry).events.push((
        1,
        AttackEvent::Steal(Arc::new(crate::StealDefinition {
            gald: true,
            luck_divisor: 8u16.try_into()?,
            success: Arc::new(tests::action(80)),
            success_voice: None,
            failure_voice: None,
        })),
    ));
    let (mut battle, _) = elemental_unison(entry, 199, false);
    select_members(&mut battle, &[0]);
    battle.idle()?;
    let run = battle.unison.current();
    let id = run.selections[0].tracked_action.unwrap();
    battle.sequence_mut(&id).unwrap().struck_target = Some(ActorId(2));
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
        let mut alternate = tests::action(40);
        alternate.tp_cost = 7;
        tests::attack_mut(&mut alternate)
            .events
            .push((38, strike(hit(50, false), 1)));
        let base = Arc::make_mut(&mut battle.prepared.actions.entries[0]);
        base.tp_cost = 7;
        *tests::attack_mut(base) = PreparedAttack {
            entry: Some(AttackEntry {
                alternate: Arc::new(alternate),
                condition: lucky(minimum_uses),
            }),
            // A failed roll must keep the authored 24-tick placement.
            ..PreparedAttack::new(60)
        };
        let uses = (prior + 1).min(999);
        select_track(&mut battle, roll, duration)?;
        if toss || ice_weapon {
            let id = battle.unison.current().selections[0]
                .tracked_action
                .unwrap();
            let sequence = battle.sequence(&id).unwrap();
            assert_eq!(sequence.action, if toss { BASE } else { ice });
            let ActionExecution::Attack(attack) = &sequence.definition.execution else {
                unreachable!()
            };
            assert_eq!(attack.end_at, duration);
            assert!(attack.entry.is_none());
        }
        assert_uses(&battle, uses);
        if toss {
            let hp = battle.actors[2].hp;
            step_idle(&mut battle, 42)?;
            assert!(battle.actors[2].hp < hp, "late contact lost");
        }
    }
    Ok(())
}

#[test]
fn normal_finisher_keeps_the_combo_through_unison_opening_and_selection() {
    // Include the last hurt and recovery visits: acceptance owns the still-live
    // combo even when less recovery remains than the opener's contact startup.
    for delay in [0, 4, 8, 24, 30, 31] {
        let mut battle = fixture(false);
        let owner = LEADER;
        let target = ENEMY;
        let mut contact = hit(1, false);
        let rule = &mut Arc::make_mut(&mut contact).hit;
        rule.arte = false;
        rule.reaction.hitstun = 30;
        let controls = battle.prepared.actor_setup[0].control.as_ref().unwrap();
        let normals = controls.normals;
        for normal in [Neutral, Finisher] {
            let attack = attack_mut(&mut battle, normals[normal as usize].action);
            attack.end_at = 30;
            attack.chain_at = Some(2);
            attack.events = vec![(0, strike(Arc::clone(&contact), 1))];
        }
        let opener = battle.unison.configured().members[0].opener;
        let attack = attack_mut(&mut battle, opener);
        attack.end_at = 30;
        attack.events = vec![(13, strike(contact, 9))];
        definition_mut(&mut battle).members[0].opener_contact_ticks = 30;
        let neutral = normals[Neutral as usize].action;
        let start = action_request(owner.0, neutral, target.0);
        assert!(battle.start_actor_command(start, &mut vec![]).unwrap());
        battle.idle().unwrap();
        assert_eq!(battle.actors[2].reaction.combo_hits, 1);
        let mut input = crate::ControlInput::neutral(owner);
        input.attack.pressed = true;
        battle.step(BattleInput::from(input)).unwrap();
        if battle.actors[2].reaction.combo_hits != 2 {
            battle
                .idle_until(8, |b, _| b.actors[2].reaction.combo_hits == 2)
                .unwrap();
        }
        assert_eq!(battle.actors[2].reaction.combo_hits, 2);
        let (_, action) = battle.runtime[0].task().action().unwrap();
        assert_eq!(action.definition.normal, Some(Finisher));
        step_idle(&mut battle, delay).unwrap();
        let remaining = |battle: &Battle| match battle.runtime[2].task() {
            ActorTask::Hurt { remaining } => Some(*remaining),
            ActorTask::Recovering {
                after_hit: true, ..
            } => None,
            _ => panic!("ordinary combo recovered before activation"),
        };
        let before = remaining(&battle);
        let opener = opening(&mut battle);
        assert_eq!(battle.actors[2].reaction.combo_hits, 2);
        assert_eq!(remaining(&battle), before);
        let mut saw_opener = false;
        battle
            .idle_until(35, |battle, frame| {
                let (hits, damage) = combo(battle);
                assert!(hits >= 2 && damage >= 2);
                saw_opener |= frame.has_cue(|cue| {
                    matches!(cue, Cue::Hit {
        actor, source: crate::ContactSource::Melee { action, .. }, ..
  } if *actor == target && *action == opener)
                });
                frame.unison.as_ref().unwrap().phase == Selecting
            })
            .unwrap();
        assert!(saw_opener);
        assert_eq!(combo(&battle).0, 3);
        battle
            .trace(std::iter::repeat_n((Tick, (Selecting, 3)), 20), |b, f| {
                (f.unison.as_ref().unwrap().phase, combo(b).0)
            })
            .unwrap();
        battle.step(select(1)).unwrap();
        battle.idle().unwrap();
        assert_eq!(battle.actors[2].reaction.combo_hits, 4);
    }
}

#[test]
fn conversation_immunity_preserves_authored_immunity_and_excludes_opening_contacts() {
    for immune in [false, true] {
        let mut battle = fixture(false);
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
        battle.advance_enemy_conversations(None, &mut vec![]);
        let opener = opening(&mut battle);
        contact(&mut battle, opener);
        battle
            .idle_until(10, |_, frame| frame.unison.is_none())
            .unwrap();
        assert!(!battle.unison.active());
        step_idle(&mut battle, 4).unwrap();
        assert!(!battle.enemy_conversations.active(target));
        assert_eq!(
            battle.unison.configured().immune_targets.contains(&target),
            immune
        );
    }
}

#[test]
fn opening_combo_handoff_releases_on_miss_and_excludes_finished_or_immune_targets() {
    for (expired, immune) in [(false, false), (true, false), (false, true)] {
        let mut battle = fixture(false);
        let target = ENEMY;
        contact(&mut battle, ActionId(100));
        contact(&mut battle, ActionId(101));
        battle.idle().unwrap();
        assert!(matches!(
            battle.runtime[2].task(),
            ActorTask::Hurt { remaining: 1 }
        ));
        if expired {
            step_idle(&mut battle, 3).unwrap();
            assert_eq!(battle.actors[2].reaction.combo_hits, 0);
        }
        if immune {
            definition_mut(&mut battle).immune_targets.insert(target);
        }
        // Another victim's recovery must keep running during this opener.
        battle.begin_hurt(PARTNER, 1, &mut vec![]);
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
            step_idle(&mut battle, 2).unwrap();
        }
        assert_eq!(combo(&battle), (0, 0));
        assert_eq!(battle.activity(target), Activity::Idle);
    }
}

#[test]
fn a_stopped_initiator_keeps_the_gauge_until_thaw() -> Result<()> {
    let mut battle = fixture(false);
    battle.actors[0].time_stop = 2;
    assert!(battle.step(activate(LEADER))?.unison.is_none());
    assert_eq!(battle.unison_gauge(), crate::MAX_UNISON_GAUGE);
    battle.idle()?;
    opening(&mut battle);
    Ok(())
}

fn try_activation(battle: &mut Battle) -> bool {
    battle
        .step_unison(Some(UnisonInput::Activate(LEADER)), &mut vec![])
        .unwrap();
    battle.unison.active()
}

#[test]
fn a_party_scene_blocks_a_teammates_unison_opener() {
    let mut battle = fixture(false);
    let scene = battle.allocate_action_id().unwrap();
    battle.begin_action_scene(scene, PARTNER, 30);
    assert!(!try_activation(&mut battle));
    assert_eq!(battle.unison_gauge(), crate::MAX_UNISON_GAUGE);
    battle.end_action_scene(scene);
    opening(&mut battle);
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
        battle.prepared.technique_mut(0, BASE).capabilities.family = family;
        let request = arte_request(LEADER);
        assert!(battle.start_actor_command(request, &mut vec![]).unwrap());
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
            battle.interrupt_actor(LEADER, &mut vec![]);
            battle.enter_idle(LEADER);
            assert!(try_activation(&mut battle));
        }
    }
}

#[test]
fn opener_requires_its_own_action_and_effective_contact() {
    let mut battle = fixture(false);
    let action = opening(&mut battle);
    contact(&mut battle, ActionId(action.0 + 1));
    assert!(battle.unison.current().geometric_contact.is_none());
    battle.actors[2].equipment.affinities[0] = crate::Affinity::Immune;
    contact(&mut battle, action);
    let run = battle.unison.current();
    assert_eq!(run.geometric_contact, Some(ActorId(2)));
    assert!(run.effective_contact.is_none());
    let hp = battle.actors[2].hp;
    battle.actors[2].equipment.affinities[0] = crate::Affinity::Absorb;
    battle.actors[2].reaction.armor.threshold = 10;
    contact(&mut battle, action);
    assert!(battle.actors[2].hp < hp);
    assert_eq!(battle.unison.current().effective_contact, Some(ActorId(2)));
}

// The last actor is the victim in the two-member party scenarios.
fn combo(battle: &Battle) -> (i32, i32) {
    let reaction = &battle.actors[2].reaction;
    (reaction.combo_hits, reaction.combo_damage)
}

#[track_caller]
fn check_combo(battle: &Battle, phase: Option<UnisonPhase>, previous: &mut (i32, i32)) {
    let next = combo(battle);
    assert!(
        next.0 >= previous.0 && next.1 >= previous.1,
        "combo lost at {phase:?}: {previous:?} -> {next:?}"
    );
    *previous = next;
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

#[test]
fn surviving_target_keeps_combo_through_unison_and_ordinary_recovery() {
    for combination in [false, true] {
        for (duration, followup, can_knock_down) in
            [(30, false, true), (60, true, true), (60, false, false)]
        {
            let mut battle = fixture(combination);
            let target = ENEMY;
            let victim = &mut battle.actors[2];
            victim.hp = 10_000;
            victim.equipment.max_hp = 10_000;
            victim.reaction.stagger.duration = duration;
            victim.reaction.profile.can_knock_down = can_knock_down;
            let action = opening(&mut battle);
            contact(&mut battle, action);
            contact(&mut battle, action);
            assert_eq!(battle.actors[2].reaction.combo_hits, 2);

            let mut selecting = 0;
            let mut second_selected = false;
            let mut saw_combination_pose = false;
            let mut saw_combined = false;
            let mut held = (2, 2);
            let mut contributors = battle.actors[2].reaction.contributor_hits.clone();
            for _ in 0..300 {
                let run = battle.unison.current();
                if run.phase == Restoring {
                    // The held victim never visits ordinary recovery during
                    // the scene. Its final hit leaves a fresh down window.
                    assert!(!battle.actors[2].reaction.stagger.initialized);
                    assert!(!battle.actors[2].reaction.contact_recovery_command);
                    assert!(!battle.actors[2].reaction.contact_recovery_sampled);
                }
                let input = match run.phase {
                    // Keep the first selection open, then leave a gap between
                    // performers longer than either synthetic hit's stun.
                    Selecting if selecting == 60 => select(1),
                    Selecting => {
                        selecting += 1;
                        Default::default()
                    }
                    Executing if !second_selected && run.elapsed == 20 => {
                        second_selected = true;
                        select(2)
                    }
                    _ => Default::default(),
                };
                let previous = run.phase;
                let frame = battle.step(input).unwrap();
                let phase = frame.unison.as_ref().map(|scene| scene.phase);
                check_scene_cleanup(&frame, previous, phase);
                if phase.is_none() && !can_knock_down {
                    assert_eq!(combo(&battle), (0, 0));
                    break;
                }
                check_combo(&battle, phase, &mut held);
                contributors.clone_from(&battle.actors[2].reaction.contributor_hits);
                if let Some(scene) = frame.unison {
                    saw_combination_pose |= scene.phase == CombinationPose;
                    saw_combined |= scene.phase == Combined;
                } else {
                    break;
                }
            }
            assert!(!battle.unison.active());
            assert!(second_selected && held.0 > 2);
            assert_eq!([saw_combination_pose, saw_combined], [combination; 2]);
            if can_knock_down {
                assert_eq!(battle.activity(target), Activity::KnockedDown);
                let stagger = &battle.actors[2].reaction.stagger;
                assert!(stagger.initialized && stagger.window > 0);
                let ticks = u32::from(duration);
                let ActorTask::Knockdown(Recovery::Down { remaining }) = battle.runtime[2].task()
                else {
                    panic!("expected a fresh down window");
                };
                assert_eq!(*remaining, ticks - 1);
                if followup {
                    // A normal hit on a downed enemy continues the scene combo.
                    let mut attack = hit(7, false);
                    let reaction = &mut Arc::make_mut(&mut attack).hit.reaction;
                    reaction.hits_down = true;
                    reaction.hitstun = 5;
                    let cues = resolve_melee(&mut battle, LEADER, ActionId(999), &attack).unwrap();
                    held = (held.0 + 1, held.1 + 7);
                    assert_eq!(combo(&battle), held);
                    assert_eq!(
                        battle.actors[2].reaction.contributor_hits[0],
                        contributors[0] + 1
                    );
                    assert!(cues.contains(&Cue::Combo {
                        actor: target,
                        hits: held.0,
                        damage: held.1
                    }));
                    battle
                        .idle_until(30, |b, _| b.activity(target) == Activity::Idle)
                        .unwrap();
                    assert_eq!(battle.actors[2].reaction.contributor_hits, vec![0; 3]);
                } else {
                    // Without a follow-up, the get-up task owns the counter until idle.
                    let timeout = ticks + crate::knockdown::GET_UP_DURATION + 2;
                    battle
                        .idle_until(timeout as usize, |b, _| {
                            if b.activity(target) == Activity::Idle {
                                return true;
                            }
                            assert_eq!(combo(b), held);
                            assert_eq!(b.actors[2].reaction.contributor_hits, contributors);
                            false
                        })
                        .unwrap();
                }
            }
            assert_eq!(battle.activity(target), Activity::Idle);
            assert_eq!(combo(&battle), (0, 0));
            assert_eq!(battle.ledger.maximum_combo_damage, held.1 as u32);
        }
    }
}

#[test]
fn selected_unison_movers_separate_unless_the_move_passes_through() {
    for pass_through in [false, true] {
        let mut battle = fixture(false);
        let attack = attack_mut(&mut battle, BASE);
        attack.events = vec![
            (4, STEP_FORWARD),
            (
                4,
                AttackEvent::PassThrough {
                    enabled: pass_through,
                    duration: 0,
                },
            ),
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
        battle.idle().unwrap();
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
        assert_eq!(battle.actors[1].position, hidden);
    }
}

#[test]
fn magic_in_a_combined_attack_does_not_inherit_the_last_spells_charge() -> Result<()> {
    let mut battle = fixture(true);
    attack_mut(&mut battle, BASE).events.clear();
    battle.actors[0].equipment.stats.intelligence = 100;
    battle.actors[2].hp = 2000;
    let mut contact = hit(1, false);
    let rule = &mut Arc::make_mut(&mut contact).hit;
    rule.kind = crate::DamageKind::Magic;
    rule.power = crate::Power::Normal;
    let mut attack = tests::attack(12);
    attack.events.push((4, strike(contact, 1)));
    let combined = ActionDefinition::attack(attack, 0);
    let action = battle.prepared.actions.insert(combined);
    combination_mut(&mut battle).roles[0][0].action = action;
    select_members(&mut battle, &[0, 1]);
    advance_to_phase(&mut battle, Combined, 110);
    for previous_charge in [0, 100, 150] {
        let mut attempt = battle.clone();
        attempt.actors[0].casting_state.power_percent = previous_charge;
        let before = attempt.actors[2].hp;
        step_idle(&mut attempt, 6)?;
        let damage = before - attempt.actors[2].hp;
        assert!(
            (96..=104).contains(&damage),
            "previous charge {previous_charge}, damage {damage}"
        );
    }
    Ok(())
}

#[test]
fn combined_attack_stops_ingredient_recoil_and_keeps_its_last_stride() {
    let mut battle = fixture(true);
    // The performer moves from the left to the far side of the target at entry.
    // Its new body overlaps by two units, and its previous center directs the push along X.
    let execution = combination_mut(&mut battle);
    execution.roles[0][0].placement = Some(UnisonPlacement {
        direction: [0., 0., 1.],
        distance: 10.,
    });
    battle.actors[2].body.collider = Some(crate::Collider::sphere(10.));
    let mut contact = hit(1, false);
    Arc::make_mut(&mut contact).hit.reaction.recoil.impulse = [10., 24.];
    attack_mut(&mut battle, BASE).events = vec![(10, strike(contact, 1))];
    select_members(&mut battle, &[0, 1]);
    advance_to_phase(&mut battle, CombinationPose, 40);
    let target = &battle.actors[2];
    assert!(target.movement.forward_step > 2.);
    assert_eq!([target.movement.forward, target.movement.vertical], [0.; 2]);

    advance_to_phase(&mut battle, Combined, 70);
    assert_eq!(battle.actors[2].position, [2., 0., 0.]);
    battle.idle().unwrap();
    assert_eq!(battle.actors[2].position, [2., 0., 0.]);

    // The combined strike still launches a target whose defeat is deferred.
    battle.actors[2].hp = 1;
    step_idle(&mut battle, 12).unwrap();
    let target = &battle.actors[2];
    assert_eq!(target.hp, 0);
    assert!(target.available() && target.position[1] > 0.);
}

fn unison_models(battle: &Battle) -> crate::Models {
    let mut model = tests::model_definition(1, [(0, 100.), (1, 3.)]);
    model.idle_motions = [Some(0); 2];
    model.body_spheres.push(crate::BodySphere {
        bone: 0,
        radius: 2.,
    });
    tests::models(
        battle.actors(),
        vec![Some(Arc::new(model)); battle.actors().len()],
    )
    .unwrap()
}

#[test]
fn either_ingredient_can_adjust_both_opening_draws_without_moving_contact() -> Result<()> {
    for opt_in in [None, Some(0_usize), Some(1)] {
        let mut battle = fixture(true);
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
        battle.set_models(unison_models(&battle));
        battle.step(select(1))?;
        battle.step(select(2))?;
        advance_to_phase(&mut battle, Combined, 100);
        let frame = draw_snapshot(&mut battle)?;
        for (model, side) in frame.models[..2].iter().zip([-1., 1.]) {
            let mark = [side * 10., 0., 0.];
            let resolved = [side * 14., 0., 0.];
            let body = battle.unison.entry_body(model.actor).unwrap();
            assert_eq!(body.position, mark);
            assert_eq!(frame.actors[model.actor.index()].position, resolved);
            let shown = if opt_in.is_some() { resolved } else { mark };
            assert_eq!(model.world[3][..3], shown);
        }
    }
    Ok(())
}

#[test]
fn selected_artes_defer_defeat_then_restore_the_ordinary_battle() -> Result<()> {
    for combination in [false, true] {
        let mut battle = fixture(combination);
        let models = unison_models(&battle);
        attack_mut(&mut battle, BASE).events.push((4, STEP_FORWARD));
        let selected =
            |battle: &Battle| battle.unison.configured().members[1].selected_arte(battle);
        assert!(selected(&battle).is_some());
        battle.prepare_unison_arte(PARTNER, None)?.commit();
        assert!(selected(&battle).is_none());
        battle.prepare_unison_arte(PARTNER, Some(PRIMARY))?.commit();
        let action = opening(&mut battle);
        battle.actors[2].reaction.combo_hits = 3;
        battle.actors[2].reaction.combo_damage = 30;
        battle.actors[2].reaction.contributor_hits[0] = 3;
        contact(&mut battle, action);
        advance_to_phase(&mut battle, Selecting, 4);
        battle.set_models(models);
        battle.actors[1].reaction.protection.item();
        battle.actors[2].reaction.protection.recover();
        let positions = actor_positions(&battle);
        crate::control::snap_heading(&mut battle.actors[2], [0., 0., 1.]);
        let staged = battle.step(select(0b11))?.unison.unwrap();
        assert_eq!(staged.phase, Staging);
        assert!(
            battle
                .actors
                .iter()
                .all(|actor| actor.reaction.protection == crate::Protection::default())
        );
        assert_eq!(staged.selected, [LEADER]);
        assert_eq!(battle.actors[2].heading, 0.);
        assert_eq!(combo(&battle), (4, 31));
        assert_eq!(battle.actors[2].reaction.contributor_hits[0], 4);
        let running = battle.step(select(0b10))?.unison.unwrap();
        assert_eq!(running.selected, [LEADER, PARTNER]);
        assert_eq!(battle.actors[2].heading, -90.);
        assert_eq!(battle.actors[2].facing_direction, [-1., 0., 0.]);
        let mut saw_deferred = false;
        let mut saw_followup = false;
        let mut marked_defeat = false;
        let mut defeated = 0;
        let mut combined_phases = [false; 2];
        let mut charge_frames = [0.; 2];
        let placed = draw_snapshot(&mut battle)?;
        for model in &placed.models[..2] {
            let position = placed.actors[model.actor.index()].position;
            assert_ne!(position, positions[model.actor.index()]);
            assert_eq!(model.world[3][..3], position);
        }
        let mut moving = [false; 2];
        let mut combo = (4, 31);
        for _ in 0..160 {
            let previous = battle.actors[0].position;
            let mut frame = battle.idle()?;
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, true)?;
            let phase = frame.unison.as_ref().map(|run| run.phase);
            let current = frame.actors[0].position;
            let shown = &frame.models[0].world[3][..3];
            if matches!(phase, Some(Executing | Combined)) && current != previous {
                moving[usize::from(phase == Some(Combined))] = true;
                for (coordinate, expected) in shown.iter().zip(previous) {
                    assert_close(*coordinate, expected, 0.001);
                }
            } else if matches!(phase, Some(CombinationPose) | None) {
                assert_eq!(shown, current);
            }
            if battle.actors[2].available() {
                check_combo(&battle, phase, &mut combo);
            }
            if let Some(unison) = &frame.unison {
                combined_phases[0] |= unison.phase == CombinationPose;
                combined_phases[1] |= unison.phase == Combined;
                if unison.phase == CombinationPose {
                    assert_eq!(unison.hidden, [ActorId(2)]);
                    assert!((0..3).all(|actor| !battle.unison.includes_body(ActorId(actor))));
                    for model in &frame.models[..2] {
                        assert_eq!(model.clip, 1, "charge pose reverted during the light scene");
                        assert!(model.frame >= charge_frames[model.actor.index()]);
                        charge_frames[model.actor.index()] = model.frame;
                    }
                } else if unison.phase == Combined {
                    assert!(unison.hidden.contains(&PARTNER));
                    assert!(!unison.hidden.contains(&ActorId(2)));
                    let bodies = [LEADER, PARTNER, ENEMY].map(|id| battle.unison.includes_body(id));
                    assert_eq!(bodies, [true, false, true]);
                }
            }
            saw_followup |= frame
                .hits_on(ActorId(2))
                .any(|hit| hit.hp_change == 0 && hit.is_damage());
            defeated += frame.count_cues(|cue| matches!(cue, Cue::Defeated { actor: ENEMY }));
            if battle.actors[2].hp == 0 && battle.actors[2].available() {
                saw_deferred = true;
                marked_defeat |= battle.unison.current().pending_defeat == Some(true);
                assert!(battle.recognize_result().is_none());
                assert_eq!(battle.ledger.kills, [0, 0, 0]);
            }
            if frame.unison.is_none() {
                break;
            }
        }
        assert!(saw_deferred && saw_followup && marked_defeat);
        assert!(!battle.unison.active());
        assert_eq!(defeated, 1);
        assert_eq!(battle.ledger.maximum_combo, if combination { 8 } else { 6 });
        assert_eq!(battle.ledger.maximum_combo_damage, combo.1 as u32);
        assert_eq!(battle.actors[2].reaction.combo_hits, 0);
        assert_eq!(combined_phases, [combination; 2]);
        assert_eq!(moving, [true, combination]);
        assert_eq!(charge_frames, [if combination { 3. } else { 0. }; 2]);
        let kills = if combination { [1, 0, 0] } else { [0, 1, 0] };
        assert_eq!(battle.ledger.kills, kills);
        assert!(i64::from(battle.ledger.grade()) >= START_GRADE + 50);
        assert_eq!(battle.recognize_result(), Some(Victory));
        let completion = if combination {
            executed(1, [0, 1])
        } else {
            NoCombination
        };
        assert_eq!(battle.last_unison_completion(), Some(&completion));
        assert_eq!(actor_positions(&battle), positions);
        assert_eq!(battle.actors[2].heading, 0.);
        assert_eq!(battle.actors[2].facing_direction, [0., 0., 1.]);
        for actor in [LEADER, PARTNER] {
            assert_eq!(battle.actors[actor.index()].tp, 0);
            assert_eq!(battle.technique_uses(actor, PRIMARY), Some(1));
        }
    }
    Ok(())
}
