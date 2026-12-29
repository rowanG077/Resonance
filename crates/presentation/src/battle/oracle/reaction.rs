//! Compare independently witnessed contact stuns without equating random draws.
//!
//! Ordinary hurt poses and a pinned delayed vertical recoil are checked per run.
//! Horizontal movement, heading, knockdown and the selected owner's pose remain
//! exact comparisons; an unqualified trace gets no exemption.
use super::{Trace, exactly_one};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::battle_action::{ActionHit, EnemyEvent, EnemyExecution};
use resonance_content::battle_scene::{Scene, SpellRecipe};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const STUN_BANK: &str = "2c72d54fcdf809b93f10d0c9213790710b4f0144a4f55253ebab415f4e69a48b";
const STUN_CLIP: u64 = 21;
const STUN_TICKS: usize = 180;

#[derive(Default)]
pub(super) struct QualifiedReactions {
    stun_member: Option<u64>,
    landing_member: Option<u64>,
    poses: BTreeSet<(usize, u64)>,
    heights: BTreeSet<(usize, u64)>,
    declarations: [BTreeSet<(u64, u64, u64)>; 2],
    landings: [BTreeSet<(u64, u64, u64)>; 2],
}

impl QualifiedReactions {
    pub(super) fn permits(&self, frame: usize, actor: u64) -> bool {
        self.poses.contains(&(frame, actor))
    }

    pub(super) fn permits_height(&self, frame: usize, actor: u64) -> bool {
        self.heights.contains(&(frame, actor))
    }

    /// Conditional feedback is removed only after its complete own lifetime was checked.
    pub(super) fn retain_event(&self, side: usize, event: &Value) -> bool {
        if event["bank"] != STUN_BANK {
            return true;
        }
        let Some(key) = event["owner"]
            .as_u64()
            .zip(event["clock"].as_u64())
            .zip(event["presentation_clock"].as_u64())
            .map(|((owner, clock), presentation)| (owner, clock, presentation))
        else {
            return true;
        };
        let stun = event["kind"] == "declaration_started"
            && event["member"].as_u64() == self.stun_member
            && self.declarations[side].contains(&key);
        let landing = self.landings[side].contains(&key)
            && (event["kind"] == "program_started" && event["program"] == 17
                || event["kind"] == "declaration_started"
                    && event["member"].as_u64() == self.landing_member);
        !(stun || landing)
    }
}

#[derive(Clone, Copy)]
struct Rule {
    hurt_clip: u64,
    ordinary: bool,
    hitstun: usize,
    vertical: Option<Vertical>,
}

#[derive(Clone, Copy)]
struct Vertical {
    delay: usize,
    impulse: f64,
    projectile: u64,
    hitstun: usize,
}

// Use the selected action's pinned authoring. Requiring a shared ordinary
// reaction across all its hit rules avoids guessing which scene table row a
// callback used. Mixed reactions can qualify only bound stun feedback when all
// body poses and motion remain identical. Zero-stun tables stay strict.
fn authored_rule(source: &Trace, native: &Trace) -> Result<Option<Rule>> {
    if source.setup["catalogue"].is_null() {
        return Ok(None);
    }
    ensure!(
        source.setup["catalogue"] == native.setup["catalogue"],
        "reaction catalogue differs"
    );
    let row: usize = source
        .case
        .rsplit(':')
        .next()
        .context("missing action row")?
        .parse()?;
    let expected_scene = if source.case.starts_with("party:") {
        let definition = super::content_evidence::technique(source, u16::try_from(row)?)?;
        if definition["capabilities"]["spell"] != true
            || source.setup["input"]["selection_arte"].as_u64() != Some(row as u64)
        {
            return Ok(None);
        }
        None
    } else if source.case.starts_with("enemy:") {
        let enemy = super::content_evidence::selected_enemy(source)?;
        if let Some(track) = enemy.track(row)? {
            return Ok(attack_rule(track));
        }
        let Some(scene) = enemy.spell_scene(row) else {
            return Ok(None);
        };
        Some(scene.clone())
    } else {
        return Ok(None);
    };
    let Some(scene) =
        super::content_evidence::registered_spell(source, native, expected_scene.as_ref())?
    else {
        return Ok(None);
    };
    scene_rule(source, native, &scene)
}

fn scene_rule<W>(source: &Trace, native: &Trace, scene: &Scene<W>) -> Result<Option<Rule>> {
    // Repeated strikes can share a hit. Different variants with the same lifetime
    // must remain separate so vertical_rule cannot guess the recoil.
    let contacts: BTreeSet<_> = match &scene.spell_recipe {
        Some(SpellRecipe::FixedPattern(pattern)) => pattern
            .contacts
            .iter()
            .map(|contact| (usize::from(contact.projectile), contact.hit_variant))
            .collect(),
        Some(SpellRecipe::Summon(summon)) => summon
            .contacts
            .iter()
            .map(|contact| (usize::from(contact.projectile), contact.hit_variant))
            .collect(),
        None => return Ok(None),
    };
    let mut projectiles = Vec::new();
    for (index, variant) in contacts {
        let Some(row) = scene.projectiles.get(index) else {
            return Ok(None);
        };
        if row.projectile.bindings.unsupported_reason.is_some() {
            return Ok(None);
        }
        let Ok(hit) = row.hit(variant.map(usize::from)) else {
            return Ok(None);
        };
        projectiles.push((row.projectile.lifetime, hit));
    }
    let vertical = vertical_rule(source, native, &projectiles)?;
    Ok(hit_rule(
        projectiles.into_iter().map(|(_, hit)| hit),
        vertical,
    ))
}

fn attack_rule(track: &EnemyExecution) -> Option<Rule> {
    // A second source of contacts would make attribution to the attack's own rules ambiguous.
    if let EnemyExecution::Physical { physical, .. } = track
        && (!physical.callback_hits.is_empty()
            || !physical.shockwaves.is_empty()
            || physical.contact_burst.is_some())
    {
        return None;
    }
    let mut hits = Vec::new();
    for (_, event) in track.events() {
        match event {
            EnemyEvent::Contact(contact) | EnemyEvent::ContinueContact(contact) => {
                hits.push(&contact.hit)
            }
            EnemyEvent::Projectile {
                hit, definition, ..
            } if definition.bindings.unsupported_reason.is_none() => hits.push(hit),
            EnemyEvent::AuthoredCallback { event, .. }
                if matches!(
                    event.as_ref(),
                    resonance_content::battle_normal::Event::EmitProjectile { .. }
                ) =>
            {
                return None;
            }
            EnemyEvent::Projectile { .. }
            | EnemyEvent::GroundProjectiles { .. }
            | EnemyEvent::ReleaseSpell { .. } => return None,
            _ => {}
        }
    }
    hit_rule(hits.into_iter(), None)
}

fn hit_rule<'a>(
    hits: impl Iterator<Item = &'a ActionHit>,
    vertical: Option<Vertical>,
) -> Option<Rule> {
    let mut hits = hits.peekable();
    let alternate = hits.peek()?.alternate_motion;
    let mut ordinary = true;
    let mut hitstun = u8::MAX;
    for hit in hits {
        if !(1..100).contains(&hit.stun_chance) || hit.suppress_reaction || hit.hitstun == 0 {
            return None;
        }
        ordinary &= !hit.launch && !hit.knock_down && hit.alternate_motion == alternate;
        hitstun = hitstun.min(hit.hitstun);
    }
    Some(Rule {
        hurt_clip: if alternate { 4 } else { 3 },
        ordinary,
        hitstun: usize::from(hitstun),
        vertical,
    })
}

/// Bind enemy reaction roles to its formation, captured package and cooked body.
/// Missing clips use the same ordinary-hurt fallback as model preparation.
fn recipient_rule(
    source: &Trace,
    native: &Trace,
    target: u64,
    mut rule: Rule,
) -> Result<Option<Rule>> {
    if source.setup["party"][target as usize] == 1
        && source.setup["actors"].as_array().is_some_and(|actors| {
            actors
                .iter()
                .any(|actor| actor["actor"] == target && actor["side"] == 0)
        })
    {
        return Ok(Some(rule));
    }
    let Some(proof) = source.setup.get("reaction_recipients") else {
        return Ok(None);
    };
    ensure!(
        native.setup.get("reaction_recipients") == Some(proof),
        "reaction recipient proof differs"
    );
    let Some(binding) = proof["actors"]
        .as_array()
        .and_then(|actors| actors.iter().find(|actor| actor["actor"] == target))
    else {
        return Ok(None);
    };
    let formation_evidence = super::content_evidence::Evidence::parse(&proof["formation"])?;
    ensure!(
        source.setup["detached_contacts"]["source"]["sha256"]
            == formation_evidence.source_digest()?,
        "reaction formation source differs"
    );
    let formation = formation_evidence.formation(u16::try_from(
        source.setup["formation"]
            .as_u64()
            .context("missing reaction formation")?,
    )?)?;
    let slots = formation.slots()?;
    let source_slot = source.setup["source_actor_map"]
        .as_array()
        .and_then(|actors| actors.iter().find(|actor| actor["actor"] == target))
        .and_then(|actor| actor["source_slot"].as_u64())
        .context("missing reaction recipient source slot")?;
    let enemies: Vec<_> = source.setup["initial_battle"]["actors"]
        .as_array()
        .context("missing initial reaction actors")?
        .iter()
        .filter(|actor| actor["side"] == 1)
        .collect();
    let Some(index) = enemies
        .iter()
        .position(|actor| actor["slot"].as_u64() == Some(source_slot))
    else {
        return Ok(None);
    };
    let Some(&(resource, spawn)) = slots.actors.get(index) else {
        return Ok(None);
    };
    let bindings: resonance_content::resources::NativeBindings<
        resonance_content::battle_enemy::document::Entry,
    > = formation_evidence.json(resonance_content::battle_enemy::document::MAPPINGS)?;
    let original_enemy = u32::try_from(
        binding["enemy"]
            .as_u64()
            .context("missing recipient enemy")?,
    )?;
    ensure!(
        slots.actors.len() == enemies.len()
            && enemies[index]["kind"] == resource
            && &spawn.enemy == bindings.target(original_enemy)?,
        "reaction recipient differs from observed formation"
    );
    let evidence = super::content_evidence::Evidence::parse(&binding["content"])?;
    let enemy = u16::try_from(original_enemy).context("invalid reaction enemy ID")?;
    let (definition, preview) = evidence.enemy(enemy)?;
    let package_digest = evidence.source_digest()?;
    ensure!(
        source.setup["detached_contacts"]["enemy_packages"]
            .as_array()
            .is_some_and(|packages| packages.iter().any(|package| {
                package["enemy"] == enemy && package["package"]["sha256"] == package_digest
            })),
        "reaction recipient package differs"
    );
    let profile = &definition.rules.profile;
    if !profile.immunities.is_empty()
        || !profile.intrinsic_conditions.is_empty()
        || profile.stun_resistance != 0
        || profile.traits.body_motion_disabled
        || profile.traits.suppress_hurt_motion
        || profile.traits.flying
        || profile.traits.fixed_height
    {
        return Ok(None);
    }
    // Evidence::enemy rejects populated clips declared as null motions.
    let clips = &preview.parts[0].scene.clips;
    let has_clip = |id: u64| clips.iter().any(|clip| u64::from(clip.resource_slot) == id);
    if !has_clip(STUN_CLIP) || !has_clip(3) {
        return Ok(None);
    }
    if !has_clip(rule.hurt_clip) {
        rule.hurt_clip = 3;
    }
    Ok(Some(rule))
}

fn vertical_rule(
    source: &Trace,
    native: &Trace,
    projectiles: &[(Option<u32>, &ActionHit)],
) -> Result<Option<Vertical>> {
    let Some(pin) = source.setup.get("reaction_recoil") else {
        return Ok(None);
    };
    ensure!(
        native.setup.get("reaction_recoil") == Some(pin),
        "reaction recoil pin differs"
    );
    let evidence = super::content_evidence::Evidence::parse(pin)?;
    let recoil = evidence.recoil()?;
    ensure!(
        source.setup["stored_scenes"]["module"]["sha256"] == evidence.source_digest()?,
        "reaction recoil module differs"
    );
    let hits = contacts(source);
    let Some(projectile) = hits.first().and_then(|hit| hit["projectile"].as_u64()) else {
        return Ok(None);
    };
    if hits
        .iter()
        .any(|hit| hit["projectile"] != projectile || hit["target"] != hits[0]["target"])
    {
        return Ok(None);
    }
    let samples = |trace: &Trace| -> Vec<usize> {
        trace
            .frames
            .iter()
            .enumerate()
            .filter(|(_, frame)| {
                frame["projectiles"]
                    .as_array()
                    .is_some_and(|entries| entries.iter().any(|entry| entry["id"] == projectile))
            })
            .map(|(index, _)| index)
            .collect()
    };
    let life = samples(source);
    if life.is_empty()
        || life != samples(native)
        || life.len() != life[life.len() - 1] - life[0] + 1
        || life[life.len() - 1] + 1 >= source.frames.len()
    {
        return Ok(None);
    }
    // A complete, uniquely matching projectile lifetime binds the actual hit
    // table row; short detached volumes must not borrow another row's impulse.
    let Some((_, hit)) = exactly_one(
        projectiles
            .iter()
            .filter(|(lifetime, _)| lifetime.map(u64::from) == Some(life.len() as u64 - 1)),
    ) else {
        return Ok(None);
    };
    let Some(&[horizontal, impulse]) = recoil.impulses.get(usize::from(hit.recoil)) else {
        return Ok(None);
    };
    if hit.recoil_delay == 0 || horizontal != 0. || !impulse.is_finite() || impulse <= 0. {
        return Ok(None);
    }
    Ok(Some(Vertical {
        delay: usize::from(hit.recoil_delay),
        impulse: f64::from(impulse),
        projectile,
        hitstun: usize::from(hit.hitstun),
    }))
}

fn actor(frame: &Value, id: u64) -> Option<&Value> {
    frame["actors"]
        .as_array()?
        .iter()
        .find(|actor| actor["actor"] == id)
}

fn clip(frame: &Value, id: u64) -> Option<u64> {
    frame["models"]
        .as_array()?
        .iter()
        .find(|model| model["actor"] == id)?["clip"]
        .as_u64()
}

fn height(frame: &Value, id: u64) -> Option<f64> {
    actor(frame, id)?["position"][1].as_f64()
}

fn contacts(trace: &Trace) -> Vec<&Value> {
    let mut hits: Vec<_> = trace
        .events
        .iter()
        .filter(|event| event["kind"] == "hit")
        .collect();
    hits.sort_by_key(|hit| {
        (
            hit["presentation_clock"].as_u64(),
            hit["target"].as_u64(),
            hit["projectile"].as_u64(),
        )
    });
    hits
}

fn at(trace: &Trace, event: &Value) -> Option<usize> {
    let presentation = event["presentation_clock"].as_u64()?;
    let combat = event["clock"].as_u64()?;
    let first = trace.frames.first()?;
    trace.frames.iter().position(|frame| {
        frame["presentation_tick"]
            .as_u64()
            .zip(first["presentation_tick"].as_u64())
            .and_then(|(now, start)| now.checked_sub(start))
            == Some(presentation)
            && frame["combat_tick"]
                .as_u64()
                .zip(first["combat_tick"].as_u64())
                .and_then(|(now, start)| now.checked_sub(start))
                == Some(combat)
    })
}

#[derive(Debug)]
struct Stun {
    hit: usize,
    end: usize,
    pose_start: usize,
    declaration: (u64, u64, u64),
}

fn witnessed_stuns(trace: &Trace, target: u64, native: bool) -> Result<Vec<Stun>> {
    let stun_member = super::content_evidence::template_member(trace, STUN_BANK, 19)?;
    let hits: Vec<_> = contacts(trace)
        .into_iter()
        .filter(|hit| hit["target"] == target)
        .collect();
    let hit_frames: Vec<_> = hits
        .iter()
        .map(|hit| at(trace, hit).context("stun contact lacks observed clock"))
        .collect::<Result<_>>()?;
    let mut particles: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (index, frame) in trace.frames.iter().enumerate() {
        for particle in frame["particles"]
            .as_array()
            .context("missing reaction particles")?
        {
            if particle["owner"] == target
                && particle["bank"] == STUN_BANK
                && particle["member"] == stun_member
                && particle["initialized"] == true
            {
                let id = particle["id"]
                    .as_u64()
                    .context("missing stun particle identity")?;
                let life = particles.entry(id).or_default();
                ensure!(
                    particle["age"].as_u64() == Some(life.len() as u64 + 1),
                    "stun particle age differs"
                );
                life.push(index);
            }
        }
    }
    let mut stuns = Vec::new();
    for life in particles.values() {
        let first = life[0];
        let last = *life.last().unwrap();
        ensure!(
            first > 0 && life.len() == last - first + 1,
            "stun particle lifetime is discontinuous"
        );
        let (hit_index, &hit) = exactly_one(
            hit_frames
                .iter()
                .enumerate()
                .filter(|(_, frame)| **frame + 1 == first),
        )
        .context("stun effect has no unique attributed contact")?;
        let event = hits[hit_index];
        ensure!(
            event["guard"].is_null()
                && event["protection"].is_null()
                && actor(&trace.frames[hit], target)
                    .and_then(|actor| actor["hp"].as_u64())
                    .is_some_and(|hp| hp > 0),
            "stun contact is guarded, protected or defeated"
        );
        let next = hit_frames
            .iter()
            .copied()
            .find(|&frame| frame > hit)
            .unwrap_or(trace.frames.len());
        let mut ticks = 0;
        let mut end = trace.frames.len();
        let mut pose_start = None;
        for index in first..next {
            if height(&trace.frames[index - 1], target).context("missing stun height")? <= 0. {
                pose_start.get_or_insert(index);
                ticks += 1;
            }
            if ticks == STUN_TICKS {
                end = index;
                break;
            }
        }
        end = end.min(next);
        ensure!(
            last + 1 == end,
            "stun effect retirement differs from contact interruption or 180 grounded updates"
        );
        let pose_start = pose_start.unwrap_or(end);
        // The retirement update preserves the last requested pose. A contact
        // instead interrupts it in that same update.
        let pose_end = if end < next {
            (end + 1).min(trace.frames.len())
        } else {
            end
        };
        for frame in pose_start..pose_end {
            ensure!(
                clip(&trace.frames[frame], target) == Some(STUN_CLIP),
                "stun recipient pose differs at frame {frame}"
            );
        }
        let declaration = exactly_one(trace.events.iter().filter(|declaration| {
            declaration["kind"] == "declaration_started"
                && declaration["owner"] == target
                && declaration["bank"] == STUN_BANK
                && declaration["member"] == stun_member
                && at(trace, declaration) == Some(first)
        }))
        .context("stun effect lacks unique bound declaration")?;
        stuns.push(Stun {
            hit,
            end: pose_end,
            pose_start,
            declaration: (
                target,
                declaration["clock"].as_u64().unwrap(),
                declaration["presentation_clock"].as_u64().unwrap(),
            ),
        });
    }
    if native {
        let outcomes = trace.setup["contact_stun"]
            .as_array()
            .context("native stun outcomes missing")?;
        for (hit, frame) in hits.iter().zip(&hit_frames) {
            let outcome =
                exactly_one(outcomes.iter().filter(|outcome| {
                    outcome["target"] == target && outcome["clock"] == hit["clock"]
                }))
                .context("native stun outcome lacks unique contact")?;
            ensure!(
                outcome["stunned"].as_bool() == Some(stuns.iter().any(|stun| stun.hit == *frame)),
                "native stun cue and visible lifetime disagree"
            );
        }
    }
    Ok(stuns)
}

pub(super) fn validate(source: &Trace, native: &Trace) -> Result<QualifiedReactions> {
    let Some(rule) = authored_rule(source, native)? else {
        return Ok(QualifiedReactions::default());
    };
    qualify(source, native, rule)
}

fn qualify(source: &Trace, native: &Trace, rule: Rule) -> Result<QualifiedReactions> {
    let mut result = QualifiedReactions::default();
    if !source.setup["random_inputs"].is_null()
        || !native.setup["random_inputs"].is_null()
        || source.frames.len() != native.frames.len()
        || source.frames.is_empty()
        || source.setup["common_effect_bank"] != STUN_BANK
        || native.setup["common_effect_bank"] != STUN_BANK
        || source.setup["recipient_input"]
            .get("mode")
            .is_some_and(|mode| mode != "none")
        || source.setup["recipient_input"] != native.setup["recipient_input"]
    {
        return Ok(result);
    }
    let stun_member = super::content_evidence::template_member(source, STUN_BANK, 19)?;
    let landing_member = super::content_evidence::template_member(source, STUN_BANK, 25)?;
    ensure!(
        super::content_evidence::template_member(native, STUN_BANK, 19)? == stun_member
            && super::content_evidence::template_member(native, STUN_BANK, 25)? == landing_member,
        "reaction template bindings differ"
    );
    result.stun_member = Some(stun_member);
    result.landing_member = Some(landing_member);
    let hits = [contacts(source), contacts(native)];
    if !(hits[0].len() == hits[1].len()
        && hits[0].iter().zip(&hits[1]).all(|(a, b)| {
            [
                "owner",
                "target",
                "action",
                "projectile",
                "clock",
                "presentation_clock",
                "protection",
                "guard",
            ]
            .iter()
            .all(|key| a[key] == b[key])
        }))
    {
        return Ok(result);
    }
    if hits[0]
        .iter()
        .any(|hit| hit["owner"] != source.setup["owner"])
    {
        return Ok(result);
    }
    // A neutral recipient must have a known reaction model and ordinary stun
    // duration. A visible clip alone does not establish either property.
    let Some(initial) = source.setup["actors"].as_array() else {
        return Ok(result);
    };
    for target in hits[0]
        .iter()
        .filter_map(|hit| hit["target"].as_u64())
        .collect::<BTreeSet<_>>()
    {
        if source.setup["owner"] == target
            || !initial.iter().any(|actor| {
                actor["actor"] == target
                    && actor["conditions"].as_array().is_some_and(Vec::is_empty)
                    && actor["time_stop"].as_u64().unwrap_or(0) == 0
                    && actor["overlimit_remaining"].as_u64().unwrap_or(0) == 0
            })
        {
            continue;
        }
        let Some(rule) = recipient_rule(source, native, target, rule)? else {
            continue;
        };
        let roots_match = source.frames.iter().zip(&native.frames).all(|(a, b)| {
            actor(a, target)
                .zip(actor(b, target))
                .is_some_and(|(a, b)| {
                    a["position"]
                        .as_array()
                        .zip(b["position"].as_array())
                        .is_some_and(|(a, b)| {
                            a.len() == 3
                                && b.len() == 3
                                && a.iter().zip(b).all(|(a, b)| {
                                    a.as_f64()
                                        .zip(b.as_f64())
                                        .is_some_and(|(a, b)| (a - b).abs() <= 0.001)
                                })
                        })
                })
        });
        if !roots_match && rule.vertical.is_none() {
            continue;
        }
        if [source, native].iter().any(|trace| {
            trace.frames[0]["particles"]
                .as_array()
                .is_some_and(|particles| {
                    particles.iter().any(|particle| {
                        particle["owner"] == target
                            && particle["bank"] == STUN_BANK
                            && particle["member"] == stun_member
                    })
                })
        }) {
            // A carried ready-state stun needs its earlier contact history.
            continue;
        }
        // Time-stop and recipient directional input need their own clock proof.
        if [source, native].iter().any(|trace| {
            trace.frames.windows(2).any(|frames| {
                ["combat_tick", "presentation_tick"].iter().any(|key| {
                    frames[1][key]
                        .as_u64()
                        .zip(frames[0][key].as_u64())
                        .is_none_or(|(b, a)| b != a + 1)
                })
            })
        }) {
            continue;
        }
        let stuns = [
            witnessed_stuns(source, target, false)?,
            witnessed_stuns(native, target, true)?,
        ];
        if !rule.ordinary {
            // A later launch or knockdown in the same action must not invalidate
            // an earlier interrupted stun's feedback. This branch changes no
            // pose or position assertion: every recipient pose must already match.
            if roots_match
                && source
                    .frames
                    .iter()
                    .zip(&native.frames)
                    .all(|(a, b)| clip(a, target).is_some_and(|a| clip(b, target) == Some(a)))
            {
                for (side, stuns) in stuns.iter().enumerate() {
                    result.declarations[side].extend(stuns.iter().map(|stun| stun.declaration));
                }
            }
            continue;
        }
        if !roots_match {
            if !vertical_motion(source, native, target, rule, &stuns)? {
                continue;
            }
            for (side, trace) in [source, native].iter().enumerate() {
                result.landings[side].insert(landing_feedback(trace, target)?);
            }
            for (index, (a, b)) in source.frames.iter().zip(&native.frames).enumerate() {
                if height(a, target) != height(b, target) {
                    result.heights.insert((index, target));
                }
                if clip(a, target) != clip(b, target) {
                    result.poses.insert((index, target));
                }
            }
        }
        let traces = [source, native];
        for side in 0..2 {
            for stun in &stuns[side] {
                // Only retire conditional feedback when every differing pose in
                // this entire stun is justified. Partial masks must not hide a
                // later unsupported recovery or airborne phase.
                let mut poses = Vec::new();
                let qualified = (stun.hit + 1..stun.end).all(|index| {
                    let a = clip(&traces[side].frames[index], target);
                    let b = clip(&traces[1 - side].frames[index], target);
                    if a == b {
                        return true;
                    }
                    let ordinary_hit = hits[1 - side]
                        .iter()
                        .filter(|hit| hit["target"] == target)
                        .filter_map(|hit| at(traces[1 - side], hit))
                        .filter(|&hit| hit < index)
                        .max();
                    if a != Some(STUN_CLIP)
                        || index < stun.pose_start
                        || b != Some(rule.hurt_clip)
                        || height(&traces[side].frames[index - 1], target) != Some(0.)
                        || !ordinary_hit.is_some_and(|hit| index - hit <= rule.hitstun)
                    {
                        return false;
                    }
                    poses.push((index, target));
                    true
                });
                if qualified {
                    result.poses.extend(poses);
                    result.declarations[side].insert(stun.declaration);
                }
            }
        }
    }
    Ok(result)
}

// The only admitted motion variation is an ordinary delayed vertical impulse.
// Every contact resets vertical speed to zero. Hurt waits for its authored delay
// then releases the impulse; an airborne stun instead falls immediately. Check
// each complete interval, including the next contact's position and final floor,
// so a prior height error cannot become the next interval's accepted origin.
fn vertical_motion(
    source: &Trace,
    native: &Trace,
    target: u64,
    rule: Rule,
    stuns: &[Vec<Stun>; 2],
) -> Result<bool> {
    let Some(vertical) = rule.vertical else {
        return Ok(false);
    };
    let traces = [source, native];
    let hits: Vec<_> = contacts(source)
        .into_iter()
        .filter(|hit| hit["target"] == target)
        .collect();
    if hits.is_empty()
        || hits.iter().any(|hit| {
            hit["projectile"] != vertical.projectile
                || !hit["guard"].is_null()
                || !hit["protection"].is_null()
        })
    {
        return Ok(false);
    }
    let hit_frames: Vec<_> = hits
        .iter()
        .map(|hit| at(source, hit).context("vertical contact clock missing"))
        .collect::<Result<_>>()?;
    if hit_frames
        .windows(2)
        .any(|pair| pair[1] - pair[0] <= vertical.delay || pair[1] - pair[0] > rule.hitstun)
        || stuns[0]
            .iter()
            .map(|stun| stun.hit)
            .collect::<BTreeSet<_>>()
            == stuns[1]
                .iter()
                .map(|stun| stun.hit)
                .collect::<BTreeSet<_>>()
    {
        return Ok(false);
    }
    // The model remains Hurt during these airborne interruptions. Grounded or
    // final-contact stuns require the separate ordinary stun/recovery contract.
    if stuns.iter().flatten().any(|stun| {
        stun.hit == hit_frames[0] || !hit_frames.contains(&stun.end) || stun.pose_start != stun.end
    }) {
        return Ok(false);
    }
    for (a, b) in source.frames.iter().zip(&native.frames) {
        let a = actor(a, target).context("vertical recipient missing")?;
        let b = actor(b, target).context("vertical recipient missing")?;
        if a["heading"] != b["heading"]
            || [0, 2]
                .iter()
                .any(|&axis| a["position"][axis] != b["position"][axis])
        {
            return Ok(false);
        }
    }
    for side in 0..2 {
        let trace = traces[side];
        if trace.frames[..=hit_frames[0]]
            .iter()
            .any(|frame| height(frame, target) != Some(0.))
        {
            return Ok(false);
        }
        let mut expected = 0.;
        for (number, &hit) in hit_frames.iter().enumerate() {
            ensure!(
                height(&trace.frames[hit], target) == Some(expected),
                "vertical reaction lost contact continuity"
            );
            let stunned = stuns[side].iter().any(|stun| stun.hit == hit);
            let next = hit_frames.get(number + 1).copied();
            let end = next.unwrap_or(trace.frames.len() - 1);
            let origin = expected;
            let mut landing = None;
            for index in hit + 1..=end {
                let elapsed = index - hit;
                let count = if stunned {
                    elapsed
                } else {
                    elapsed.saturating_sub(vertical.delay - 1)
                } as f64;
                let speed = if stunned { 0. } else { vertical.impulse };
                expected = (origin + count * speed - count * (count - 1.) / 2.).max(0.);
                ensure!(
                    height(&trace.frames[index], target) == Some(expected),
                    "vertical reaction recurrence differs at frame {index}"
                );
                if stunned {
                    ensure!(
                        expected > 0.,
                        "vertical stun reached an unqualified grounded phase"
                    );
                }
                if next.is_none()
                    && elapsed >= vertical.delay
                    && expected == 0.
                    && landing.is_none()
                {
                    ensure!(
                        elapsed > vertical.hitstun,
                        "vertical landing precedes qualified hurt expiry"
                    );
                    landing = Some(index);
                }
                let expected_clip = if landing.is_some_and(|landed| index > landed) {
                    0
                } else {
                    rule.hurt_clip
                };
                ensure!(
                    clip(&trace.frames[index], target) == Some(expected_clip),
                    "vertical reaction pose differs at frame {index}"
                );
            }
            if next.is_none() {
                ensure!(
                    landing.is_some(),
                    "vertical reaction lacks observed final landing"
                );
            }
        }
    }
    Ok(true)
}

// In this exact common bank, program17 immediately spawns member25: a fixed
// 13-update, nonfollowing ground-relative dust ring with offset[0,1,0]. Its
// origin retains the pre-clamp landing height. The vertical proof above makes
// that height independently recoverable from the preceding two gravity steps.
fn landing_feedback(trace: &Trace, target: u64) -> Result<(u64, u64, u64)> {
    let landing_member = super::content_evidence::template_member(trace, STUN_BANK, 25)?;
    let landing = exactly_one((2..trace.frames.len()).filter(|&index| {
        height(&trace.frames[index - 1], target).is_some_and(|y| y > 0.)
            && height(&trace.frames[index], target) == Some(0.)
    }))
    .context("landing feedback lacks a unique proved floor crossing")?;
    let previous = height(&trace.frames[landing - 1], target).unwrap();
    let unclamped = 2. * previous
        - height(&trace.frames[landing - 2], target).context("missing landing gravity sample")?
        - 1.;
    ensure!(
        unclamped <= 0. && landing + 13 < trace.frames.len(),
        "landing dust retirement not observed"
    );
    let position =
        &actor(&trace.frames[landing], target).context("missing landing recipient")?["position"];
    let origin = [
        position[0].as_f64().context("missing landing X")?,
        unclamped,
        position[2].as_f64().context("missing landing Z")?,
    ];
    let vector_matches = |value: &Value, expected: [f64; 3]| {
        value.as_array().is_some_and(|values| {
            values.len() == 3
                && values
                    .iter()
                    .zip(expected)
                    .all(|(value, expected)| value.as_f64() == Some(expected))
        })
    };
    let feedback: Vec<_> = trace
        .events
        .iter()
        .filter(|event| {
            event["owner"] == target
                && event["bank"] == STUN_BANK
                && (event["kind"] == "program_started" && event["program"] == 17
                    || event["kind"] == "declaration_started" && event["member"] == landing_member)
        })
        .collect();
    ensure!(
        feedback.len() == 2
            && feedback
                .iter()
                .all(|event| at(trace, event) == Some(landing))
            && feedback
                .iter()
                .filter(|event| event["kind"] == "program_started")
                .count()
                == 1,
        "landing dust lacks its exact own program and declaration clocks"
    );
    let mut samples = 0;
    let mut identity = None;
    for (index, frame) in trace.frames.iter().enumerate() {
        for particle in frame["particles"]
            .as_array()
            .context("missing landing particles")?
        {
            if particle["owner"] != target
                || particle["bank"] != STUN_BANK
                || particle["member"] != landing_member
            {
                continue;
            }
            let id = particle["id"]
                .as_u64()
                .context("missing landing particle identity")?;
            ensure!(
                index == landing + samples
                    && particle["age"].as_u64() == Some(samples as u64 + 1)
                    && particle["initialized"] == true
                    && particle["model"].is_null()
                    && particle["owner_bone"].is_null()
                    && vector_matches(&particle["origin"], origin)
                    && vector_matches(&particle["offset"], [0., 1., 0.])
                    && identity.is_none_or(|identity| identity == id),
                "landing dust lifetime or geometry differs"
            );
            identity = Some(id);
            samples += 1;
        }
    }
    ensure!(
        samples == 13,
        "landing dust must retain its complete authored13update lifetime"
    );
    Ok((
        target,
        feedback[0]["clock"].as_u64().unwrap(),
        feedback[0]["presentation_clock"].as_u64().unwrap(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn trace(stunned: bool) -> Trace {
        let frames = (0..8).map(|index| json!({
            "presentation_tick": index, "combat_tick":index,
            "actors":[{"actor":0,"hp":100,"position":[0.,0.,0.]},{"actor":1,"hp":100,"position":[100.,0.,0.]}],
            "models":[{"actor":0,"clip":if stunned && (3..6).contains(&index) {21} else {3}},{"actor":1,"clip":30}],
            "particles":if stunned && (3..6).contains(&index) { vec![json!({"id":1,"owner":0,"bank":STUN_BANK,"member":19,"initialized":true,"age":index-2})] } else {vec![]}
        })).collect();
        let mut events = vec![
            json!({"kind":"hit","owner":1,"target":0,"action":1,"clock":2,"presentation_clock":2}),
            json!({"kind":"hit","owner":1,"target":0,"action":1,"clock":6,"presentation_clock":6}),
        ];
        if stunned {
            events.push(json!({"kind":"declaration_started","owner":0,"bank":STUN_BANK,"member":19,"clock":3,"presentation_clock":3}));
        }
        Trace {
            case: "enemy:1:0".into(),
            setup: json!({"owner":1,"party":[1],"common_effect_bank":STUN_BANK,"effect_inputs":{"common":{"source":{"sha256":STUN_BANK},"effect_templates":(0..26).map(|id|vec![id]).collect::<Vec<_>>() }},
            "actors":[{"actor":0,"side":0,"conditions":[]}],"contact_stun":[{"clock":2,"target":0,"stunned":stunned},{"clock":6,"target":0,"stunned":false}]}),
            frames,
            events,
            assessment: Value::Null,
            incomplete_observations: vec![],
        }
    }

    fn ordinary_rule() -> Rule {
        let attack: EnemyExecution = serde_json::from_value(json!({"attack":{
            "duration":10,"recovery_ticks":0,"recovery_pose":{"clip":"idle"},
            "events":[[2,{"contact":{"duration":1,"groups":[0],"shape":{"kind":"box"},
                "radius":1.0,"height":1.0,"hit":{"kind":"slash","power":"normal"}}}]]
        }}))
        .unwrap();
        let serialized = serde_json::to_value(attack).unwrap();
        assert_eq!(
            serialized["attack"]["events"][0][1]["contact"]["hit"],
            json!({"kind":"slash","power":"normal"})
        );
        let rule = attack_rule(&serde_json::from_value(serialized).unwrap()).unwrap();
        assert_eq!((rule.ordinary, rule.hurt_clip, rule.hitstun), (true, 3, 20));
        rule
    }

    #[test]
    fn scene_reactions_follow_scheduled_hit_variants() -> Result<()> {
        let effect = json!({"bank":0,"member":0});
        let mut scene = json!({
            "duration":100,
            "spell_recipe":{"kind":"fixed_pattern","origin":{"kind":"caster"},
                "heading_offset":0,"startup_member":0,"startup_deferred":false,
                "contacts":[{"tick":1,"projectile":0},{"tick":2,"projectile":0,"hit_variant":0}]},
            "projectiles":[{"projectile":{"velocity":[0,0,1],"motion":{},
                "birth_effect":effect,"trail_effect":effect,"ground_effect":effect,
                "contact":{"recoil_direction":"travel","shape":{"kind":"box"},"radius":1,"height":1}},
                "default_hit":1,"hits":[
                    {"kind":"magic","power":"normal","suppress_reaction":true},
                    {"kind":"magic","power":"normal"}]}]
        });
        let qualifies = |value: &Value| -> Result<bool> {
            let scene: resonance_content::battle_scene::document::Definition =
                serde_json::from_value(value.clone())?;
            scene.validate()?;
            Ok(scene_rule(&trace(true), &trace(false), &scene)?.is_some())
        };
        assert!(!qualifies(&scene)?);
        scene["spell_recipe"]["contacts"][1]["hit_variant"] = json!(1);
        assert!(qualifies(&scene)?);
        scene["projectiles"][0]["default_hit"] = json!(0);
        assert!(!qualifies(&scene)?);
        scene["spell_recipe"]["contacts"][0]["hit_variant"] = json!(1);
        assert!(qualifies(&scene)?);
        Ok(())
    }

    #[test]
    fn one_unsupported_hit_disqualifies_the_whole_table() {
        let ordinary = json!({"kind":"slash","power":"normal"});
        for (field, value) in [
            ("stun_chance", json!(0)),
            ("stun_chance", json!(100)),
            ("suppress_reaction", json!(true)),
            ("hitstun", json!(0)),
        ] {
            let mut other = ordinary.clone();
            other[field] = value;
            let hits: [ActionHit; 2] = serde_json::from_value(json!([ordinary, other])).unwrap();
            assert!(hit_rule(hits.iter(), None).is_none());
        }
    }

    #[test]
    fn only_proved_recipient_stun_pose_and_declaration_can_differ() {
        let rule = ordinary_rule();
        let source = trace(true);
        let native = trace(false);
        let result = qualify(&source, &native, rule).unwrap();
        assert!(result.permits(3, 0));
        assert!(result.permits(5, 0));
        assert!(!result.permits(6, 0));
        assert!(!result.permits(3, 1));
        assert!(!result.retain_event(0, &source.events[2]));
        assert!(result.retain_event(0, &source.events[0]));
        let mut missing = trace(false);
        missing.events.remove(0);
        assert!(!qualify(&source, &missing, rule).unwrap().permits(3, 0));
        let mut wrong_pose = trace(true);
        wrong_pose.frames[4]["models"][0]["clip"] = json!(4);
        assert!(qualify(&wrong_pose, &native, rule).is_err());
        let mut short = trace(true);
        short.frames[5]["particles"] = json!([]);
        assert!(qualify(&short, &native, rule).is_err());
        let mut wrong_owner = trace(false);
        wrong_owner.frames[3]["models"][1]["clip"] = json!(99);
        assert!(!qualify(&source, &wrong_owner, rule).unwrap().permits(3, 1));
        let mut moved = trace(false);
        moved.frames[3]["actors"][0]["position"][0] = json!(1.);
        assert!(!qualify(&source, &moved, rule).unwrap().permits(3, 0));
    }

    #[test]
    fn enemy_recipient_cannot_borrow_party_reaction_roles_without_pins() {
        let rule = ordinary_rule();
        let mut source = trace(true);
        let mut native = trace(false);
        for trace in [&mut source, &mut native] {
            trace.case = "party:3:67".into();
            trace.setup["actors"][0]["side"] = json!(1);
        }
        let qualified = qualify(&source, &native, rule).unwrap();
        assert!(!qualified.permits(3, 0));
        assert!(qualified.retain_event(0, &source.events[2]));
    }

    #[test]
    fn uninterrupted_stun_requires_180_grounded_updates() {
        let mut source = trace(true);
        source.events.remove(1);
        source.frames = (0..185).map(|index| json!({
            "presentation_tick":index,"combat_tick":index,
            "actors":[{"actor":0,"hp":100,"position":[0.,0.,0.]}],
            "models":[{"actor":0,"clip":if (3..183).contains(&index) {21} else {3}}],
            "particles":if (3..182).contains(&index) {vec![json!({"id":1,"owner":0,"bank":STUN_BANK,"member":19,"initialized":true,"age":index-2})]} else {vec![]}
        })).collect();
        assert_eq!(witnessed_stuns(&source, 0, false).unwrap()[0].end, 183);
        source.frames[181]["particles"] = json!([]);
        assert!(witnessed_stuns(&source, 0, false).is_err());
    }

    fn delayed_rule() -> Rule {
        let rule = ordinary_rule();
        Rule {
            vertical: Some(Vertical {
                delay: 7,
                impulse: 10.,
                projectile: 1,
                hitstun: rule.hitstun,
            }),
            ..rule
        }
    }

    fn vertical_trace(stunned: bool) -> Trace {
        let mut trace = trace(false);
        let hits = [2, 10, 18, 26];
        trace.events = hits.iter().map(|&at| json!({"kind":"hit","owner":1,"target":0,"action":1,"projectile":1,"clock":at,"presentation_clock":at})).collect();
        trace.setup["contact_stun"] = hits
            .iter()
            .map(|&at| json!({"clock":at,"target":0,"stunned":stunned && at==18}))
            .collect();
        if stunned {
            trace.events.push(json!({"kind":"declaration_started","owner":0,"bank":STUN_BANK,"member":19,"clock":19,"presentation_clock":19}));
        }
        let (mut y, mut speed, mut delay, mut falling, mut active, mut idle) =
            (0_f64, 0_f64, 0_usize, false, false, false);
        trace.frames = (0..75).map(|index| {
            if active && !idle {
                if !falling && delay > 0 { delay -= 1; if delay==0 { speed=10.; } }
                if falling || delay==0 { y+=speed; speed-=1.; if y < 0. { y=0.; speed=0.; } }
            }
            let pose = if !active || idle { 0 } else { 3 };
            if index > 46 && y==0. { idle=true; }
            let pose = if hits.contains(&index) {
                active=true; idle=false; delay=7; speed=0.; falling=stunned && index==18; 3
            } else { pose };
            json!({"presentation_tick":index,"combat_tick":index,
                "actors":[{"actor":0,"hp":100,"heading":90.,"position":[0.,y,0.]},{"actor":1,"hp":100,"heading":-90.,"position":[100.,0.,0.]}],
                "models":[{"actor":0,"clip":pose},{"actor":1,"clip":30}],
                "particles":if stunned && (19..26).contains(&index) {vec![json!({"id":1,"owner":0,"bank":STUN_BANK,"member":19,"initialized":true,"age":index-18})]} else {vec![]}})
        }).collect();
        let landing = (27..trace.frames.len())
            .find(|&index| height(&trace.frames[index], 0) == Some(0.))
            .unwrap();
        let y = 2. * height(&trace.frames[landing - 1], 0).unwrap()
            - height(&trace.frames[landing - 2], 0).unwrap()
            - 1.;
        trace.events.push(json!({"kind":"program_started","owner":0,"bank":STUN_BANK,"program":17,"clock":landing,"presentation_clock":landing}));
        trace.events.push(json!({"kind":"declaration_started","owner":0,"bank":STUN_BANK,"member":25,"clock":landing,"presentation_clock":landing}));
        for age in 1..=13 {
            trace.frames[landing+age-1]["particles"].as_array_mut().unwrap().push(json!({"id":2,"owner":0,"bank":STUN_BANK,"member":25,"initialized":true,"age":age,"origin":[0.,y,0.],"offset":[0.,1.,0.],"model":null,"owner_bone":null}));
        }
        trace
    }

    #[test]
    fn delayed_vertical_recoil_requires_complete_own_recurrence_and_landing() {
        let source = vertical_trace(false);
        let native = vertical_trace(true);
        let rule = delayed_rule();
        let qualified = qualify(&source, &native, rule).unwrap();
        assert!(qualified.permits_height(20, 0));
        assert!(!qualified.permits_height(20, 1));
        assert!(!qualified.retain_event(1, native.events.last().unwrap()));
        for (index, side) in [(8, 0), (20, 1), (33, 1)] {
            let mut wrong = vertical_trace(side == 1);
            let y = height(&wrong.frames[index], 0).unwrap();
            wrong.frames[index]["actors"][0]["position"][1] = json!(y + 1.);
            assert!(
                if side == 0 {
                    qualify(&wrong, &native, rule)
                } else {
                    qualify(&source, &wrong, rule)
                }
                .is_err()
            );
        }
        let mut heading = vertical_trace(true);
        heading.frames[20]["actors"][0]["heading"] = json!(180.);
        assert!(
            !qualify(&source, &heading, rule)
                .unwrap()
                .permits_height(20, 0)
        );
        let mut recorded = vertical_trace(false);
        recorded.setup["random_inputs"] = json!({"path":"recorded","sha256":"recorded"});
        assert!(
            !qualify(&recorded, &native, rule)
                .unwrap()
                .permits_height(20, 0)
        );
        let mut idle = vertical_trace(true);
        let landed = (27..70)
            .find(|&index| height(&idle.frames[index], 0) == Some(0.))
            .unwrap();
        idle.frames[landed + 1]["models"][0]["clip"] = json!(3);
        assert!(qualify(&source, &idle, rule).is_err());
    }

    #[test]
    fn landing_feedback_requires_own_crossing_recipe_and_retirement() {
        let source = vertical_trace(false);
        let native = vertical_trace(true);
        let rule = delayed_rule();
        let qualified = qualify(&source, &native, rule).unwrap();
        for (side, trace) in [&source, &native].iter().enumerate() {
            assert!(!qualified.retain_event(side, trace.events.last().unwrap()));
            assert!(!qualified.retain_event(side, &trace.events[trace.events.len() - 2]));
            assert!(qualified.retain_event(side, &trace.events[0]));
        }
        let mut clock = vertical_trace(true);
        let last = clock.events.len() - 1;
        clock.events[last]["clock"] = json!(0);
        assert!(qualify(&source, &clock, rule).is_err());
        let mut missing = vertical_trace(true);
        missing.events.pop();
        assert!(qualify(&source, &missing, rule).is_err());
        let mut short = vertical_trace(true);
        let landing = landing_feedback(&short, 0).unwrap().1 as usize;
        short.frames[landing + 12]["particles"] = json!([]);
        assert!(qualify(&source, &short, rule).is_err());
        let mut origin = vertical_trace(true);
        origin.frames[landing]["particles"][0]["origin"][1] = json!(0.);
        assert!(qualify(&source, &origin, rule).is_err());
    }

    #[test]
    fn mixed_reactions_only_qualify_feedback_with_identical_poses_and_motion() {
        let mut source = trace(true);
        let mut native = trace(false);
        for trace in [&mut source, &mut native] {
            for frame in &mut trace.frames {
                frame["actors"][0]["position"][1] = json!(100.);
                frame["models"][0]["clip"] = json!(3);
            }
        }
        let hits: [ActionHit; 2] = serde_json::from_value(json!([
            {"kind":"slash","power":"normal"},
            {"kind":"slash","power":"normal","launch":true}
        ]))
        .unwrap();
        let rule = hit_rule(hits.iter(), None).unwrap();
        assert!(!rule.ordinary);
        let result = qualify(&source, &native, rule).unwrap();
        assert!(!result.retain_event(0, &source.events[2]));
        assert!(result.poses.is_empty() && result.heights.is_empty());
        let mut changed_pose = trace(false);
        for frame in &mut changed_pose.frames {
            frame["actors"][0]["position"][1] = json!(100.);
        }
        changed_pose.frames[4]["models"][0]["clip"] = json!(4);
        assert!(
            qualify(&source, &changed_pose, rule)
                .unwrap()
                .retain_event(0, &source.events[2])
        );
        native.frames[4]["actors"][0]["position"][0] = json!(1.);
        assert!(
            qualify(&source, &native, rule)
                .unwrap()
                .retain_event(0, &source.events[2])
        );
    }
}
