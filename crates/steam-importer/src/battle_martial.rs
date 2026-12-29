//! Read Steam martial action members and bind the party techniques that select them.
use crate::{audio_effects, package::Package, pe, source::Source, techniques};
use anyhow::{Context, Result};
use resonance_content::{
    action::{Execution, TechniqueTrack, WeaponModel},
    arte::elemental,
    battle_action::ActionHit,
    battle_martial::{Attack, HammerPattern, LandingKind, Presentation},
    battle_normal::Event,
    battle_voice::Sound,
};
use std::{borrow::Cow, collections::BTreeMap};
use symphonia_constants::{FIRST_SPELL_ACTION, MartialActionId, PartyCharacterId, TechniqueId};
mod actions;
mod landing;

// Each added Steam member has a single track. Some replace existing technique
// rows, so their row numbers cannot identify behavior.
const STEAM_ACTIONS: std::ops::RangeInclusive<u16> = 146..=152;

// These callbacks use dedicated tracks whose hit rows already carry the element.
const ICE_HAMMER_TRACK: u8 = 1;
const RISING_PHOENIX_TRACK: u8 = 2;

/// Temporary Steam selectors shared by the party and enemy converters.
pub(crate) struct Catalogue {
    tracks: BTreeMap<Binding, Attack>,
    pub(crate) bindings: BTreeMap<u16, BTreeMap<u8, Binding>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Binding {
    pub(crate) member: u16,
    variant: u8,
    /// The callback can supply a second timeline for the same pose track.
    elemental: bool,
}

impl Binding {
    pub(crate) fn enemy(member: u16) -> Self {
        Self {
            member,
            elemental: false,
            variant: u8::from(matches!(
                MartialActionId::try_from(member),
                Ok(MartialActionId::DemonFang
                    | MartialActionId::DoubleDemonFang
                    | MartialActionId::FierceDemonFang)
            )),
        }
    }
}

impl Catalogue {
    pub(crate) fn variant(&self, binding: Binding) -> Result<&Attack> {
        self.tracks.get(&binding).with_context(|| {
            format!(
                "missing common action {} variant {}",
                binding.member, binding.variant
            )
        })
    }
}

pub(crate) fn execution(
    catalogue: &Catalogue,
    id: u16,
    menu: &crate::text::Menu<'_>,
    audio: &crate::battle_audio::Audio<'_>,
) -> Result<Execution> {
    let Some(owners) = catalogue.bindings.get(&id) else {
        return Ok(Execution::Unavailable);
    };
    // The first owner supplies the default. The two knights sometimes use
    // different choreography, while all owners of Guardian share one track.
    let &binding = owners.values().next().context("missing technique owner")?;
    let publish = |binding| -> Result<TechniqueTrack> {
        catalogue.variant(binding)?.clone().try_map(
            |event| event.try_map(Ok, Ok, |cue| audio(Sound::Cue(cue)), audio, Ok, Ok, Ok),
            audio,
        )
    };
    let track = publish(binding)?;
    let mut variants = BTreeMap::new();
    for (&owner, &other) in owners {
        if other != binding {
            variants.insert(
                resonance_importer::authoring::source_key(PartyCharacterId::try_from(owner)?)?,
                publish(other)?,
            );
        }
    }

    // Only callback-selected siblings belong to this action. Other tracks
    // in the same source member can belong to entirely different artes.
    let mut alternates = BTreeMap::new();
    let alternate = |variant| publish(Binding { variant, ..binding });
    if let Some(choice) = track.lucky_alternate {
        let mut attack = alternate(choice.alternate)?;
        let title = menu.word(0x86bdcc + (menu.slot - 1) * 12)?;
        let text = menu.bank.plain(title, encoding_rs::WINDOWS_1252)?;
        attack
            .presentation
            .get_or_insert_default()
            .insert(0, (0, Presentation::Notice { text, duration: 90 }));
        alternates.insert(choice.alternate, attack);
    }
    if let Some(LandingKind::Dive { airborne, .. }) = track.landing.map(|landing| landing.kind) {
        alternates.insert(airborne, alternate(airborne)?);
    }
    let weapon_model = match id {
        // Ray Thrust, Ray Satellite and Grand Chariot launch projectiles
        // 6, 11 and 25. Their birth effects all use the current chakram.
        35..=39 | 50 => Some(WeaponModel::Techniques(0)),
        261 => Some(WeaponModel::Skill(14)), // Crimson Devastation's equipped axe.
        _ => None,
    };
    Ok(Execution::Technique {
        track: Box::new(track),
        variants,
        alternates,
        weapon_model,
    })
}

pub(crate) fn read(source: &Source) -> Result<Catalogue> {
    let image = source.executable.as_ref();
    let text = source.text()?;
    let usual = source.require("btlusual.pac")?;
    let package = Package::parse(&usual)?;
    let directory = Package::parse(package.member(8)?.context("missing martial directory")?)?;
    let primary = techniques::primary_actions(image)?;
    let variants = techniques::elemental::read(image)?;
    let input = actions::Recipes {
        elemental: &variants,
        projectiles: package.member(7)?.context("missing projectiles")?,
        image,
        reset_scale: image.double_as_float(0x882b38)?,
    };
    let mut prepared = BTreeMap::new();
    for index in 0..directory.len() {
        let id = u16::try_from(index)?;
        let Some(bytes) = directory.member(index)? else {
            continue;
        };
        // These unregistered members retain the original big-endian
        // directory. The PC action table has no dispatch entry for them.
        if (141..=145).contains(&id)
            && pe::word(image.slice(0x8e98d0 + u32::from(id) * 4, 4)?, 0)? == 0
            && bytes.starts_with(&128u32.to_be_bytes())
        {
            continue;
        }
        let tracks =
            actions::Tracks::read(id, bytes).with_context(|| format!("martial action {id}"))?;
        let technique = if STEAM_ACTIONS.contains(&id) {
            None
        } else {
            primary
                .get(&id)
                .copied()
                .map(TechniqueId::try_from)
                .transpose()?
        };
        for (variant, row) in tracks.variants.iter().enumerate() {
            if pe::half(row, 0)? == 0 {
                continue;
            }
            let mut attack = actions::prepare(technique, variant, &tracks, &input)
                .with_context(|| format!("martial action {id} variant {variant}"))?;
            crate::battle_callbacks::attach(
                source,
                text,
                id,
                bytes,
                input.projectiles,
                &mut attack,
            )
            .with_context(|| format!("martial callbacks {id} variant {variant}"))?;
            // These tracks suppress automatic contact ribbons. Some
            // supply their own trails, while others use no trails at all.
            attack.manual_trails = matches!(id, 132 | 134 | 135 | 140 | 148 | 149 | 151);
            let binding = Binding {
                member: id,
                variant: variant.try_into()?,
                elemental: false,
            };
            if id == MartialActionId::FierceDemonFang.raw() {
                let mut alternate = actions::grave_blade(&mut attack, variant, &tracks, &input)?;
                sounds(&mut alternate)?;
                prepared.insert(
                    Binding {
                        elemental: true,
                        ..binding
                    },
                    alternate,
                );
            }
            sounds(&mut attack)?;
            prepared.insert(binding, attack);
        }
    }
    let selectors = techniques::technique_rows(image)?
        .map(|(native, row)| Ok((native, pe::half(row, 0)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut bindings = BTreeMap::<u16, BTreeMap<u8, Binding>>::new();
    for list in techniques::learning_lists(image)? {
        let (owner, rows) = list?;
        for &native in rows {
            let member = *selectors
                .get(&u16::from(native))
                .context("missing martial selector")?;
            // Some unused prototypes occur in the learning lists but have
            // no action data. Never suppress errors on a populated track.
            if member >= FIRST_SPELL_ACTION || directory.member(usize::from(member))?.is_none() {
                continue;
            }
            let id = u16::try_from(techniques::logical_id(u32::from(native)))?;
            let variant =
                if STEAM_ACTIONS.contains(&member) || member == MartialActionId::Guardian.raw() {
                    0
                } else {
                    owner_variant(owner, primary[&member] != id)
                };
            let base = Binding {
                member,
                variant,
                elemental: false,
            };
            bindings.entry(id).or_default().insert(owner.raw(), base);
            for alternate in variants.iter().filter(|v| v.base == id && v.allows(owner)) {
                let binding = Binding {
                    member,
                    variant: match alternate.id {
                        elemental::ICE_HAMMER => ICE_HAMMER_TRACK,
                        elemental::RISING_PHOENIX => RISING_PHOENIX_TRACK,
                        _ => alternate.track.unwrap_or(variant),
                    },
                    elemental: member == MartialActionId::FierceDemonFang.raw(),
                };
                bindings
                    .entry(alternate.id)
                    .or_default()
                    .insert(owner.raw(), binding);
            }
        }
    }
    Ok(Catalogue {
        tracks: prepared,
        bindings,
    })
}

/// Enemy physical artes use the same member's hit table and recovery.
pub(crate) fn enemy_rules<'a>(member: u16, directory: &Package<'a>) -> Result<(Cow<'a, [u8]>, u8)> {
    let bytes = directory
        .member(usize::from(member))?
        .context("missing physical enemy arte")?;
    let tracks = actions::Tracks::read(member, bytes)?;
    let variant = usize::from(Binding::enemy(member).variant);
    let row = tracks
        .variants
        .get(variant)
        .context("missing physical enemy variant")?;
    let recovery = u8::try_from(pe::half(row, 2)?)?;
    Ok((tracks.rules, recovery))
}

/// Tracks shared with Lloyd put his variant before both knights.
fn owner_variant(owner: PartyCharacterId, shared: bool) -> u8 {
    match owner {
        PartyCharacterId::Zelos | PartyCharacterId::Kratos => {
            u8::from(shared) + u8::from(owner == PartyCharacterId::Kratos)
        }
        _ => 0,
    }
}

fn hit_sound(hit: &mut ActionHit) -> Result<()> {
    hit.sound = hit.sound.map(audio_effects::id).transpose()?;
    Ok(())
}

pub(crate) fn track_sounds(events: &mut [(u16, Event)]) -> Result<()> {
    for (_, event) in events {
        match event {
            Event::Sound { cue: sound, .. } => {
                *sound = audio_effects::id(*sound)?;
            }
            Event::Contact(contact) => hit_sound(&mut contact.hit)?,
            Event::Throw { hit, .. } => hit_sound(hit)?,
            Event::EmitProjectile { hit, feedback, .. } => {
                hit_sound(hit)?;
                audio_effects::map_projectile_feedback(feedback)?;
            }
            Event::Projectile { hit, feedback, .. } => {
                if let Some(hit) = hit {
                    hit_sound(hit)?;
                }
                audio_effects::map_projectile_feedback(feedback)?;
            }
            _ => (),
        }
    }
    Ok(())
}

fn sounds(attack: &mut Attack) -> Result<()> {
    track_sounds(&mut attack.events)?;
    for hit in attack.callback_hits.values_mut() {
        hit_sound(hit)?;
    }
    for pulse in &mut attack.shockwaves {
        hit_sound(&mut pulse.hit)?;
    }
    if let Some(burst) = &mut attack.contact_burst {
        hit_sound(&mut burst.hit)?;
    }
    if let Some(hammer) = &mut attack.hammer {
        hammer.impact_sound = audio_effects::id(hammer.impact_sound)?;
        hit_sound(&mut hammer.fallback.hit)?;
        for variant in &mut hammer.variants {
            hit_sound(&mut variant.projectile.hit)?;
        }
        if let HammerPattern::Ring { opening_hit, .. } = &mut hammer.pattern {
            hit_sound(opening_hit)?;
        }
    }
    if let Some(steal) = &mut attack.steal {
        track_sounds(&mut steal.success_events)?;
        if let Some(bonus) = &mut steal.bonus {
            hit_sound(&mut bonus.hit)?;
        }
    }
    Ok(())
}
