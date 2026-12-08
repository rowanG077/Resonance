//! Wrap a typed checkpoint in the current save format; never opens a device.
use anyhow::{Context as ContextExt, Result, bail, ensure};
use resonance_content::{library::Library, resources::NativeBindings, session::SessionData};
use resonance_game::field::FieldCheckpoint;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
struct ObservedStats {
    id: usize,
    name: String,
    level: u8,
    experience: u32,
    base_stats: [u16; 7],
    hp: u16,
    tp: u16,
    max_hp: u16,
    max_tp: u16,
    luck: u8,
    equipment: [u16; 6],
    title: u8,
    ex_skills: [u8; 4],
}

/// Register observed default-title level gains, without rerolling or changing the source save.
fn register_party_stats(
    checkpoint: &mut FieldCheckpoint,
    root: &Path,
    observation: &Path,
    source_state: &Path,
) -> Result<()> {
    #[derive(Deserialize)]
    struct Observation {
        state_sha256: String,
        party_menu: ObservedParty,
    }
    #[derive(Deserialize)]
    struct ObservedParty {
        formation: Vec<u8>,
        members: Vec<ObservedStats>,
    }
    let observed: Observation = serde_json::from_slice(&fs::read(observation)?)?;
    ensure!(
        observed.state_sha256
            == Sha256::digest(fs::read(source_state)?)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
        "party observations belong to a different source state"
    );
    let library = Library::open(root, &[])?;
    let mut snapshot = library.snapshot();
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
    let data = SessionData::load(&files)?;
    let text = data.game_text(files.diagnostics())?;
    data.validate()?;
    let observed_formation = observed
        .party_menu
        .formation
        .iter()
        .map(|id| library.native_key::<resonance_content::characters::Entry>(u32::from(*id)))
        .collect::<Result<Vec<_>>>()?;
    let titles = files.document::<BTreeMap<
        resonance_content::characters::Key,
        NativeBindings<resonance_content::titles::Entry>,
    >>("bindings/titles.jsonc")?;
    let party = &mut checkpoint.progress.party;
    ensure!(
        observed_formation == party.formation
            && observed.party_menu.members.len() == data.characters.len()
            && party.members.len() == data.characters.len(),
        "source party identity differs"
    );
    for (index, observed) in observed.party_menu.members.into_iter().enumerate() {
        let owner = library
            .native_key::<resonance_content::characters::Entry>(u32::try_from(observed.id)?)?;
        let definition = data
            .characters
            .get(&owner)
            .context("missing observed character definition")?;
        let member = party
            .members
            .iter_mut()
            .find(|member| member.character == owner)
            .context("missing observed party member")?;
        let equipment = observed
            .equipment
            .into_iter()
            .map(|id| {
                (id != 0)
                    .then(|| library.native_key::<resonance_content::items::Entry>(u32::from(id)))
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let title = titles
            .get(&owner)
            .context("missing observed title bindings")?
            .target(u32::from(observed.title))?;
        ensure!(
            observed.id == index + 1
                && Some(&observed.name)
                    == member.name.as_ref().or_else(|| text.characters.get(&owner))
                && observed.level == member.level
                && observed.experience == member.experience
                && equipment.as_slice() == member.equipment.as_slice()
                && title == &member.title
                && observed.title == 1
                && observed.ex_skills == [0; 4]
                && member.ex_skills.iter().all(Option::is_none),
            "source member {} identity, level or loadout differs",
            observed.id
        );
        let levels = u32::from(
            observed
                .level
                .checked_sub(definition.level)
                .context("source level precedes initial character level")?,
        );
        for (stat, cap) in [9999u32, 999, 32767, 32767, 32767, 32767, 32767]
            .into_iter()
            .enumerate()
        {
            let growth = &definition.growth[stat];
            let minimum = u32::from(definition.base_stats[stat])
                + levels * (u32::from(growth.base) + u32::from(growth.title_bonus));
            let maximum = minimum + levels * u32::from(growth.random);
            ensure!(
                (minimum.min(cap)..=maximum.min(cap))
                    .contains(&u32::from(observed.base_stats[stat])),
                "source member {} stat {stat} is outside initial-title growth bounds",
                observed.id
            );
        }
        ensure!(
            [observed.max_hp, observed.max_tp] == observed.base_stats[..2]
                && observed.hp <= observed.max_hp
                && observed.tp <= observed.max_tp
                && observed.luck < 100,
            "source member {} has invalid unmodified vitals or luck",
            observed.id
        );
        member.base_stats = observed.base_stats;
        member.hp = observed.hp;
        member.tp = observed.tp;
        member.luck = observed.luck;
    }
    party.validate(&data)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let input = args
        .next()
        .context("INPUT.json OUTPUT.json COOKED_ROOT [OPTIONS]")?;
    let output = args.next().context("OUTPUT.json")?;
    let root = args.next().context("COOKED_ROOT")?;
    let input: serde_json::Value = serde_json::from_slice(&fs::read(input)?)?;
    let mut checkpoint: FieldCheckpoint =
        serde_json::from_value(input.get("state").unwrap_or(&input).clone())?;
    let library = Library::open(Path::new(&root), &[])?;
    let original_field = checkpoint.field.clone();
    let mut camera_supplied = false;
    while let Some(option) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{option} requires a value"))
        };
        match option.as_str() {
            "--map-id" => {
                checkpoint.field = library
                    .native_key::<resonance_content::field::document::Definition>(
                        value()?.parse()?,
                    )?;
            }
            "--camera-settings" => {
                checkpoint.camera = serde_json::from_slice(&fs::read(value()?)?)?;
                camera_supplied = true;
            }
            "--story" => {
                *checkpoint
                    .progress
                    .script_globals
                    .get_mut(16)
                    .context("missing story")? = value()?.parse()?;
            }
            "--position" => {
                checkpoint.position = [value()?.parse()?, value()?.parse()?, value()?.parse()?]
            }
            "--heading" => checkpoint.heading = value()?.parse()?,
            "--preferences" => {
                let preferences: resonance_content::menu_data::CustomizeSettings =
                    serde_json::from_slice(&fs::read(value()?)?)?;
                preferences.validate()?;
                checkpoint.progress.party.settings.preferences = preferences;
            }
            "--party-stats" => {
                let observation = value()?;
                let source_state = value()?;
                register_party_stats(
                    &mut checkpoint,
                    Path::new(&root),
                    Path::new(&observation),
                    Path::new(&source_state),
                )?;
            }
            "--set-event" => {
                checkpoint.progress.event_flags.insert(value()?.parse()?);
            }
            "--clear-event" => {
                checkpoint.progress.event_flags.remove(&value()?.parse()?);
            }
            _ => bail!("unknown fixture option {option}"),
        }
    }
    if checkpoint.field != original_field && !camera_supplied {
        bail!("changing the field requires observed --camera-settings");
    }
    resonance_presentation::prepare_checkpoint_fixture(
        Path::new(&root),
        checkpoint,
        Path::new(&output),
    )
}
