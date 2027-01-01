//! Read Steam martial action members and bind the party techniques that select them.
use crate::{
    battle_party_native::{HitRules, Streams},
    prelude::*,
};
use resonance_content::{
    action::{Execution, TechniqueTrack, WeaponModel},
    arte::elemental,
    battle_martial::{Attack, LandingKind, Presentation},
    battle_normal::Event,
    battle_voice::Sound,
};
use symphonia_constants::{FIRST_SPELL_ACTION, MartialActionId, PartyCharacterId, TechniqueId};
mod actions;
mod commands;
mod landing;

pub(crate) use commands::CommandSet;

// Each added Steam member has a single track. Some replace existing technique
// rows, so their row numbers cannot identify behavior.
const STEAM_ACTIONS: std::ops::RangeInclusive<u16> = 146..=152;

// These callbacks use dedicated tracks whose hit rows already carry the element.
const ICE_HAMMER_TRACK: u8 = 1;
const RISING_PHOENIX_TRACK: u8 = 2;

/// Keep the native member layout. One slot supplies the attack, its optional
/// elemental branch and the exact recovery used by enemy callbacks.
pub(crate) struct Catalogue {
    members: Vec<Option<Member>>,
}

struct Member {
    tracks: BTreeMap<u8, Track>,
    hits: Vec<[u8; 28]>,
}

struct Track {
    attack: Attack,
    alternate: Option<Box<Attack>>,
}

impl Catalogue {
    pub(crate) fn enemy(&self, member: u16) -> Result<(&Attack, HitRules<'_>, u8)> {
        use MartialActionId::*;
        let knight = matches!(
            MartialActionId::try_from(member),
            Ok(DemonFang | DoubleDemonFang | FierceDemonFang)
        );
        let record = lookup!(self.members[usize::from(member)] => "missing physical enemy arte")?
            .as_ref()
            .context("missing physical enemy arte")?;
        let track = lookup!(record.tracks[&u8::from(knight)] => "missing physical enemy variant")?;
        Ok((
            &track.attack,
            HitRules {
                rows: &record.hits,
                martial: true,
            },
            u8::try_from(track.attack.recovery)?,
        ))
    }
}

pub(crate) fn publish(
    job: Import<'_>,
    key: &resonance_content::action::Key,
    catalogue: &Catalogue,
    id: u16,
    audio: &crate::battle_audio::Audio<'_>,
) -> Result<()> {
    let artes = job.source.artes()?;
    let key_id = artes.keys.target(id.into())?;
    let mut owners = artes
        .lessons
        .iter()
        .filter_map(|(&owner, list)| list.contains_key(key_id).then_some(owner));
    let Some(first) = owners.next() else {
        return job.output.action(key, Execution::Unavailable);
    };
    let member = artes.members[&id];
    // Unused prototypes can be learned but have no resident action.
    let Some(record) = catalogue
        .members
        .get(usize::from(member))
        .and_then(Option::as_ref)
    else {
        (member >= FIRST_SPELL_ACTION || usize::from(member) < catalogue.members.len())
            .require("Steam package member index exceeds directory")?;
        return job.output.action(key, Execution::Unavailable);
    };
    let elemental = artes.elemental.iter().find(|v| v.id == id);
    let branch = elemental.is_some() && member == MartialActionId::FierceDemonFang.raw();
    let select = |owner| {
        if STEAM_ACTIONS.contains(&member) || member == MartialActionId::Guardian.raw() {
            return 0;
        }
        let base = elemental.map_or(id, |v| v.base);
        match id {
            elemental::ICE_HAMMER => ICE_HAMMER_TRACK,
            elemental::RISING_PHOENIX => RISING_PHOENIX_TRACK,
            _ => elemental
                .and_then(|v| v.track)
                .unwrap_or_else(|| owner_variant(owner, artes.first[&member] != base)),
        }
    };
    let publish = |variant| -> Result<TechniqueTrack> {
        let attack = record
            .tracks
            .get(&variant)
            .and_then(|row| {
                if branch {
                    row.alternate.as_deref()
                } else {
                    Some(&row.attack)
                }
            })
            .with_context(|| format!("missing common action {member} variant {variant}"))?;
        attack.clone().try_map(
            |event| event.try_map(Ok, Ok, |cue| audio(Sound::Cue(cue)), audio, Ok, Ok, Ok),
            audio,
        )
    };
    // Only the two knights can override the first owner's track.
    let primary = select(first);
    let track = publish(primary)?;
    let mut variants = BTreeMap::new();
    for owner in owners {
        let other = select(owner);
        if other != primary {
            variants.insert(authoring::source_key(owner)?, publish(other)?);
        }
    }
    let mut alternates = BTreeMap::new();
    if let Some(choice) = track.lucky_alternate {
        let mut attack = publish(choice.alternate)?;
        let text = crate::battle_callbacks::toss_hammer(&job.source.menu()?)?;
        attack
            .presentation
            .get_or_insert_default()
            .insert(0, (0, Presentation::Notice { text, duration: 90 }));
        alternates.insert(choice.alternate, attack);
    }
    if let Some(LandingKind::Dive { airborne, .. }) =
        track.callbacks.landing.map(|landing| landing.kind)
    {
        alternates.insert(airborne, publish(airborne)?);
    }
    let weapon_model = match id {
        // Ray Thrust, Ray Satellite and Grand Chariot launch projectiles
        // 6, 11 and 25. Their birth effects all use the current chakram.
        35..=39 | 50 => Some(WeaponModel::Techniques(0)),
        261 => Some(WeaponModel::Skill(14)), // Crimson Devastation's equipped axe.
        _ => None,
    };
    let execution = Execution::Technique {
        track: Box::new(track),
        variants,
        alternates,
        weapon_model,
    };
    crate::battle_callbacks::publish_action(job, key, member, execution)
}

pub(crate) fn read(source: &Source) -> Result<Catalogue> {
    let image = source.image();
    let package = source.battle()?;
    let directory = package.nested(8, "missing martial directory")?;
    let artes = source.artes()?;
    let input = actions::Recipes {
        elemental: &artes.elemental,
        projectiles: package.data(7, "missing projectiles")?,
        source,
        reset_scale: image.double_as_float(0x882b38)?,
    };
    let members = read_rows(0..directory.len(), |index| {
        let id = u16::try_from(index)?;
        let Some(bytes) = directory.member(index)? else {
            return Ok(None);
        };
        // These unregistered members retain the original big-endian
        // directory. The PC action table has no dispatch entry for them.
        if (141..=145).contains(&id)
            && image.word(0x8e98d0 + u32::from(id) * 4)? == 0
            && bytes.starts_with(&128u32.to_be_bytes())
        {
            return Ok(None);
        }
        let streams = Streams::read(bytes, true).with_context(|| format!("martial action {id}"))?;
        let technique = if STEAM_ACTIONS.contains(&id) {
            None
        } else {
            artes
                .first
                .get(&id)
                .copied()
                .map(TechniqueId::try_from)
                .transpose()?
        };
        let tracks = actions::Tracks {
            member: id,
            streams,
            technique,
            recipes: &input,
        };
        let mut prepared = BTreeMap::new();
        for (variant, row) in tracks.streams.variants.iter().enumerate() {
            if half(row, 0)? == 0 {
                continue;
            }
            let (attack, alternate) = tracks
                .prepare(variant)
                .with_context(|| format!("martial action {id} variant {variant}"))?;
            prepared.insert(
                variant.try_into()?,
                Track {
                    attack,
                    alternate: alternate.map(Box::new),
                },
            );
        }
        Ok(Some(Member {
            tracks: prepared,
            hits: tracks.streams.rules.rows.to_vec(),
        }))
    })?;
    Ok(Catalogue { members })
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

pub(crate) fn opening_blends(events: &[(u16, Event)]) -> impl Iterator<Item = u16> + '_ {
    events.iter().filter_map(|(at, event)| match event {
        Event::Pose(pose) if *at == 0 => Some(u16::from(pose.blend)),
        _ => None,
    })
}
