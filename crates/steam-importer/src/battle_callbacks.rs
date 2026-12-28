//! Executable-owned launch callbacks normalized to ordinary martial events.
use crate::{battle_scenes, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::ActionHit,
    battle_martial::{Attack, Presentation, gameplay_tick},
    battle_normal::Event,
    battle_projectile::{DamageKind, Projectile, ProjectileOrigin},
};
mod finishers;
mod guardian_field;
mod schedule;
mod seals;
use schedule::Callback;

/// Steam takes the upper 32 bits of the product before the final right shift.
pub(crate) fn luck_divisor(multiplier: u32, shift: u8) -> Result<u16> {
    ensure!(multiplier > 0 && shift < 32, "invalid luck division");
    Ok((1u64 << (32 + shift))
        .div_ceil(u64::from(multiplier))
        .try_into()?)
}

/// The same callbacks run on enemies with their own pose tracks. Keep raw
/// callback ages here so the enemy compiler applies those blend holds once.
pub(crate) fn enemy_finisher(
    image: &pe::Image,
    catalogue: &crate::battle_martial::Catalogue,
    member: u16,
    enemy: u16,
) -> Result<Vec<(u16, resonance_content::battle_action::EnemyEvent)>> {
    use crate::battle_martial::Binding;
    use resonance_content::battle_action::EnemyEvent;
    if !matches!(member, 140 | 148 | 151 | 152) {
        return Ok(Vec::new());
    }
    let script = Callback::read(image, member)?;
    let (portrait, image, line) = script.portrait(Some(enemy))?;
    let binding = Binding::enemy(member);
    let attack = catalogue.variant(binding)?;
    let skill = catalogue
        .bindings
        .iter()
        .find(|(_, roles)| roles.values().any(|row| *row == binding))
        .map(|(&skill, _)| skill)
        .context("enemy finisher has no stored skill")?;
    let skill = crate::techniques::logical_key(skill.into())?;
    let mut events = Vec::new();
    let mut ages = script.launches()?.into_iter();
    let callback = |event| EnemyEvent::AuthoredCallback {
        skill: skill.clone(),
        event: Box::new(event),
    };
    for (_, event) in &attack.events {
        let at = match event {
            Event::EmitProjectile { .. } => ages.next().context("extra finisher projectile")?.age,
            Event::TransitionProtection(_) | Event::ActionScene { .. } => 0,
            _ => continue,
        };
        events.push((at, callback(event.clone())));
    }
    ensure!(ages.next().is_none(), "missing finisher projectile");
    if let Some(line) = line {
        events.push((
            portrait,
            callback(Event::Voice(crate::battle_voices::sound(line)?)),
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
        events.push((
            at,
            EnemyEvent::SkillPresentation {
                skill: skill.clone(),
                event,
            },
        ));
    }
    Ok(events)
}

pub(crate) fn attach(
    source: &Source,
    text: &crate::text::Bank,
    member: u16,
    bytes: &[u8],
    projectiles: &[u8],
    attack: &mut Attack,
) -> Result<()> {
    let image = source.executable.as_ref();
    let first_event = attack.events.len();
    let first_launch = attack.launches.len();
    match member {
        51 => grand_fall(source, image, bytes, attack)?,
        63..=73 | 77 | 80 => seals::attach(image, member, bytes, projectiles, attack)?,
        150 => guardian_field::attach(image, bytes, attack)?,
        140 | 146..=148 | 151 | 152 => {
            finishers::attach(source, image, text, member, bytes, attack)?
        }
        _ => return Ok(()),
    }
    // A model-dependent sequence (Falcon's Crest) keeps its raw clocks
    // until playback. Otherwise apply blend holds once to every callback
    // event. The initial scene setup runs before the first pose blend.
    if attack.pose_sequence.is_none() {
        let holds = pose_holds(bytes)?;
        let events = attack.events[first_event..].iter_mut().map(|(age, _)| age);
        let presentation = attack.presentation.iter_mut().flatten().map(|(age, _)| age);
        let launches = attack.launches[first_launch..]
            .iter_mut()
            .map(|launch| &mut launch.at);
        for age in events.chain(presentation).chain(launches) {
            if *age > 0 {
                *age = gameplay_tick(*age, 0, &holds)?;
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
        cue: pe::word(args, 9)?.try_into()?,
        priority: args[1],
    })
}

fn skill_package(source: &Source, image: &pe::Image, member: u16) -> Result<Vec<u8>> {
    let (_, row) = crate::techniques::technique_rows(image)?
        .find(|(_, row)| row.starts_with(&member.to_le_bytes()))
        .context("missing stored skill")?;
    let slot = pe::word(row, 0x58)?
        .checked_add(1)
        .context("invalid skill slot")?;
    let name = image.text(pe::word(image.slice(0x8e98a8 + slot * 4, 4)?, 0)?)?;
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
            repeat_limit: 0,
            shape: HitShape::Cylinder,
            recoil_direction: RecoilDirection::AwayFromOwner,
            radius,
            height,
            growth: [0.; 2],
            offset: [0.; 3],
            survives_contact: true,
            clashes: false,
            bypass_guard: false,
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

fn projectile(image: &pe::Image, row: &[u8]) -> Result<Projectile> {
    let reset_scale = image.double_as_float(0x882b38)?;
    ensure!(reset_scale.is_finite(), "invalid projectile reset scale");
    let mut definition = resonance_importer::battle_projectiles::scene_record(row, reset_scale)?;
    if let Some(reason) = &definition.bindings.unsupported_reason {
        anyhow::bail!("unsupported callback projectile: {reason}");
    }
    // The callback resolves both effects from the stored skill's bank.
    definition.bindings.birth_effect.bank = 2;
    definition.bindings.trail_effect.bank = 2;
    Ok(definition)
}

fn projectile_hit(rules: &[u8], index: u8, row: &[u8]) -> Result<ActionHit> {
    let kind = resonance_importer::battle_party_native::damage_kind(row[17])?;
    resonance_importer::battle_party_native::hit_rule(rules, index, kind, row[19])
}

fn pose_holds(bytes: &[u8]) -> Result<Vec<(u16, u8)>> {
    let poses = bytes
        .get(pe::word(bytes, 8)? as usize..pe::word(bytes, 12)? as usize)
        .context("missing callback poses")?;
    let mut holds = Vec::new();
    for row in poses.chunks_exact(12) {
        let at = pe::half(row, 0)? as i16;
        if at == -2 {
            break;
        }
        if at >= 0 && row[2] < 254 {
            holds.push((at as u16, row[3]));
        }
    }
    Ok(holds)
}

fn grand_fall(source: &Source, image: &pe::Image, bytes: &[u8], attack: &mut Attack) -> Result<()> {
    let callback = Callback::read(image, 51)?;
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
    let offset = pe::word(op, 2)? as usize;
    let height = code[..call]
        .windows(6)
        .find(|w| w[..2] == [0xd9, 0x05])
        .context("missing Grand Fall height")?;
    let package = skill_package(source, image, 51)?;
    let projectiles =
        battle_scenes::member(&package, 0x18c)?.context("missing Grand Fall projectiles")?;
    let row = projectiles
        .get(offset..offset + 400)
        .context("missing Grand Fall projectile")?;
    let mut definition = projectile(image, row).context("Grand Fall projectile")?;
    definition.motion.origin = ProjectileOrigin::TargetFloor;
    definition.bindings.spawn_offset[1] += image.float(pe::word(height, 2)?)?;
    let hit = grand_fall_hit(bytes, row)?;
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
    let rules = bytes
        .get(pe::word(bytes, 0)? as usize..pe::word(bytes, 4)? as usize)
        .context("missing Grand Fall hit rules")?;
    projectile_hit(rules, 0, row)
}
