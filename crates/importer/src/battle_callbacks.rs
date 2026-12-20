//! Executable-owned launch callbacks normalized to ordinary martial events.
use crate::{battle_party_native::HitRules, package::scene_member, prelude::*};
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    battle_action::ActionHit,
    battle_martial::{Attack, Presentation, gameplay_tick},
    battle_normal::Event,
    battle_projectile::{DamageKind, Projectile, ProjectileOrigin},
};
use schedule::Callback;
pub(crate) use schedule::calls;
mod finishers;
mod guardian_field;
mod schedule;
mod seals;

/// Read an immediate only after matching the complete instruction and
/// claiming its full encoded width from initialized image data.
#[derive(Clone, Copy)]
pub(crate) struct Instructions<'a>(pub &'a PeImage, pub &'static str);

impl Instructions<'_> {
    pub fn operand<const N: usize>(self, at: u32, opcode: &[u8]) -> Result<[u8; N]> {
        let bytes = self.0.slice(at, opcode.len() + N)?;
        let value = bytes
            .strip_prefix(opcode)
            .with_context(|| format!("{} changed at {at:#x}", self.1))?;
        Ok(value.try_into()?)
    }

    pub fn byte(self, at: u32, opcode: &[u8]) -> Result<u8> {
        let [value] = self.operand(at, opcode)?;
        Ok(value)
    }

    pub fn word(self, at: u32, opcode: &[u8]) -> Result<u32> {
        Ok(u32::from_le_bytes(self.operand(at, opcode)?))
    }
}

/// Steam takes the upper 32 bits of the product before the final right shift.
pub(crate) fn luck_divisor(multiplier: u32, shift: u8) -> Result<u16> {
    (multiplier > 0 && shift < 32).require("invalid luck division")?;
    Ok((1u64 << (32 + shift))
        .div_ceil(u64::from(multiplier))
        .try_into()?)
}

pub(crate) fn toss_hammer(menu: &crate::text::Menu<'_>) -> Result<String> {
    let title = menu.word(0x86bdcc + (menu.slot - 1) * 12)?;
    menu.bank.plain(title, encoding_rs::WINDOWS_1252)
}

/// Publish the already timed track once. Translating just its notice slots
/// keeps enemy blend holds, filtered callbacks and alternate tracks intact.
pub(crate) fn publish_action(
    job: Import<'_>,
    key: &resonance_content::action::Key,
    member: u16,
    execution: resonance_content::action::Execution,
) -> Result<()> {
    let library = job.output;
    use resonance_content::{
        action::{Definition, Execution},
        battle_action::{EnemyEvent, EnemyExecution},
    };

    fn notices(execution: &mut Execution) -> Vec<&mut String> {
        match execution {
            Execution::Technique {
                track, alternates, ..
            } => std::iter::once(track.as_mut())
                .chain(alternates.values_mut())
                .flat_map(|row| row.presentation.iter_mut().flatten())
                .filter_map(|(_, event)| match event {
                    Presentation::Notice { text, .. } => Some(text),
                    _ => None,
                })
                .collect(),
            Execution::Enemy { track } => {
                let EnemyExecution::Attack(attack) = track.as_mut() else {
                    return Vec::new();
                };
                attack
                    .events
                    .iter_mut()
                    .filter_map(|(_, event)| match event {
                        EnemyEvent::SkillPresentation {
                            event: Presentation::Notice { text, .. },
                            ..
                        } => Some(text),
                        _ => None,
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    let mut action = Definition {
        motions: Default::default(),
        execution,
    };
    library.publish(key, &action)?;
    let count = notices(&mut action.execution).len();
    if count == 0 {
        return Ok(());
    }

    // Only Toss Hammer uses the lucky alternate's independent title table.
    let mut titles = Vec::new();
    if let Execution::Technique { track, .. } = &action.execution
        && track.lucky_alternate.is_some()
    {
        titles.push(None);
    } else {
        let callback = Callback::read(job.source.image(), member)?;
        let enemy = matches!(action.execution, Execution::Enemy { .. });
        for (index, notice) in callback.notices()?.iter().enumerate() {
            if !enemy || !notice.party_only {
                titles.push(Some((callback.descriptor, index.try_into()?)));
            }
        }
    }
    (titles.len() == count).require_with(|| format!("unexpected notice count for {key}"))?;
    let base = serde_json::to_value(&action)?;
    for language in crate::Language::ALL.into_iter().skip(1) {
        let translated = job.source.localized(language);
        let menu = translated.menu()?;
        for (text, title) in notices(&mut action.execution).into_iter().zip(&titles) {
            *text = match *title {
                Some((descriptor, index)) => menu.handler_caption(descriptor, index)?,
                None => toss_hammer(&menu)?,
            };
        }
        crate::translations::publish_json(
            language,
            library,
            &key.entry_path(),
            &base,
            &serde_json::to_value(&action)?,
        )?;
    }
    Ok(())
}

/// The same callbacks run on enemies with their own pose tracks. Keep raw
/// callback ages here so the enemy compiler applies those blend holds once.
pub(crate) fn enemy_finisher(
    image: &PeImage,
    catalogue: &crate::battle_martial::Catalogue,
    member: u16,
    enemy: u16,
) -> Result<Vec<(u16, resonance_content::battle_action::EnemyEvent)>> {
    use resonance_content::battle_action::EnemyEvent;
    if !matches!(member, 140 | 148 | 151 | 152) {
        return Ok(Vec::new());
    }
    let script = Callback::read(image, member)?;
    let (portrait, image, line) = script.portrait(Some(enemy))?;
    let (attack, _, _) = catalogue.enemy(member)?;
    let mut events = Vec::new();
    let mut ages = script.launches()?.into_iter();
    for (_, event) in &attack.events {
        let next = match event {
            Event::EmitProjectile {
                definition,
                hit,
                feedback,
            } => (
                ages.next().context("extra finisher projectile")?.age,
                EnemyEvent::SkillProjectile {
                    skill: None,
                    definition: definition.clone(),
                    hit: hit.clone(),
                    feedback: feedback.clone(),
                },
            ),
            Event::Command(command @ (Op::TransitionProtection(_) | Op::ActionScene { .. })) => {
                (0, EnemyEvent::Command(command.clone()))
            }
            _ => continue,
        };
        events.push(next);
    }
    ages.next()
        .is_none()
        .require("missing finisher projectile")?;
    if let Some(line) = line {
        events.push((
            portrait,
            EnemyEvent::SkillVoice(crate::battle_voices::sound(line)?),
        ));
    }
    let mut notices = script.notices()?.into_iter();
    for (at, event) in attack
        .presentation
        .as_ref()
        .context("missing finisher presentation")?
    {
        let (at, event) = match event {
            Presentation::Notice { .. } => {
                let notice = notices.next().context("extra finisher notice")?;
                if notice.party_only {
                    continue;
                }
                (notice.age, event.clone())
            }
            Presentation::Cutin {
                duration,
                hold_ticks,
                ..
            } => (
                portrait,
                Presentation::Cutin {
                    image,
                    costume_images: Default::default(),
                    duration: *duration,
                    hold_ticks: *hold_ticks,
                },
            ),
            // Both initializers use the first skill effect. Sword swaps, bone
            // effects and the second Holy Binds effect are party-only.
            _ if *at == 0 => (0, event.clone()),
            _ => continue,
        };
        events.push((at, EnemyEvent::SkillPresentation { skill: None, event }));
    }
    Ok(events)
}

pub(crate) fn attach(
    source: &Source,
    member: u16,
    mut rules: HitRules<'_>,
    projectiles: &[u8],
    attack: &mut Attack,
    holds: &[(u16, u8)],
) -> Result<()> {
    // A callback addresses the stored hit table directly, without the
    // variant stream's alias for martial effects.
    rules.martial = false;
    let script = || Callback::read(source.image(), member);
    let first_event = attack.events.len();
    match member {
        51 => grand_fall(source, &script()?, rules, attack)?,
        63..=73 | 77 | 80 => seals::attach(&script()?, rules, projectiles, attack)?,
        150 => guardian_field::attach(&script()?, rules, attack)?,
        140 | 146..=148 | 151 | 152 => finishers::attach(source, &script()?, rules, attack)?,
        _ => return Ok(()),
    }
    // A model-dependent sequence (Falcon's Crest) keeps its raw clocks
    // until playback. Otherwise apply blend holds once to every callback
    // event. The initial scene setup runs before the first pose blend.
    if !attack.blend_timing {
        let events = attack.events[first_event..].iter_mut().map(|(age, _)| age);
        let presentation = attack.presentation.iter_mut().flatten().map(|(age, _)| age);
        for age in events
            .chain(presentation)
            .chain(attack.callbacks.releases_mut())
        {
            if *age > 0 {
                *age = gameplay_tick(*age, 0, holds)?;
            }
        }
    }
    attack.events.sort_by_key(|(at, _)| *at);
    Ok(())
}

/// Guardian Field and sword swaps play their cues at the actor's position.
/// Both specify the sound priority before the cue ID.
fn positional_sound(args: &[u8]) -> Result<Event> {
    Ok(Event::Sound {
        cue: crate::audio_effects::id(word(args, 9)?.try_into()?)?,
        priority: args[1],
    })
}

fn skill_package(source: &Source, member: u16) -> Result<Vec<u8>> {
    let image = source.image();
    let (_, row) = crate::techniques::technique_rows(image)?
        .find(|(_, row)| row.starts_with(&member.to_le_bytes()))
        .context("missing stored skill")?;
    let slot = word(row, 0x58)?
        .checked_add(1)
        .context("invalid skill slot")?;
    let name = image.pointer(0x8e98a8 + slot * 4)?;
    source.require(name)
}

/// Create a stationary hit cylinder that stays active after contact.
pub(crate) fn stationary_pulse(lifetime: u32, radius: f32, height: f32, y: f32) -> Projectile {
    use resonance_content::battle_projectile::{Contact, Effect, HitShape, RecoilDirection};
    Projectile {
        lifetime: Some(lifetime),
        velocity: [0.; 3],
        acceleration: [0.; 3],
        clamp_ground: false,
        active: None,
        motion: Default::default(),
        contact: Contact {
            shape: HitShape::Cylinder,
            bypass_guard: false,
            hit: RecoilDirection::AwayFromOwner,
            radius,
            height,
            survives_contact: true,
            ..Contact::default()
        },
        shadow: None,
        bindings: resonance_content::battle_projectile::NativeBindings {
            spawn_offset: [0., y, 0.],
            birth_effect: Effect { bank: 0, member: 0 },
            ground_effect: Effect { bank: 0, member: 0 },
            trail_effect: Effect { bank: 0, member: 0 },
            trail_interval: None,
            unsupported_reason: None,
        },
    }
}

fn projectile(image: &PeImage, row: &crate::battle_projectiles::Template) -> Result<Projectile> {
    let reset_scale = image.finite_double(0x882b38, "invalid projectile reset scale")?;
    let mut definition = crate::battle_projectiles::scene_record(row, reset_scale)?;
    if let Some(reason) = &definition.bindings.unsupported_reason {
        bail!("unsupported callback projectile: {reason}");
    }
    // The callback resolves both effects from the stored skill's bank.
    definition.bindings.birth_effect.bank = 2;
    definition.bindings.trail_effect.bank = 2;
    Ok(definition)
}

fn projectile_hit(rules: HitRules<'_>, index: u8, row: &[u8]) -> Result<ActionHit> {
    let kind = crate::battle_party_native::damage_kind(row[17])?;
    rules.decode(index, kind, row[19])
}

fn grand_fall(
    source: &Source,
    callback: &Callback<'_>,
    rules: HitRules<'_>,
    attack: &mut Attack,
) -> Result<()> {
    let image = callback.image;
    let code = callback.code;
    let call = callback
        .calls(0x48ca80)
        .next()
        .context("missing Grand Fall launch")?;
    let age = callback.age(call)?;
    // Grand Fall replaces the target's Y coordinate with the drop height
    // before selecting a projectile from the stored skill's bank.
    let op = code[..call]
        .windows(6)
        .rfind(|w| w[..2] == [0x8d, 0x83])
        .context("missing Grand Fall projectile selector")?;
    let offset = word(op, 2)? as usize;
    let height = code[..call]
        .windows(6)
        .find(|w| w[..2] == [0xd9, 0x05])
        .context("missing Grand Fall height")?;
    let package = skill_package(source, 51)?;
    let projectiles = scene_member(&package, 0x18c)?.context("missing Grand Fall projectiles")?;
    let row =
        crate::le::chunk::<400>(projectiles, offset).context("missing Grand Fall projectile")?;
    let mut definition = projectile(image, row).context("Grand Fall projectile")?;
    definition.motion.origin = ProjectileOrigin::TargetFloor;
    definition.bindings.spawn_offset[1] += image.float(word(height, 2)?)?;
    let hit = projectile_hit(rules, 0, row)?;
    attack.events.push((
        age,
        Event::EmitProjectile {
            definition: Box::new(definition),
            hit,
            feedback: None,
        },
    ));
    Ok(())
}

/// The callback selects the first martial rule for projectile one. The skill
/// bank also contains a separate contact for projectile zero.
pub(crate) fn grand_fall_hit(bytes: &[u8], row: &[u8]) -> Result<ActionHit> {
    let rules = le::section(bytes, 0, "missing Grand Fall hit rules")?;
    let kind = crate::battle_party_native::damage_kind(row[17])?;
    crate::battle_party_native::HitRules::local(rules).record(0, kind, row[19])
}
