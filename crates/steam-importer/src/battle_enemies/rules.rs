//! Enemy choices, timing and contact rules read directly from the Steam tables.
use super::*;
use crate::battle_martial::Binding;
use crate::{battle_callbacks, preview_model::member, source::Source};
use resonance_content::battle_action::{
    ActionHit, AffinityNormalization, Condition, EnemyAction, EnemyActionVoices, EnemyApproach,
    EnemyAttack, EnemyBackRow, EnemyBehavior, EnemyPolicy, EnemyPredicate, EnemyRequirements,
    EnemyStation, EnemyWalkOverride, WeaponDrop, WeaponSlot,
};
use resonance_content::battle_enemy::{Physical, WeaponVisibility, document, rules::Execution};
use resonance_importer::{
    battle_enemy_projectiles::{projectile, with_model_effect},
    battle_party_native::{contact as melee_contact, damage_kind, hit_condition, hit_rule},
};
use std::borrow::Cow;
use symphonia_constants::FIRST_SPELL_ACTION;

type Choice = [u8; 72];

// Updates with both gameplay and presentation effects.
pub(super) const MITHOS: u32 = 0x405990;
pub(super) const ABYSSION: u32 = 0x406080;
const SELES: u32 = 0x404270;
const PLANTIX: u32 = 0x403f80;

pub(super) fn engagement(
    image: &pe::Image,
) -> Result<resonance_content::battle_action::Engagement> {
    let code = Callback(image);
    Ok(resonance_content::battle_action::Engagement {
        nearby: code.load(0x4342c5)?,
        small_party_limit: code.byte(0x433291, &[0x3c])?,
        normal_capacity: code.byte(0x43329d, &[0xc6, 0x44, 0x24, 0xc])?,
        unrestricted_difficulty: code.byte(0x4332a8, &[0x80, 0xba, 0x51, 2, 0, 0])?,
        unrestricted_capacity: code.byte(0x4332b1, &[0xc6, 0x44, 0x24, 0xc])?,
        back_row_roll: u16::try_from(code.word(0x4332fa, &[0xb9])?)?.try_into()?,
    })
}

/// The package selects a dispatcher. Several dispatchers share their
/// initializer or update, and the two Yggdrasill selectors share both.
#[derive(Clone, Copy)]
pub(super) struct Callbacks {
    pub selector: u8,
    pub init: u32,
    pub update: u32,
}

pub(super) fn callbacks(image: &pe::Image, package: &[u8]) -> Result<Callbacks> {
    let code = Callback(image);
    let selector = byte(section(package, 12)?, 8)?;
    let table = code.word(0x484e42, &[0x8b, 0x14, 0x8d])?;
    let dispatch = word(image.slice(table, 28 * 4)?, usize::from(selector) * 4)?;
    let (init, update) = if dispatch == 0 {
        (0, 0)
    } else {
        let states = code.word(dispatch + 16, &[0x8b, 0x14, 0x8d])?;
        let callbacks = image.slice(states, 8)?;
        (word(callbacks, 0)?, word(callbacks, 4)?)
    };
    Ok(Callbacks {
        selector,
        init,
        update,
    })
}

fn predicates(row: &Choice, flags: u32) -> Result<Vec<EnemyPredicate>> {
    let count = row[51];
    let target = half(row, 12)?;
    // Eligibility occupies the low five bits, bits 11–24 and the top nibble.
    const ELIGIBILITY: u32 = 0xf1ff_f81f;
    ensure!(
        flags & !(ELIGIBILITY | 0x20 | 0x40 | 0x100 | 0x200 | 0x0200_0000) == 0,
        "unknown enemy eligibility flags {flags:#x}"
    );
    ensure!(
        flags & (0x800000 | 0x1000000) == 0 || count == 0,
        "nonzero nearby or targeting count needs a decoder"
    );
    ensure!(
        flags & 0x10000 == 0 || matches!(target, 3 | 5),
        "enemy target state {target} needs a decoder"
    );
    let mut predicates = Vec::new();
    if flags & 0x1000 != 0 {
        ensure!(count <= i8::MAX as u8, "negative minimum enemy count");
        predicates.push(EnemyPredicate::AlliesAtLeast(count));
    }
    if flags & 0x40000 != 0 {
        predicates.push(EnemyPredicate::SceneAvailable);
    }
    if flags & 0x800 != 0 {
        predicates.push(EnemyPredicate::AllyAbsent(u16::from(count)));
    }
    if flags & 0x40000000 != 0 {
        predicates.push(EnemyPredicate::DoNotRepeat);
    }
    if flags & 0x90000000 != 0 {
        ensure!(target <= i16::MAX as u16, "negative origin distance");
        predicates.push(EnemyPredicate::OriginDistance {
            minimum: (flags & 0x10000000 != 0).then_some(target),
            maximum: (flags & 0x80000000 != 0).then_some(target),
        });
    }
    if flags & 0xa000 != 0 {
        ensure!(count <= i8::MAX as u8, "negative opponent count");
        predicates.push(EnemyPredicate::OpponentCount {
            minimum: (flags & 0x2000 != 0).then_some(count),
            maximum: (flags & 0x8000 != 0).then_some(count),
        });
    }
    ensure!(
        flags & 0x4000 == 0 || count <= i8::MAX as u8,
        "negative maximum enemy count"
    );
    if flags & 0x10000 != 0 && target == 3 {
        predicates.push(EnemyPredicate::TargetAttacking);
    }
    Ok(predicates)
}

fn requirements(row: &Choice, flags: u32, code: Callback<'_>) -> Result<EnemyRequirements> {
    let count = row[51];
    let target = half(row, 12)?;
    let difficulty = |at| code.byte(at, &[0x80, 0xbf, 0x51, 2, 0, 0]);
    let supported = EnemyRequirements::<u16>::default().difficulty;
    let mut minimum = *supported.start();
    let mut maximum = *supported.end();
    if flags & 4 != 0 {
        minimum = difficulty(0x433a45)?;
    }
    if flags & 8 != 0 {
        minimum = minimum.max(difficulty(0x433a53)?);
    }
    if flags & 0x20000000 != 0 {
        maximum = difficulty(0x433a1c)?;
    }
    ensure!(minimum <= maximum, "empty enemy difficulty range");
    // All enabled health checks must pass. Steam compares truncated HP
    // percentages, so the strictest inclusive upper bound wins.
    let mut hp_percent = None;
    for (mask, at) in [(0x100000, 0x433a71), (2, 0x433a88), (1, 0x433a9f)] {
        if flags & mask != 0 {
            hp_percent = Some(code.hp_percent(at)?.min(hp_percent.unwrap_or(100)));
        }
    }
    Ok(EnemyRequirements {
        difficulty: minimum..=maximum,
        hp_percent,
        max_enemies: (flags & 0x4000 != 0).then_some(count),
        priority: flags & 0x80000 != 0,
        once_per_battle: flags & 0x10 != 0,
        overlimit_finisher: false,
        target_guarding: flags & 0x10000 != 0 && target == 5,
        followup_only: flags & 0x200000 != 0,
        followup_requires_hit: flags & 0x400000 != 0,
        predicates: predicates(row, flags)?,
    })
}

fn choice(
    row: &Choice,
    flags: u32,
    technique: u16,
    code: Callback<'_>,
) -> Result<EnemyAction<Execution>> {
    let requirements = requirements(row, flags, code)?;
    // A zero maximum selects Steam's default engagement distance.
    let maximum = match signed(row, 18)? {
        0 => i16::try_from(code.word(0x433935, &[0xb8])?)?,
        distance => distance,
    };
    let approach = if row[48] == 0 {
        if flags & 0x40 != 0 {
            EnemyApproach::Run
        } else {
            EnemyApproach::Walk
        }
    } else {
        let speed = float(row, 40)?;
        let rate = float(row, 44)?;
        ensure!(speed > 0. && rate > 0., "invalid enemy custom approach");
        EnemyApproach::Custom {
            clip: u16::from(row[48]),
            rate,
            speed,
        }
    };
    let target = row[1];
    let target_policy = (target != 0)
        .then(|| crate::battle_party_rules::target_policy(code.0, target))
        .transpose()?;
    let native_weight = row[0];
    ensure!(
        native_weight <= i8::MAX as u8 || requirements.priority,
        "negative enemy action weight without priority"
    );
    let spell = technique >= FIRST_SPELL_ACTION;
    let cast = half(row, 14)?;
    let required = half(row, 58)?;
    Ok(EnemyAction {
        weight: (native_weight as i8).max(0) as u8,
        physical_arte: (1..FIRST_SPELL_ACTION).contains(&technique),
        required_flag: (required != 0).then_some(required),
        voices: EnemyActionVoices {
            begin: battle_voices::sound(word(row, 60)?)?,
            release: battle_voices::sound(word(row, 64)?)?,
        },
        chain_group: row[32],
        followup_chance: (row[50] as i8).max(0) as u8,
        approach,
        requirements,
        target_policy,
        target_allies: flags & 0x200 != 0 && target != 0,
        range: [signed(row, 16)?, maximum],
        approach_range: signed(row, 20)?,
        approach_minimum: signed(row, 22)?,
        guard_chance: row[35] as i8,
        tp: row[52],
        return_to_formation: flags & 0x20 == 0,
        run_return: flags & 0x60 == 0x40,
        cast_ticks: (spell && cast != 0).then_some(cast),
        cast_armor: spell.then_some(row[49]),
        execution: None,
        unsupported_reason: None,
    })
}

struct Timing {
    holds: Vec<(u16, u8)>,
    opening_hold: u16,
    partial: bool,
    delayed: bool,
}

impl Timing {
    fn new(poses: &[(u16, EnemyEvent, u8)], physical: bool) -> Result<Self> {
        let first = poses.first();
        let delayed = physical && first.is_none_or(|(at, _, _)| *at > 0);
        let partial = matches!(first, Some((_, EnemyEvent::PartialPose { .. }, _)));
        let opening_hold = match first {
            Some((_, EnemyEvent::PartialPose { .. }, blend)) => u16::from(*blend > 0),
            Some((0, _, blend)) => u16::from(*blend),
            _ => u16::from(delayed),
        };
        let mut holds = Vec::new();
        if partial || delayed {
            holds.push((0, 1));
        }
        let mut delay = 0u16;
        for &(at, ref event, blend) in poses {
            if partial {
                // Partial clips have an independent animation clock. Only body
                // changes hold gameplay, measured before previous holds.
                if matches!(event, EnemyEvent::PoseKeepingParts(_)) {
                    let hold = blend.saturating_sub(1);
                    holds.push((
                        at.checked_sub(delay)
                            .context("partial pose hold precedes gameplay")?,
                        hold,
                    ));
                    delay = delay
                        .checked_add(u16::from(hold))
                        .context("partial pose hold overflow")?;
                }
            } else {
                // An unblended opening still consumes one admission update.
                let hold = if !holds.is_empty() {
                    blend.saturating_sub(1)
                } else if at == 0 && matches!(event, EnemyEvent::Pose(_)) {
                    blend.max(1)
                } else {
                    blend
                };
                holds.push((at, hold));
            }
        }
        Ok(Self {
            holds,
            opening_hold,
            partial,
            delayed,
        })
    }

    fn elapsed(&self, at: u16) -> u16 {
        elapsed(at, &self.holds)
    }
    fn vulnerable(&self, at: u16) -> u16 {
        self.elapsed(at) + u16::from((self.partial || self.delayed) && at == 0)
    }
}

/// A stream can refer to an empty terminal slot in the native voice bank.
/// Omit these events instead of inventing a silent asset.
fn silent_voice(source: &Source, banks: &mut BTreeMap<u16, Vec<u8>>, stream: u16) -> Result<bool> {
    if stream < 0x8000 {
        return Ok(false);
    }
    let bank = (stream - 0x8000) / 256 + 1;
    if bank < 10 {
        return Ok(false);
    }
    if let std::collections::btree_map::Entry::Vacant(entry) = banks.entry(bank) {
        entry.insert(source.require(&format!("{bank:02}e.abn"))?);
    }
    battle_voices::empty_terminal(&banks[&bank], bank, usize::from(stream & 255))
}

pub(super) struct Decoded {
    pub actions: EnemyActions<Execution, resonance_content::sound::Key, document::Key>,
    pub weapon_visibility: BTreeMap<u8, WeaponVisibility>,
}

fn physical_callbacks(
    bindings: &ActionBindings<'_>,
    technique: u16,
    timing: &Timing,
) -> Result<Physical> {
    let common = bindings.martial.variant(Binding::enemy(technique))?;
    // The shared releases include the party opener. Store them once on
    // the same elapsed clock as this enemy's own attack events.
    let mut launches = Vec::new();
    if common.seal.is_some() || common.contact_burst.is_some() {
        let opening_blend =
            crate::battle_martial::opening_blends(&common.events).fold(0, u16::saturating_add);
        launches.clone_from(&common.launches);
        for launch in &mut launches {
            launch.at = timing.elapsed(launch.at.saturating_sub(opening_blend));
        }
    }
    Ok(Physical {
        arte: bindings.keys.target(u32::from(technique))?.clone(),
        effect: common.effect,
        skill_effects: common.skill_effects,
        callback_hits: common.callback_hits.clone(),
        launches,
        landing: common.landing,
        shockwaves: common.shockwaves.clone(),
        contact_burst: common.contact_burst.clone(),
        seal: common.seal,
    })
}

/// Decode actions on the enemy's own animation and gameplay clocks. Spells
/// follow the named arte. Each other row owns an editable track.
pub(super) fn decode(
    data: &[u8],
    common: &crate::package::Package<'_>,
    enemy_id: u16,
    installation: &Source,
    bindings: &ActionBindings<'_>,
    callbacks: Callbacks,
) -> Result<Decoded> {
    crate::monsters::metadata(data)?;
    let name = crate::monsters::symbol(enemy_id);
    let (source, tail) = section(data, 10)?.as_chunks::<72>();
    ensure!(
        !source.is_empty() && tail.is_empty(),
        "invalid enemy choices"
    );
    let policy = section(data, 12)?
        .first_chunk::<28>()
        .context("truncated enemy policy")?;
    ensure!(
        usize::from(policy[25]) == source.len()
            && policy[26] <= 4
            && policy[11] == 0
            && policy[24] == 0
            && policy[27] == 0,
        "special enemy action policy needs a decoder: selector {}, reserved [{}, {}, {}], rows {}/{}, back row {}",
        policy[8],
        policy[11],
        policy[24],
        policy[27],
        policy[25],
        source.len(),
        policy[26]
    );
    let back_row = (0..usize::from(policy[26]))
        .map(|index| EnemyBackRow {
            action: policy[16 + index],
            weight: policy[20 + index],
        })
        .collect::<Vec<_>>();
    let code = Callback(&installation.executable);
    let mut decoded = decision(code, enemy_id, callbacks, source.len(), back_row)?;
    let policy = &mut decoded.actions.policy;
    let local_hits = section(data, 8)?;
    ensure!(
        !local_hits.is_empty() && local_hits.len().is_multiple_of(28),
        "invalid enemy hit-rule table"
    );
    let contact_source = section(data, 16)?;
    let templates = member(data, 0x1c8)?.unwrap_or_default();
    if !templates.is_empty() {
        let start = word(data, 0x1c8)? as usize;
        let end = templates.len() / 400 * 400;
        ensure!(
            end != 0
                && (end == templates.len()
                    || (start + end).next_multiple_of(16) == start + templates.len()),
            "invalid enemy projectile padding"
        );
    }
    let modifiers = member(data, 0x1dc)?;
    let mut banks = BTreeMap::new();
    let rows = &mut decoded.actions.rows;
    for (index, row) in source.iter().enumerate() {
        let flags = word(row, 8)?;
        let technique = half(row, 68)?;
        let mut action = choice(row, flags, technique, code)?.try_map(
            Ok,
            bindings.audio,
            crate::monsters::enemy_key,
        )?;
        let publish = |track| -> Result<_> {
            let key = action_key(&name, index)?;
            let execution = action::Execution::Enemy {
                track: Box::new(track),
            };
            battle_callbacks::publish_action(
                installation,
                bindings.output,
                &key,
                technique,
                execution,
            )?;
            Ok(Execution::Action(key))
        };
        if flags & 0x0200_0000 != 0 {
            action.execution = Some(publish(EnemyExecution::LeaveArena)?);
            rows.push(action);
            continue;
        }
        if technique >= FIRST_SPELL_ACTION {
            let spell = bindings
                .spells
                .get(&technique)
                .cloned()
                .with_context(|| format!("enemy {name} spell {technique} has no arte"))?;
            action.execution = Some(Execution::Spell { spell });
            rows.push(action);
            continue;
        }
        let physical = action.physical_arte;
        let (hit, recovery_ticks) = if physical {
            crate::battle_martial::enemy_rules(technique, common)?
        } else {
            (Cow::Borrowed(local_hits), row[2])
        };
        let poses = poses::poses(data, half(row, 24)?, bindings.inputs, &name, physical)?;
        let timing = Timing::new(&poses, physical)?;
        let physical_track = physical
            .then(|| physical_callbacks(bindings, technique, &timing))
            .transpose()?;
        let (raw_events, native_duration) = commands::commands(
            data,
            half(row, 26)?,
            half(row, 14)?,
            &timing.holds,
            timing.opening_hold,
            &bindings.keys,
        )?;
        let mut events = Vec::with_capacity(raw_events.len() + poses.len());
        for (at, mut event) in raw_events {
            match &mut event {
                EnemyEvent::Sound(sound) => *sound = audio_effects::id(*sound)?,
                EnemyEvent::Voice {
                    sound: Some(Sound::Stream(stream)),
                    ..
                } => {
                    if silent_voice(installation, &mut banks, *stream)? {
                        continue;
                    }
                }
                _ => {}
            }
            events.push((at.max(u16::from(timing.delayed)), event));
        }
        match &mut policy.behavior {
            Some(EnemyBehavior::ReplaceWeapon {
                action,
                hide_at,
                replace_at,
                ..
            }) if usize::from(*action) == index => {
                *hide_at = timing.elapsed(*hide_at);
                *replace_at = timing.elapsed(*replace_at);
            }
            Some(EnemyBehavior::ThreeStations {
                action, change_at, ..
            }) if index == usize::from(*action) => {
                *change_at = timing.elapsed(*change_at);
            }
            _ => {}
        }
        let duration = timing
            .elapsed(native_duration)
            .checked_sub(u16::from(physical))
            .context("empty physical enemy arte duration")?;
        if row[34] != 0 {
            events.push((
                u16::from(timing.delayed),
                EnemyEvent::Effect(row[34].into()),
            ));
        }
        for (at, event, _) in poses {
            let tick = if timing.partial {
                at
            } else {
                timing.elapsed(at)
            }
            .checked_add(u16::from(matches!(event, EnemyEvent::AnimationRate(_))))
            .context("enemy animation rate exceeds timeline limit")?;
            events.push((tick, event));
        }
        let bind_hit = |hit: &mut ActionHit| -> Result<()> {
            // Stored skills supply their own effect bank. Only resolve
            // aliases in the monster's package for local hit effects.
            if let Some(track) = &physical_track
                && let Some(effect) = hit.effect
                && !track.skill_effects
            {
                hit.effect = Some(physical_effect(data, effect)?);
            }
            hit.sound = hit.sound.map(audio_effects::id).transpose()?;
            Ok(())
        };
        let mut cursor = usize::from(half(row, 28)?) * 32;
        let mut next_contact_at = 0;
        let mut contact_delay = 0;
        while signed(contact_source, cursor)? != -1 {
            let contact = contact_source
                .get(cursor..cursor + 32)
                .context("truncated enemy contact")?;
            cursor += 32;
            let authored_at = u16::try_from(signed(contact, 0)?)?;
            let contact_at = authored_at.max(next_contact_at);
            let at = contact_at + contact_delay;
            let start = if at == 0 {
                timing.opening_hold
            } else {
                timing.elapsed(at)
            };
            if contact[2] == 254 {
                let mut shot =
                    projectile(templates, modifiers, contact, &hit, bindings.inputs, &name)?;
                bind_hit(&mut shot.hit)?;
                audio_effects::map_projectile_feedback(&mut shot.feedback)?;
                events.push((
                    start,
                    EnemyEvent::Projectile {
                        definition: Box::new(shot.definition),
                        hit: shot.hit,
                        feedback: shot.feedback,
                    },
                ));
                next_contact_at = contact_at + 1;
                continue;
            }
            let mut melee = melee_contact(&hit, contact)?;
            let end = authored_at + melee.duration;
            melee.duration = timing
                .elapsed(end + contact_delay)
                .min(duration.saturating_add(1))
                .checked_sub(start)
                .context("empty translated enemy contact")?;
            bind_hit(&mut melee.hit)?;
            melee.radius = (melee.radius * 1000.).round() / 1000.;
            melee.height = (melee.height * 1000.).round() / 1000.;
            let event = if contact_at > authored_at {
                EnemyEvent::ContinueContact(melee)
            } else {
                EnemyEvent::Contact(melee)
            };
            events.push((start, event));
            next_contact_at = end - 1;
            contact_delay += 1;
        }
        if callbacks.update == SELES
            && let Some(EnemyBehavior::ActionWeapons { actions, .. }) = &policy.behavior
            && let Some(group @ (1 | 2)) = actions[index]
        {
            let (start, end, mask, push) = if group == 1 {
                (0x4042cd, 0x4042d7, 0x4042e2, 0x4042f4)
            } else {
                (0x404346, 0x40434c, 0x404353, 0x404361)
            };
            let start = u16::from(code.byte(start, &[0x66, 0x83, 0xf8])?);
            let end = u16::from(code.byte(end, &[0x66, 0x83, 0xf8])?);
            let member = u16::from(code.byte(push, &[0x6a])?);
            ensure!(start > 0 && start <= end, "invalid Seles effect interval");
            // The positive action clock is tested with a signed remainder mask.
            let step = u16::from(code.byte(mask, &[0x25])?) + 1;
            events.extend(
                (start.next_multiple_of(step)..=end)
                    .step_by(usize::from(step))
                    .map(|at| {
                        (
                            timing.elapsed(at) - 1,
                            EnemyEvent::CarriedEffect {
                                slot: WeaponSlot(0),
                                bone: 0,
                                member,
                            },
                        )
                    }),
            );
        }
        if callbacks.update == PLANTIX
            && index == usize::from(code.byte(0x403fdc, &[0x80, 0xbb, 0xc4, 0x17, 0, 0])?)
        {
            let offset = code.word(0x404108, &[0x8d, 0x81])? as usize;
            let template = templates
                .get(offset..)
                .and_then(|bytes| bytes.first_chunk::<400>())
                .context("missing ground eruption template")?;
            let mut hit = hit_rule(&hit, 0, damage_kind(template[0x11])?, template[0x13])?;
            hit.sound = hit.sound.map(audio_effects::id).transpose()?;
            let member = code.byte(0x404129, &[0x80, 0xc2])?;
            let first = with_model_effect(template, member, bindings.inputs, &name)?;
            let second = with_model_effect(template, member + 1, bindings.inputs, &name)?;
            let at = timing
                .elapsed(code.age(0x403fe9, 0xbb)?)
                .checked_sub(1)
                .context("invalid eruption tick")?;
            ensure!(at < duration, "ground eruption exceeds attack duration");
            events.push((
                at,
                EnemyEvent::GroundProjectiles {
                    definitions: Box::new([first, second]),
                    hit,
                    retreat: code.double(0x4040a7, &[0xdc, 0x05])?,
                },
            ));
        }
        if callbacks.update == MITHOS
            && index == usize::from(code.byte(0x405c57, &[0x80, 0xbe, 0xc4, 0x17, 0, 0])?)
        {
            let at = timing
                .elapsed(code.age(0x405c64, 0xbe)?)
                .checked_sub(1)
                .context("invalid affliction tick")?;
            ensure!(at < duration, "opponent affliction exceeds attack duration");
            events.push((
                at,
                EnemyEvent::AfflictOpponents {
                    groups: vec![
                        code.afflictions(0x4059c2, 0x405d05)?,
                        code.afflictions(0x4059f2, 0x405d68)?,
                    ],
                    value: code.byte(0x405d95, &[0x6a])? as i8,
                    dispel: code.byte(0x405cd7, &[0x6a])? != 0,
                },
            ));
        }
        for (at, event) in battle_callbacks::enemy_finisher(
            &installation.executable,
            &bindings.martial,
            technique,
            enemy_id,
        )? {
            let at = timing.elapsed(at);
            ensure!(
                at <= duration,
                "physical callback exceeds enemy action duration"
            );
            events.push((at, event));
        }
        // Some retail tracks end before their last commands. Publish only
        // the events that the enemy can actually reach.
        events.retain(|(at, _)| *at <= duration);
        events.sort_by_key(|(at, _)| *at);
        let contact_recovery = if flags & 0x100 != 0 {
            let pose = if row[53] == 0 {
                None
            } else {
                Some(recovery_pose(
                    row[53],
                    code.load(0x42b27a)?,
                    code.byte(0x42b294, &[0x6a])?,
                    false,
                ))
            };
            Some(commands::contact_recovery(data, half(row, 54)?, pose)?)
        } else {
            None
        };
        let recovery_pose = if physical || row[3] == 0 {
            recovery_pose(0, code.load(0x42b31e)?, recovery_ticks, true)
        } else {
            recovery_pose(row[3], float(row, 4)?, 0, false)
        };
        let chain_tick = half(row, 30)?;
        let chain_at = (action.followup_chance > 0 && chain_tick <= half(row, 14)?)
            .then(|| timing.elapsed(chain_tick));
        let attack = EnemyAttack {
            duration,
            chain_at,
            recovery_ticks,
            recovery_pose,
            vulnerable: [
                timing.vulnerable(half(row, 36)?),
                timing.vulnerable(half(row, 38)?),
            ],
            contact_recovery,
            armor: row[49],
            events,
        };
        let track = if let Some(physical) = physical_track {
            EnemyExecution::Physical {
                physical: Box::new(physical),
                attack,
            }
        } else {
            EnemyExecution::Attack(attack)
        };
        action.execution = Some(publish(track)?);
        rows.push(action);
    }
    Ok(decoded)
}

// Read only the operands of the known Steam callback instructions. Reject
// other encodings before interpreting an immediate as an offset or pointer.
#[derive(Clone, Copy)]
struct Callback<'a>(&'a pe::Image);

impl<'a> Callback<'a> {
    fn operand(self, at: u32, opcode: &[u8], size: usize) -> Result<&'a [u8]> {
        self.0
            .slice(at, opcode.len() + size)?
            .strip_prefix(opcode)
            .with_context(|| format!("enemy callback changed at {at:#x}"))
    }

    fn byte(self, at: u32, opcode: &[u8]) -> Result<u8> {
        Ok(self.operand(at, opcode, 1)?[0])
    }

    fn word(self, at: u32, opcode: &[u8]) -> Result<u32> {
        word(self.operand(at, opcode, 4)?, 0)
    }

    fn load(self, at: u32) -> Result<f32> {
        let value = self.0.float(self.word(at, &[0xd9, 0x05])?)?;
        ensure!(value.is_finite(), "non-finite enemy constant at {at:#x}");
        Ok(value)
    }

    fn anchor(self, at: u32) -> Result<u8> {
        let name = self.0.text(self.word(at, &[0x68])?)?;
        attachment_slot(name).with_context(|| format!("unknown weapon anchor {name:?}"))
    }

    fn masked_slot(self, at: u32, opcode: &[u8]) -> Result<WeaponSlot> {
        let mask = self.byte(at, opcode)?;
        ensure!(
            mask.is_power_of_two(),
            "expected a single hidden weapon slot"
        );
        Ok(WeaponSlot(mask.trailing_zeros() as u8))
    }

    fn double(self, at: u32, opcode: &[u8]) -> Result<f32> {
        let value = self.0.double_as_float(self.word(at, opcode)?)?;
        ensure!(value.is_finite(), "non-finite enemy constant at {at:#x}");
        Ok(value)
    }

    fn age(self, at: u32, register: u8) -> Result<u16> {
        let age = self.byte(at, &[0x66, 0x83, register, 0xbe, 1, 0, 0])?;
        ensure!(
            (1..=127).contains(&age),
            "invalid enemy action age at {at:#x}"
        );
        Ok(u16::from(age))
    }

    // Steam measures facing from +X. The shared battle heading starts at +Z.
    fn heading(self, at: u32) -> Result<f32> {
        Ok((270. - self.load(at)?).rem_euclid(360.) - 180.)
    }

    fn hp_percent(self, at: u32) -> Result<u8> {
        let value = self.byte(at, &[0x83, 0xf8])?;
        ensure!(value <= 100, "invalid enemy HP threshold at {at:#x}");
        Ok(value)
    }

    // Mithos builds two arrays of 64-bit masks on the stack. Each low-word
    // initializer and zero high-word store span 12 bytes. The RNG divisors
    // select the usable entries, excluding the last slot of each array.
    fn afflictions(self, table: u32, roll: u32) -> Result<Vec<Condition>> {
        let count = self.word(roll, &[0xb9])?;
        ensure!((1..=4).contains(&count), "invalid affliction group size");
        (0..count)
            .map(|index| {
                let store = self.operand(table + index * 12, &[0xc7, 0x44, 0x24], 5)?;
                hit_condition(word(store, 1)?)
            })
            .collect()
    }

    // Copied motions use byte offsets into a table of 76-byte rows.
    fn motion(self, at: u32, opcode: &[u8]) -> Result<u16> {
        let offset = self.word(at, opcode)?;
        ensure!(
            offset.is_multiple_of(76),
            "unaligned enemy motion at {at:#x}"
        );
        Ok(u16::try_from(offset / 76)?)
    }
}

fn decision(
    code: Callback<'_>,
    id: u16,
    callbacks: Callbacks,
    action_count: usize,
    back_row: Vec<EnemyBackRow>,
) -> Result<Decoded> {
    let mut policy = EnemyPolicy {
        back_row,
        ..EnemyPolicy::default()
    };
    let mut mask = 0;
    let mut visibility = WeaponVisibility::Hidden;
    match (callbacks.init, callbacks.update) {
        (0x406750, _) => {
            // The battle command mask uses bit four for Items.
            policy.items_forbidden =
                code.byte(0x406758, &[0x80, 0xa0, 0xcb, 0x93, 0, 0])? & 0x10 == 0;
        }
        (0x402480, 0x402540) => {
            // Steam tests the advanced clock. The shared weapon callback runs
            // before committing that tick, with pose holds added by decode.
            let hide = u16::from(code.byte(0x4025c4, &[0x66, 0x83, 0xf8])?);
            let replace = u16::try_from(code.word(0x4025d1, &[0xb9])?)?;
            ensure!(hide > 0 && hide < replace, "invalid Vidarr weapon timings");
            let reduction = code.byte(0x4024cb, &[0x66, 0xc1, 0xfe])?;
            let hold_ticks = code.word(0x402573, &[0x81, 0xba, 0xe0, 0x90, 0, 0])?;
            // Slash and thrust use matching arithmetic shifts. The HP floor
            // stays at half health until the same rescue timer expires.
            ensure!(
                reduction == code.byte(0x4024e0, &[0x66, 0xc1, 0xfe])?
                    && code.0.slice(0x402567, 2)? == [0xd1, 0xf9]
                    && hold_ticks == code.word(0x402549, &[0x81, 0xba, 0xe0, 0x90, 0, 0])?,
                "inconsistent rescue modifiers"
            );
            policy.event_hp_hold = Some(resonance_content::battle_action::EventHpHold {
                hold_ticks,
                hp_floor_percent: 100 >> 1,
                attack_reduction_percent: 100u8.checked_shr(reduction.into()).unwrap_or(0),
            });
            policy.behavior = Some(EnemyBehavior::ReplaceWeapon {
                action: code.byte(0x4025b4, &[0x80, 0xbe, 0xc4, 0x17, 0, 0])?,
                hide_at: hide - 1,
                replace_at: replace - 1,
                source: code.masked_slot(0x402605, &[0x80, 0xc9])?,
                destination: code.masked_slot(0x4025ca, &[0x80, 0x8e, 0x11, 0x18, 0, 0])?,
                disabled_action: 0,
            });
        }
        (0x4064c0, _) => {
            use resonance_content::menu_data::Element;
            // Three tests each clear two affinities. The final test requires all
            // three flags and clears the neutral response at metadata byte one.
            let base = code.word(0x4b3533, &[0x8a, 0x8c, 0x18])?;
            let element = |at| -> Result<Element> {
                let field = code.byte(at, &[0x88, 0x4f])?;
                ensure!((2..=9).contains(&field), "invalid Mithos affinity");
                Ok(Element::ALL[usize::from(field - 2)])
            };
            let mut flags = Vec::new();
            for (test, opcode, mask, clear) in [
                (0x4064df, [0x84, 0x90], 0x4064dd, 0x4064ea),
                (0x4064f3, [0xf6, 0x80], 0x4064f9, 0x4064ff),
                (0x406508, [0xf6, 0x80], 0x40650e, 0x406514),
            ] {
                let field = code.word(test, &opcode)?;
                let mask = code.0.byte(mask)?;
                ensure!(
                    field >= base
                        && field - base <= u32::from(u16::MAX) / 8
                        && mask.is_power_of_two(),
                    "invalid Mithos event flag"
                );
                let flag = u16::try_from((field - base) * 8 + mask.trailing_zeros())?;
                flags.push(flag);
                policy.normalize_affinities.push(AffinityNormalization {
                    flags: vec![flag],
                    elements: vec![element(clear)?, element(clear + 6)?],
                    neutral: false,
                });
            }
            policy.normalize_affinities.push(AffinityNormalization {
                flags,
                elements: Vec::new(),
                neutral: true,
            });
        }
        (0x401300, _) => {
            if id == u16::from(code.byte(0x40130d, &[0x66, 0x83, 0xf9])?) {
                // This callback sets the hidden mask only on even spawns.
                visibility = WeaponVisibility::Alternating;
                mask = code.byte(0x40131c, &[0x80, 0x88, 0x11, 0x18, 0, 0])?;
            } else if u32::from(id) == code.word(0x401323, &[0xba])? {
                policy.fixed_hp = Some(code.word(0x401330, &[0xb9])?);
            }
        }
        (0x403110, _) => {
            // The first two branches hide carried models as well as scaling
            // bones. The third only changes the skeleton.
            let names: &[u32] = if u32::from(id) == code.word(0x403133, &[0xb9])? {
                mask = code.byte(0x4031cf, &[0x80, 0x8f, 0x11, 0x18, 0, 0])?;
                &[0x403152, 0x40317a, 0x4031a4]
            } else if u32::from(id) == code.word(0x4031db, &[0xb9])? {
                mask = code.byte(0x40326e, &[0x80, 0x8f, 0x11, 0x18, 0, 0])?;
                &[0x4031f1, 0x403219, 0x403243]
            } else if u32::from(id) == code.word(0x40327a, &[0xb9])? {
                &[0x403290, 0x4032b8, 0x4032e2, 0x40330c, 0x403336]
            } else {
                anyhow::bail!("unknown guardian model-parts owner");
            };
            let wing_scale = code.load(0x403116)?;
            let mut bone_scales = Vec::new();
            for (i, &at) in names.iter().enumerate() {
                let name = code.0.text(code.word(at, &[0x68])?)?;
                bone_scales.push((name.to_owned(), if i == 0 { wing_scale } else { 0. }));
            }
            policy.behavior = Some(EnemyBehavior::ModelParts { bone_scales });
        }
        (_, 0x401900) => {
            // Copy one motion over walk, then clear RUN_APPROACH in every choice.
            let walk = code.byte(0x401930, &[0x8d, 0x70])?;
            ensure!(
                walk.is_multiple_of(76) && code.0.slice(0x401950, 3)? == [0x83, 0x20, 0xbf],
                "Botta walk override changed"
            );
            policy.walk_override = Some(EnemyWalkOverride {
                hp_percent: code.hp_percent(0x40191e)?,
                speed: code.load(0x401965)?,
                motion_alias: (u16::from(walk / 76), code.motion(0x40192a, &[0x8d, 0xb8])?),
            });
            // The cast check runs independently of the walk change.
            if u32::from(id) == code.word(0x401975, &[0xb9])? {
                ensure!(
                    code.0.slice(0x4019a7, 6)? == [0x33, 0xc9, 0x66, 0x89, 0x48, 0x56],
                    "Botta casting override changed"
                );
                policy.cast_override = Some(resonance_content::battle_action::EnemyCastOverride {
                    minimum_difficulty: code.byte(0x401989, &[0x80, 0xba, 0x51, 2, 0, 0])?,
                    allies_remaining: code.byte(0x401999, &[0x3c])?,
                    base_ticks: 0, // Botta skips the base casting delay.
                });
            }
        }
        (0x402140, _) => {
            policy.behavior = Some(EnemyBehavior::CarriedAnimationRate {
                slot: WeaponSlot(0),
                rate: code.load(0x402146)?,
            });
        }
        (init, update) => {
            if init == 0x404660 {
                mask = code.byte(0x40469d, &[0x80, 0x8f, 0x11, 0x18, 0, 0])?;
            }
            policy.behavior = behavior(code, update, id, action_count)?;
        }
    }
    Ok(Decoded {
        actions: EnemyActions {
            policy,
            rows: Vec::with_capacity(action_count),
        },
        weapon_visibility: (0..8)
            .filter(|&slot| mask & (1 << slot) != 0)
            .map(|slot| (slot, visibility))
            .collect(),
    })
}

fn behavior(
    code: Callback<'_>,
    update: u32,
    id: u16,
    action_count: usize,
) -> Result<Option<EnemyBehavior>> {
    Ok(Some(match update {
        0x402230 | PLANTIX => {
            // Both callbacks replace the common motions and advance the choice
            // pointer by the size of the first group of actions.
            let kilia = update == 0x402230;
            let (start, copy, advance, count, register) = if kilia {
                (0x402204, 0x4022a9, 0x4022d7, 0x4022de, 0x42)
            } else {
                (0x403f65, 0x404199, 0x4041bb, 0x4041c2, 0x40)
            };
            let first = code.byte(start, &[0xc6, 0x41, 0x19])?;
            let last = code.byte(count, &[0xc6, register, 0x19])?;
            let offset = code.motion(copy, &[0x8d, 0xbc, 0x01])?;
            let motion_count = code.motion(copy + 0x18, &[0x3d])?;
            let motion_aliases = (0..motion_count)
                .map(|clip| (clip, clip + offset))
                .collect();
            ensure!(
                code.word(advance, &[0x81, 0x43, 0x50])? as usize
                    == usize::from(first) * size_of::<Choice>()
                    && first > 0
                    && last > 0
                    && usize::from(first) + usize::from(last) == action_count,
                "unsupported enemy stage transition"
            );
            let initial_actions = 0..first;
            let final_actions = first..u8::try_from(action_count)?;
            if kilia {
                let table = code.word(0x4021d0, &[0x8b, 0x04, 0xb5])?;
                let count = usize::from(code.byte(0x4021fc, &[0x83, 0xfe])?);
                let bones = code.0.slice(table, count * 4)?;
                let revealed_bones = (0..count)
                    .map(|i| Ok(code.0.text(word(bones, i * 4)?)?.to_owned()))
                    .collect::<Result<_>>()?;
                EnemyBehavior::Transformation {
                    reveal_hp_percent: code.hp_percent(0x4022f4)?,
                    reveal_armor: Some(code.byte(0x402360, &[0xc6, 0x81, 0x27, 1, 0, 0])?),
                    revealed_bones,
                    airborne_hp_percent: code.hp_percent(0x40225d)?,
                    airborne_recover_in_air: resonance_importer::decode_profile_traits(
                        code.word(0x402283, &[0x81, 0x48, 0x5c])?,
                        0,
                    )
                    .recover_in_air,
                    airborne_walk_speed: code.load(0x4022cb)?,
                    airborne_motions: motion_aliases,
                    hover_height: code.load(0x402276)?,
                    initial_actions,
                    final_actions,
                }
            } else {
                let clear = |at| code.word(at, &[0x81, 0x60, 0x5c]);
                let removed = resonance_importer::decode_profile_traits(
                    !(clear(0x404167)? & clear(0x404171)? & clear(0x40417b)?),
                    0,
                );
                EnemyBehavior::HealthStage {
                    hp_percent: code.hp_percent(0x40415f)?,
                    motion_aliases,
                    release: resonance_content::battle_action::StageRelease {
                        turning: removed.turning_disabled,
                        pushing: removed.push_immovable,
                        unison: removed.immune_to_unison,
                    },
                    initial_station: EnemyStation {
                        position: [code.load(0x403fb0)?, 0., 0.],
                        heading: code.heading(0x403fca)?,
                    },
                    initial_actions,
                    final_actions,
                }
            }
        }
        0x402b20 => {
            let side = code.load(0x402b54)?;
            EnemyBehavior::ThreeStations {
                action: code.byte(0x402baf, &[0x80, 0xb9, 0xc4, 0x17, 0, 0])?,
                rearm_ticks: code.word(0x402b4c, &[0xbe])?,
                change_at: code.age(0x402bb8, 0xb9)?,
                stations: [
                    EnemyStation {
                        position: [code.load(0x402b35)?, 0., 0.],
                        heading: code.heading(0x402b7e)?,
                    },
                    EnemyStation {
                        position: [side, 0., code.load(0x402b64)?],
                        heading: code.heading(0x402b87)?,
                    },
                    EnemyStation {
                        position: [side, 0., code.load(0x402b75)?],
                        heading: code.heading(0x402b93)?,
                    },
                ],
            }
        }
        ABYSSION => {
            // The action byte is a zero-based choice index. Steam decrements it
            // before indexing the switch. Row zero and the default hide both arms.
            let count = usize::from(code.byte(0x4061a8, &[0x83, 0xf8])?) + 1;
            let table = code.word(0x4061b1, &[0x0f, 0xb6, 0x80])?;
            let cases = code.0.slice(table, count)?;
            // Keep the groups in switch order. Melee contacts use the selected
            // weapon's markers as well as its visible model.
            let weapon = |at| -> Result<_> {
                let slot = WeaponSlot(code.byte(at, &[0x6a])?);
                let model = match code.0.slice(at + 2, 2)? {
                    [0xb0, model] => *model,
                    [0x32, 0xc0] => 0, // Implicit model zero.
                    _ => anyhow::bail!("unknown weapon selection at {at:#x}"),
                };
                Ok((model, slot))
            };
            let groups = vec![
                vec![weapon(0x40622a)?],
                vec![weapon(0x406257)?, weapon(0x406265)?],
                vec![weapon(0x4061c8)?],
                vec![weapon(0x4061fc)?, weapon(0x40620a)?],
            ];
            let mut actions = vec![None; action_count];
            for (slot, &case) in actions.iter_mut().skip(1).zip(cases) {
                *slot = (usize::from(case) < groups.len()).then_some(case);
            }
            EnemyBehavior::ActionWeapons {
                groups,
                actions,
                idle_group: None,
                effect: u16::from(code.byte(0x4063b2, &[0x6a])?),
                anchors: vec![code.anchor(0x40634f)?, code.anchor(0x4063da)?],
                drop_on_hurt: None,
            }
        }
        SELES => {
            let first = [code.byte(0x40429d, &[0x3c])?, code.byte(0x4042a1, &[0x3c])?];
            let second = [code.byte(0x404295, &[0x3c])?, code.byte(0x404299, &[0x3c])?];
            let mut actions = vec![Some(0); action_count];
            for (group, rows) in [(1, first), (2, second)] {
                for row in rows {
                    *actions
                        .get_mut(usize::from(row))
                        .context("missing Seles attack")? = Some(group);
                }
            }
            EnemyBehavior::ActionWeapons {
                groups: [
                    0,
                    code.byte(0x4042b8, &[0xb0])?,
                    u8::try_from(code.word(0x404338, &[0xc7, 0x47, 0x10])?)?,
                ]
                .map(|model| vec![(model, WeaponSlot(0)), (1, WeaponSlot(1))])
                .into(),
                actions,
                idle_group: Some(0),
                effect: u16::from(code.byte(0x40459a, &[0x6a])?),
                anchors: vec![code.anchor(0x40453e)?],
                drop_on_hurt: Some(WeaponDrop {
                    slot: WeaponSlot(code.anchor(0x404442)?),
                    hp_percent: code.hp_percent(0x4043f3)?,
                    upward_speed: code.load(0x404216)?,
                    gravity: -code.double(0x4043bf, &[0xdc, 0x25])?,
                    pitch: -90.,
                }),
            }
        }
        // Yggdrasill's shared update tests the monster ID before choosing
        // between a timed retreat and a permanent low-HP recoil change.
        0x404900
            if [code.word(0x40490e, &[0xb9])?, code.word(0x404926, &[0xba])?]
                .contains(&u32::from(id)) =>
        {
            EnemyBehavior::Retreat {
                hp_percent: code.hp_percent(0x404971)?,
                after_ticks: code.word(0x404976, &[0x81, 0xb9, 0xe0, 0x90, 0, 0])?,
            }
        }
        0x404900 | MITHOS => {
            let at = if update == MITHOS { 0x405dee } else { 0x404943 };
            let flags = code.word(at + 8, &[0x81, 0x48, 0x5c])?
                | code.word(at + 18, &[0x81, 0x48, 0x5c])?;
            let traits = resonance_importer::decode_profile_traits(flags, 0);
            EnemyBehavior::HealthRecoil {
                hp_percent: code.hp_percent(at)?,
                knockdown_immune: traits.knockdown_immune,
                clear_pending_on_hit: traits.clear_pending_on_hit,
            }
        }
        _ => return Ok(None),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enemy_scene_and_minimum_ally_flags_become_shared_predicates() -> Result<()> {
        let mut row = [0; 72];
        row[51] = 2;
        let decoded = predicates(&row, 0x41000)?;
        assert_eq!(
            decoded,
            vec![
                EnemyPredicate::AlliesAtLeast(2),
                EnemyPredicate::SceneAvailable
            ]
        );
        row[51] = 255;
        assert!(predicates(&row, 0x1000).is_err());
        Ok(())
    }
}
