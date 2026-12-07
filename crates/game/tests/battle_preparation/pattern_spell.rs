//! Exercise cooked Ray through ordinary casting and the independent release lifecycle.
#![cfg(feature = "test-support")]
use super::fire_ball::Volley;
use super::*;

#[derive(Debug, PartialEq)]
struct Trace {
    shots: Vec<u32>,
    completed: Option<u32>,
    hits: usize,
    random_state: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Cast {
    Normal,
    CancelBeforeRelease,
    CancelThenDodge,
}

fn run(plan: Cast) -> Result<Trace> {
    use Cast::*;
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(&[4, 1])?;
    party.settings.battle_controls = [1; 4];
    let index = formation_index(&party, 0)?;
    // Learn First Aid up front so the first cast cannot turn into a free learning cast.
    party
        .raise_level(&fixture.session, index, 1, None, || 0)
        .map_err(anyhow::Error::msg)?;
    party.members[index].base_stats[1] = 999;
    party.members[index].tp = 999;
    let (assets, prepared) = fixture.prepare(&party)?;
    let owner = prepared.results.actors[0].0;
    let mut battle = prepared.core;
    battle.suppress_automatic_decisions();
    enter_battle(&mut battle)?;
    for index in 0..battle.actors().len() {
        let id = ActorId::from_index(index)?;
        let row = &battle.actors()[index];
        let (tp, max_tp) = (row.tp, row.equipment.max_tp);
        battle.set_actor_vitals(id, 1_000_000, 1_000_000, tp, max_tp)?;
    }
    let action = battle.record_technique_acquisition(owner, technique_id(&fixture.files, 114)?)?;
    let target = battle.target(owner).context("Ray target missing")?;
    let cost = battle
        .technique_tp_cost(owner, action)
        .context("Ray cost missing")?;
    let initial_tp = battle.actors()[owner].tp;
    let mut volley = Volley::default();
    let mut input = request(owner, action, target);
    for tick in 0..1800 {
        if plan == CancelThenDodge && volley.released_at.is_some_and(|at| tick == at + 70) {
            // Ray can hit any enemy in its fixed pattern, not only the selected target.
            for id in battle.actor_ids().collect::<Vec<_>>() {
                if battle.actors()[id].side == Side::Enemy {
                    battle.restore_fixture_placement(id, [10000., 0., 10000.], None)?;
                }
            }
        }
        if (plan == CancelBeforeRelease && tick == 1)
            || (plan == CancelThenDodge && volley.released_at.is_some_and(|at| tick == at + 1))
        {
            input.interrupt.extend(volley.parent);
        }
        volley.record(battle.step(std::mem::take(&mut input))?, owner, tick, false);
        let paid = if volley.release.is_some() { cost } else { 0 };
        assert_eq!(
            u32::from(battle.actors()[owner].tp),
            u32::from(initial_tp) - paid
        );
        if volley.completed.is_some() || (plan == CancelBeforeRelease && tick == 30) {
            break;
        }
    }
    let Volley {
        parent,
        release,
        shots,
        completed,
        hits,
        ..
    } = volley;
    if plan == CancelBeforeRelease {
        assert!(parent.is_some() && release.is_none() && shots.is_empty());
    } else {
        assert_eq!(shots, [123, 131, 139, 147, 155, 163, 171, 179, 187]);
        assert_eq!(completed, Some(293));
        assert_eq!(battle.action_age(release.unwrap()), None);
        if plan == CancelThenDodge {
            assert_eq!(hits, 0);
        } else {
            assert!(hits > 0);
        }
    }
    assert!(!battle.is_diagnostic() && !assets.files.diagnostics().has_errors());
    Ok(Trace {
        shots,
        completed,
        hits,
        random_state: battle.random_state(),
    })
}

#[test]
#[ignore = "requires a full current cook at RESONANCE_TEST_ASSETS; CPU only"]
fn prepared_ray_pays_at_release_keeps_pattern_after_cancellation_and_repeats_rng() -> Result<()> {
    run(Cast::CancelBeforeRelease)?;
    let normal = run(Cast::Normal)?;
    assert_eq!(normal, run(Cast::Normal)?);
    let detached = run(Cast::CancelThenDodge)?;
    assert_eq!(detached.shots, normal.shots);
    assert_eq!(detached.completed, normal.completed);
    Ok(())
}
