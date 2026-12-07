use super::*;
use resonance_battle::{ActionId, BattleFrame, ContactSource, Cue, ProjectileId};
use std::collections::BTreeSet;

/// Follow the released action, independently of interruptions to the caster.
/// A frame can both launch and land a projectile, so consume cues in order.
#[derive(Default)]
pub(super) struct Volley {
    pub parent: Option<ActionId>,
    pub release: Option<ActionId>,
    pub released_at: Option<u32>,
    pub shots: Vec<u32>,
    pub completed: Option<u32>,
    pub hits: usize,
    damaging_hit: bool,
    projectiles: BTreeSet<ProjectileId>,
}

impl Volley {
    pub fn record(&mut self, frame: BattleFrame, owner: ActorId, tick: u32, require_parent: bool) {
        for cue in frame.cues {
            match cue {
                Cue::Started { actor, action, .. } if actor == owner && self.parent.is_none() => {
                    self.parent = Some(action);
                }
                Cue::Released {
                    actor,
                    action,
                    parent,
                    ..
                } if actor == owner && (!require_parent || parent.is_some()) => {
                    assert!(
                        self.release.replace(action).is_none(),
                        "{owner:?} cast released twice"
                    );
                    self.released_at = Some(tick);
                }
                Cue::ProjectileStarted {
                    projectile, action, ..
                } if Some(action) == self.release => {
                    self.shots.push(tick - self.released_at.unwrap());
                    self.projectiles.insert(projectile);
                }
                Cue::Hit {
                    source: ContactSource::Projectile(id),
                    result,
                    ..
                } if self.projectiles.contains(&id) => {
                    self.hits += 1;
                    self.damaging_hit |= result.hp_change < 0;
                }
                Cue::Completed { action } if Some(action) == self.release => {
                    self.completed = Some(tick - self.released_at.unwrap());
                }
                _ => {}
            }
        }
    }

    fn damaging_triple(&self) -> bool {
        self.projectiles.len() == 3 && self.damaging_hit
    }
}

#[test]
#[ignore = "requires current party, encounter and audio publications; CPU only"]
fn prepared_genis_cast_pays_once_and_releases_a_damaging_volley() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(&[1, 3, 2])?;
    party.settings.battle_controls = [1, 1, 1, 0];
    let (_, prepared) = fixture.prepare(&party)?;
    let owner = prepared.results.actors[1].0;
    let mut battle = prepared.core;
    enter_battle(&mut battle)?;
    let fire_ball = technique_id(&fixture.files, 66)?;
    let action = battle.record_technique_acquisition(owner, fire_ball)?;
    let target = battle.target(owner).context("Fire Ball has no target")?;
    let cost = battle
        .technique_tp_cost(owner, action)
        .context("missing prepared spell cost")?;
    let tp = battle.actors()[owner].tp;
    let uses = battle.technique_uses(owner, fire_ball).unwrap_or(0);
    let mut volley = Volley::default();
    let mut input = request(owner, action, target);
    for tick in 0..600 {
        volley.record(battle.step(std::mem::take(&mut input))?, owner, tick, true);
        if volley.damaging_triple() {
            break;
        }
    }
    observe!("Fire Ball release";
        volley.damaging_triple(), "prepared Fire Ball did not release its damaging volley";
        u32::from(battle.actors()[owner].tp) => u32::from(tp) - cost;
        battle.technique_uses(owner, fire_ball) => Some(uses + 1);
    );
    Ok(())
}
