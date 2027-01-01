//! Exercise combo physics through published actions, models and ordinary inputs.
//! GC reference receipts are retained in tools/oracle/fixtures/battle-physics.json.
use super::*;
use resonance_battle::{
    Activity, ActorId, BattleFrame, ContactSource, Control, ControlInput, Cue, HitResult,
    TechniqueId,
};
use resonance_content::menu_data::ExEffect as Ex;

mod residents;

impl ColdEncounter {
    fn battle(&self, character: u8, learned: &[u16], mode: Control) -> Result<FixtureBattle> {
        self.battle_with_recipient(character, learned, mode, |_| {})
    }

    fn battle_with_recipient(
        &self,
        character: u8,
        learned: &[u16],
        mode: Control,
        configure: impl Fn(&mut Actor),
    ) -> Result<FixtureBattle> {
        self.battle_with_loadout(character, learned, mode, 1, Default::default(), configure)
    }

    fn battle_with_loadout(
        &self,
        character: u8,
        learned: &[u16],
        mode: Control,
        formation: u16,
        skills: [Option<resonance_content::ex_skills::Key>; 4],
        configure: impl Fn(&mut Actor),
    ) -> Result<FixtureBattle> {
        let mut party = self.party(&[character])?;
        party.settings.battle_controls = [0; 4];
        let index = party
            .member_index(&party.formation[0])
            .map_err(anyhow::Error::msg)?;
        let member = &mut party.members[index];
        // Keep learning transitions from replacing an input during these loops.
        let catalogue = self.files.artes()?;
        use resonance_content::action::{Definition, Execution};
        let actions = self.files.catalogue::<Definition>()?;
        for key in catalogue.learned_by(&member.character)? {
            let action = actions.get(&catalogue.entries().get(key)?.action)?;
            if matches!(
                action.execution,
                Execution::Technique { .. } | Execution::Cast { .. } | Execution::Martial(_)
            ) {
                member.training.techniques.insert(key.clone());
            }
        }
        let learned = native_artes(&self.files, learned)?;
        member.training.techniques.extend(learned.iter().cloned());
        let board = &self.session.rules.ex_skills.characters[&member.character];
        member.training.ex_gems = skills.each_ref().map(|slot| {
            slot.as_ref().map_or(0, |key| {
                let tier = board
                    .levels
                    .iter()
                    .position(|row| row.contains(key))
                    .expect("fixture skill missing from EX board");
                tier as u8 + 1
            })
        });
        member.training.ex_skills = skills;
        member.training.compound_ex_skills.clear();
        member.overlimit = 0;
        member.base_stats[0] = 9000;
        member.base_stats[1] = 500;
        member.hp = 9000;
        member.tp = 500;
        let assets = self.capture(&party, formation)?;
        let prepared = assets.prepare_fixture(
            opening_options(&self.files, 1)?,
            |_| Ok(None),
            |actors| {
                for (index, (actor, setup)) in actors.iter_mut().enumerate() {
                    actor.control = if index == 0 { mode } else { Control::Enemy };
                    if index != 0 {
                        // Manual control suppresses choices while preserving authored behavior.
                        setup.recovery_return = None;
                        actor.equipment.max_hp = 30000;
                        actor.hp = 30000;
                        configure(actor);
                    }
                }
                Ok(())
            },
        )?;
        let mut battle = FixtureBattle {
            core: prepared.core,
            hits: 0,
        };
        for index in 1..battle.actors().len() {
            battle.set_fixture_neutral_control(ActorId::from_index(index)?)?;
        }
        source::enter_animated(&mut battle)?;
        battle.place_pair(0., 110.)?;
        Ok(battle)
    }
}

/// The published frame owns requests emitted after contact resolution. Consume
/// them exactly as the ordinary game host does, before the next physics step.
/// Dropping these requests leaves hurt poses stale and changes collision geometry.
struct FixtureBattle {
    core: Battle,
    hits: i32,
}

impl std::ops::Deref for FixtureBattle {
    type Target = Battle;

    fn deref(&self) -> &Battle {
        &self.core
    }
}

impl std::ops::DerefMut for FixtureBattle {
    fn deref_mut(&mut self) -> &mut Battle {
        &mut self.core
    }
}

impl FixtureBattle {
    fn place_pair(&mut self, origin: f32, distance: f32) -> Result<()> {
        self.restore_fixture_placement(ActorId::from_index(0)?, [origin, 0., 0.], Some(90.))?;
        self.restore_fixture_placement(
            ActorId::from_index(1)?,
            [origin + distance, 0., 0.],
            Some(-90.),
        )
    }

    fn step(&mut self, input: BattleInput) -> Result<BattleFrame> {
        step_and_animate(&mut self.core, input, true)
    }

    /// Count contacts independently of the displayed combo. A later successful hit
    /// must not hide a recovery between two otherwise valid cycles.
    fn combo_step(&mut self, technique: Option<TechniqueId>) -> Result<BattleFrame> {
        let input = technique.map(assigned).unwrap_or_default();
        let frame = self.step(input)?;
        self.hits += combo_hits(&frame) as i32;
        assert_eq!(self.actors()[1].reaction.combo_hits, self.hits);
        Ok(frame)
    }
}

fn contacts(frame: &BattleFrame) -> impl Iterator<Item = (ContactSource, HitResult)> + '_ {
    frame.cues.iter().filter_map(|cue| match *cue {
        Cue::Hit {
            actor,
            source,
            result,
            ..
        } if actor.index() == 1 => Some((source, result)),
        _ => None,
    })
}

fn combo_hits(frame: &BattleFrame) -> usize {
    contacts(frame)
        .filter(|(_, hit)| !hit.suppresses_reaction())
        .count()
}

fn buttons(attack: bool, technique: Option<TechniqueId>, guard: bool) -> BattleInput {
    let mut input = ControlInput::neutral(ActorId::from_index(0).unwrap());
    input.attack.pressed = attack;
    input.attack.held = attack;
    input.assigned_arte = technique;
    input.technique.held = technique.is_some();
    input.guard.held = guard;
    BattleInput::from(input)
}

fn cast_after_normals(
    battle: &mut FixtureBattle,
    count: u8,
    spell: TechniqueId,
    hits: &mut Vec<u64>,
) -> Result<u64> {
    let owner = ActorId::from_index(0)?;
    let target = ActorId::from_index(1)?;
    let mut input = buttons(true, None, false);
    let mut normals = 0;
    let mut admission = None;
    let mut after_pose = None;
    for _ in 0..300 {
        let frame = battle.step(input)?;
        input = after_pose.take().unwrap_or_default();
        hits.extend(std::iter::repeat_n(frame.update, combo_hits(&frame)));
        if normals < count
            && frame
                .cues
                .iter()
                .any(|cue| matches!(*cue,Cue::Started{actor,..} if actor==owner))
        {
            normals += 1;
            let next = buttons(normals < count, (normals == count).then_some(spell), false);
            if normals == 1 {
                input = next;
            } else {
                // A chained normal discards input edges on its first pose update.
                after_pose = Some(next);
            }
        }
        // A chain admits the cast one visit before the chant counter is initialized.
        if matches!(frame.actors[owner].activity, Activity::Casting { .. }) {
            admission.get_or_insert(frame.update);
        }
        if battle.casting_remaining(owner).is_some() {
            assert_eq!(normals, count);
            return admission.context("chant counter without an admitted cast");
        }
    }
    bail!(
        "normal chain never reached its buffered spell: admitted {normals}/{count}, owner {:?}, target {:?}",
        battle.activity(owner),
        battle.activity(target)
    )
}

resonance_content::scenarios! {
    "requires current named battle assets; CPU only";
    setup { let fixture = ColdEncounter::load()?; }

    published_spells_cancel_normal_recovery_and_allow_another_normal_chain {
        for (character, spell, mode, full_chain) in [
            (6, 213, Control::Manual, false),
            (6, 221, Control::SemiAuto, true),
            (9, 213, Control::SemiAuto, true),
            (9, 213, Control::Manual, false),
            (9, 213, Control::SemiAuto, false),
            (9, 221, Control::Manual, false),
            (9, 221, Control::SemiAuto, false),
        ] {
            let mut battle = fixture.battle(character, &[spell], mode)?;
            let owner = ActorId::from_index(0)?;
            let count = if full_chain {
                battle.actors()[0].equipment.normal_combo_limit
            } else {
                1
            };
            let tp = battle.actors()[0].tp;
            let spell_id = technique_id(&fixture.files, spell)?;
            let uses = battle.technique_uses(owner, spell_id);
            assert_eq!(uses, Some(0));
            let mut hit_times = Vec::new();
            let mut admissions = Vec::new();
            for cycle in 0..4 {
                let case = format!(
                    "character {character}, spell {spell}, {mode:?}, full chain {full_chain}, cycle {cycle}"
                );
                admissions.push(cast_after_normals(&mut battle, count, spell_id, &mut hit_times)
                    .with_context(|| case.clone())?);
                let total_hits = hit_times.len();
                // Wait for the chant to start before cancelling it via guard.
                let guard = battle.step(buttons(false, None, true))?;
                assert_eq!(battle.activity(owner), Activity::Recovering, "{case}");
                battle.step(BattleInput::default())?;
                let actor = &battle.actors()[0];
                observe!(case;
                    battle.activity(owner) => Activity::Idle;
                    !guard.cues.iter().any(|cue| matches!(cue, Cue::Released { .. }));
                    actor.tp => (tp + total_hits as u16).min(actor.equipment.max_tp);
                    battle.technique_uses(owner, spell_id) => uses;
                    total_hits => usize::from(count) * (cycle + 1), "missed a normal";
                    battle.actors()[1].reaction.combo_hits => total_hits as i32, "received combo dropped";
                );
            }
            if character == 9 && !full_chain {
                // All four kratos-*-mode-* recordings agree. Align at the first
                // normal contact. Only the first three casts occur on the tape.
                let at = |tick: &u64| tick - hit_times[0] + 243;
                observe!(format_args!("Kratos {spell}, {mode:?}");
                    hit_times.iter().map(at).collect::<Vec<_>>() => [243, 274, 304, 334];
                    admissions[..3].iter().map(at).collect::<Vec<_>>() => [253, 283, 313];
                );
            }
            assert!(!battle.is_diagnostic());
        }
    }

    published_demon_fang_picks_up_lloyd_knockdowns {
        let target = ActorId::from_index(1)?;
        // Cornered Twin Tiger Blade and Hunting Beast retain pickup windows
        // of 38 and 29 updates when Lloyd regains control.
        for (arte, expected_window, fang) in [(9, 38, 1), (9, 38, 2), (9, 38, 3), (22, 29, 1)] {
            let mut battle = fixture.battle(1, &[arte, fang], Control::Manual)?;
            battle.place_pair(650., 110.)?;
            let pickup = first_pickup_contact(&fixture, &mut battle, arte, fang, false)?;
            let reaction = &battle.actors()[1].reaction;
            observe!(format_args!("arte {arte}, fang {fang}");
                pickup.window_on_input => expected_window;
                !pickup.hit.suppresses_reaction();
                battle.activity(target) => Activity::Hurt;
                reaction.combo_hits => pickup.before + 1;
                reaction.recoil.kind => resonance_battle::RecoilKind::Normal;
            );
        }
    }

    published_beast_pickup_uses_an_early_demonic_chaos_chain {
        // Retain both tight pickups and their late/open negatives. Demonic Chaos
        // can replace the end of Beast before recovery completes.
        // The two corner contacts at combat ticks 326 and 322 have just
        // two and six updates left respectively on entry to the hit visit.
        for (mode, corner, distance, chain, pickup, window) in [
            (Control::Manual, true, 110., true, true, 2),
            (Control::SemiAuto, true, 170., true, true, 6),
            (Control::Manual, true, 110., false, false, 0),
            (Control::SemiAuto, false, 110., true, false, 0),
        ] {
            let mut battle = fixture.battle(1, &[20, 3], mode)?;
            let origin = if corner { 650. } else { 0. };
            battle.place_pair(origin, distance)?;
            let Pickup { hit, before, window_before_hit, .. } =
                first_pickup_contact(&fixture, &mut battle, 20, 3, chain)?;
            let expected = if pickup {
                Activity::Hurt
            } else {
                Activity::KnockedDown
            };
            observe!(format_args!("{mode:?}, corner={corner}, distance={distance}, chain={chain}");
                window_before_hit => window;
                !hit.suppresses_reaction() => pickup;
                battle.actors()[1].reaction.combo_hits => before + i32::from(pickup);
                battle.activity(ActorId::from_index(1)?) => expected;
            );
        }
    }

    published_late_pickups_preserve_reaction_poses_and_enemy_model_parts {
        let owner = native_key::<resonance_content::characters::Entry>(&fixture.files, 1)?;
        let catalogue = &fixture.session.rules.ex_skills;
        let follow = resonance_content::menu_data::ExEffect::FollowUp;
        let skill = catalogue.characters[&owner]
            .levels
            .iter()
            .flatten()
            .find(|key| catalogue.skills[*key].effects.contains(&follow))
            .context("Lloyd has no declared Follow Up skill")?;
        // Retain reaction poses and Sword Dancer's hidden first-stage parts;
        // stale geometry can manufacture pickups that the original game rejects.
        for (mode, arte, formation, follow_up, corner) in [
            (Control::Manual, 20, 1, false, true),
            (Control::SemiAuto, 20, 1, true, true),
            (Control::SemiAuto, 9, 1, false, false),
            (Control::Manual, 9, 1, true, false),
            (Control::Manual, 9, 87, false, false),
            (Control::Manual, 9, 462, false, false),
        ] {
            let skills = [follow_up.then(|| skill.clone()), None, None, None];
            let mut battle =
                fixture.battle_with_loadout(1, &[arte, 1], mode, formation, skills, |actor| {
                    // The recorded targets flinch on the opening slash. Start with the
                    // Steam Dragon Knight's one hit of armor already spent.
                    actor.reaction.armor.received = actor.reaction.armor.threshold;
                })?;
            assert_eq!(
                battle.actors()[0].has_ex(Ex::FollowUp),
                follow_up
            );
            if corner {
                battle.place_pair(650., 110.)?;
            }
            let pickup = first_pickup_contact(&fixture, &mut battle, arte, 1, false)?;
            let reaction = &battle.actors()[1].reaction;
            observe!(format_args!("{mode:?}, arte={arte}, formation={formation}, follow_up={follow_up}");
                pickup.hit.protection => resonance_battle::HitProtection::Reduced;
                battle.activity(ActorId::from_index(1)?) => Activity::KnockedDown;
                reaction.combo_hits => pickup.before;
                reaction.stagger.window => 0;
            );
        }
    }

    published_lloyd_pickup_loops_preserve_the_combo_and_exhaust_the_window {
        let owner = ActorId::from_index(0)?;
        let target = ActorId::from_index(1)?;
        // Isolate window exhaustion with one route per control mode and arena edge.
        for (arte, mode, side) in [(9, Control::Manual, -1.), (22, Control::SemiAuto, 1.)] {
            let mut battle = fixture.battle_with_recipient(1, &[arte, 1], mode, |actor| {
                actor.reaction.stun.resistance = u8::MAX;
            })?;
            // Placement preserves physical facing. Turn through ordinary
            // input before moving the idle actors to either arena edge.
            battle.step(BattleInput::from(ControlInput {
                stick: [(side * 80.) as i8, 0],
                ..ControlInput::neutral(owner)
            }))?;
            for _ in 0..40 {
                battle.step(BattleInput::default())?;
            }
            battle.restore_fixture_placement(owner, [side * 650., 0., 0.], Some(side * 90.))?;
            battle.restore_fixture_placement(target, [side * 760., 0., 0.], Some(-side * 90.))?;
            let opening = technique_id(&fixture.files, arte)?;
            let fang = technique_id(&fixture.files, 1)?;
            battle.combo_step(Some(opening))?;
            let arcane = battle.prepared_technique(owner, opening).unwrap().action;
            let mut windows = Vec::new();
            let mut exhausted = false;
            for cycle in 0..24 {
                let mut started = 0;
                for _ in 0..240 {
                    let frame = battle.combo_step(None)?;
                    started += starts(&frame, owner, arcane);
                    if battle.activity(owner) == Activity::Idle {
                        break;
                    }
                }
                observe!("queued arcane arte";
                    started => 1, "queued arcane arte did not execute exactly once";
                    battle.activity(owner) => Activity::Idle;
                );
                let hits = battle.hits;
                assert_eq!(
                    battle.activity(target),
                    Activity::KnockedDown,
                    "arte={arte}, {mode:?}, side={side}, cycle={cycle}, hits={hits}, positions={:?}",
                    battle
                        .actors()
                        .iter()
                        .map(|actor| actor.position)
                        .collect::<Vec<_>>()
                );
                assert!(
                    battle.actors()[0].tp >= 4,
                    "TP exhaustion masked window exhaustion"
                );
                windows.push(battle.actors()[1].reaction.stagger.window);
                let before = battle.hits;
                for command in [Some(fang), None, Some(opening)] {
                    battle.combo_step(command)?;
                }
                let mut contact = None;
                for _ in 0..120 {
                    let frame = battle.combo_step(None)?;
                    contact = contacts(&frame).next().map(|(_, hit)| hit);
                    if contact.is_some() {
                        break;
                    }
                }
                let hit = contact.context("Demon Fang missed instead of testing the window")?;
                if hit.suppresses_reaction() {
                    assert!(cycle >= 3, "short established pickup route regressed");
                    assert_eq!(hit.protection, resonance_battle::HitProtection::Reduced);
                    assert_eq!(battle.activity(target), Activity::KnockedDown);
                    assert_eq!(battle.actors()[1].reaction.stagger.window, 0);
                    assert_eq!(battle.hits, before);
                    exhausted = true;
                    break;
                }
                assert_eq!(battle.activity(target), Activity::Hurt);
                assert_eq!(battle.hits, before + 1);
            }
            assert!(exhausted, "route never reached its pickup limit");
            assert!(windows.windows(2).all(|pair| pair[1] < pair[0]));
            // The long Twin Tiger Blade recording reaches idle at combat
            // ticks 324, 453, 582 and 711. The fourth pickup must fail.
            if arte == 9 {
                assert_eq!(windows, [38, 36, 33, 0]);
            }
            let hits = battle.hits;
            eprintln!(
                "pickup limit: arte={arte}, {mode:?}, side={side}, hits={hits}, idle windows={windows:?}"
            );
            assert!(!battle.is_diagnostic());
        }
    }
}

fn assigned(technique: TechniqueId) -> BattleInput {
    BattleInput::from(ControlInput {
        assigned_arte: Some(technique),
        ..ControlInput::neutral(ActorId::from_index(0).unwrap())
    })
}

fn starts(frame: &BattleFrame, owner: ActorId, action: ActionKey) -> usize {
    frame.cues.iter().filter(|cue| matches!(cue,
        Cue::Started { actor, definition: Some(key), .. } if *actor == owner && *key == action
    )).count()
}

struct Pickup {
    hit: HitResult,
    before: i32,
    window_on_input: u8,
    window_before_hit: u8,
}

fn first_pickup_contact(
    fixture: &ColdEncounter,
    battle: &mut FixtureBattle,
    arte: u16,
    fang: u16,
    chain: bool,
) -> Result<Pickup> {
    let owner = ActorId::from_index(0)?;
    let target = ActorId::from_index(1)?;
    let opening_id = technique_id(&fixture.files, arte)?;
    let follow_id = technique_id(&fixture.files, fang)?;
    let opening = battle.prepared_technique(owner, opening_id).unwrap().action;
    let follow = battle.prepared_technique(owner, follow_id).unwrap().action;
    let mut frame = battle.combo_step(Some(opening_id))?;
    for _ in 0..240 {
        if starts(&frame, owner, opening) > 0 {
            break;
        }
        frame = battle.combo_step(None)?;
    }
    assert!(
        starts(&frame, owner, opening) > 0,
        "arte {arte} did not start"
    );
    if !chain {
        for _ in 0..240 {
            battle.combo_step(None)?;
            if battle.activity(owner) == Activity::Idle {
                break;
            }
        }
        assert_eq!(battle.activity(owner), Activity::Idle);
        assert_eq!(battle.activity(target), Activity::KnockedDown);
    }
    let window_on_input = battle.actors()[1].reaction.stagger.window;
    let mut frame = battle.combo_step(Some(follow_id))?;
    let mut follow_started = false;
    for _ in 0..240 {
        follow_started |= starts(&frame, owner, follow) > 0;
        if chain {
            assert_ne!(
                battle.activity(owner),
                Activity::Idle,
                "chained arte fell through idle"
            );
        }
        let before = battle.activity(target);
        let before_hits = battle.hits;
        let window_before_hit = battle.actors()[1].reaction.stagger.window;
        frame = battle.combo_step(None)?;
        if let Some((_, hit)) =
            contacts(&frame).find(|(source, _)| matches!(source, ContactSource::Projectile(_)))
        {
            let expected = match arte {
                20 => 2,
                22 => 3,
                _ => 4,
            };
            observe!(format_args!("pickup {arte} -> {fang}, chained={chain}");
                follow_started, "projectile did not belong to the admitted follow-up";
                before => Activity::KnockedDown, "ordinary hit mistaken for a pickup";
                before_hits => expected;
                !battle.is_diagnostic();
            );
            return Ok(Pickup {
                hit,
                before: before_hits,
                window_on_input,
                window_before_hit,
            });
        }
    }
    bail!("follow-up projectile never contacted its recipient")
}
