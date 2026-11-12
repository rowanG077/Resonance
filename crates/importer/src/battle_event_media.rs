//! Battle event actors reference shared models and publish only their own motions.
use crate::output::clip;
use crate::{battle_party_model, character_models, dol, field_core, text, world_gpl, world_motion};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    AppearanceTextures, AtlasChannel,
    battle_audio::Selection,
    battle_event::document::{Actor, ActorSource, Definition},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use symphonia_constants::{BattleEventId, PartyCharacterId};

/// Read one bounded member from a DOL-declared native resource archive.
fn resource(root: &Path, exe: &[u8], id: u32) -> Result<Vec<u8>> {
    let group = id >> 16;
    ensure!(
        (1..=14).contains(&group),
        "unsupported battle event resource group"
    );
    let row = dol::slice(exe, 0x801f_86b8 + (group - 1) * 12, 4)?;
    let declared = text::string(exe, dol::u32(row, 0)?)?;
    let path = crate::native_archive::path(&root.join("disc1/files"), &declared)?
        .with_context(|| format!("missing event resource archive {declared}"))?;
    let mut file = File::open(&path)?;
    let size = file.metadata()?.len();
    let mut header = [0; 4];
    file.read_exact(&mut header)?;
    let count = u64::from(u32::from_be_bytes(header));
    let index = u64::from(id & 0xffff);
    ensure!(
        index < count && 4 + count * 8 <= size,
        "invalid event resource index {id:#x}"
    );
    file.seek(SeekFrom::Start(4 + index * 8))?;
    let mut entry = [0; 8];
    file.read_exact(&mut entry)?;
    if entry[4..] == [0; 4] {
        file.seek(SeekFrom::Start(4))?;
        file.read_exact(&mut entry)?;
    }
    let start = u64::from(u32::from_be_bytes(entry[..4].try_into()?));
    let length = u64::from(u32::from_be_bytes(entry[4..].try_into()?));
    ensure!(
        start >= 4 + count * 8 && length > 0 && start + length <= size,
        "event resource {id:#x} exceeds archive"
    );
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; usize::try_from(length)?];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn party_actor(root: &Path, exe: &[u8], character: u8, external: &[u32]) -> Result<Actor> {
    let name = PartyCharacterId::try_from(character)?
        .resource_name()
        .context("unnamed event party character")?;
    let bank = battle_party_model::motion_bank(root, character, 0)?;
    let clips = external
        .iter()
        .enumerate()
        .map(|(index, &id)| {
            let slot = if index == 0 { 0 } else { 26 };
            let native = world_motion::expand(&resource(root, exe, id)?)?;
            let shared = field_core::optional_section(&bank, slot + 2)?
                .context("event clip has no shared party motion")?;
            ensure!(
                native == world_motion::expand(shared)?,
                "event character {name} motion {id:#x} differs from shared slot {slot}"
            );
            Ok(clip(
                format!(
                    "battle/party/{name}/default/animations/{}.glb",
                    resonance_content::battle_motion::name(slot as u16)
                ),
                0,
                Some(id),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Actor {
        character: Some(crate::characters::source_key(u32::from(character))?),
        source: ActorSource::Party {
            path: resonance_content::battle_model::document::PartyKey::new(format!(
                "battle/party/{name}/default"
            ))?,
        },
        clips,
        appearance: None,
    })
}

fn soldier(root: &Path, exe: &[u8]) -> Result<(Actor, Vec<(String, Vec<u8>)>)> {
    let package = resource(root, exe, 0x2005d)?;
    let body = field_core::optional_section(&package, 0)?.context("soldier body is absent")?;
    let (paths, alpha, _) = character_models::texture_paths(
        crate::world_texture::model_palette(body)?,
        "models/field/characters/renegade",
        "body",
        None,
    )?;
    let (glb, _) = world_gpl::static_model(body, paths, alpha)?;
    let bindings = world_gpl::animation_bindings(body)?;
    let base = "battle/events/models/soldier-0002005d/animations";
    let mut files = Vec::new();
    let mut clips = Vec::new();
    for slot in [3_u16, 6, 7, 8, 9, 10, 12, 14, 15, 16, 17] {
        let source = field_core::optional_section(&package, usize::from(slot) + 2)?
            .with_context(|| format!("soldier motion {slot} is absent"))?;
        let expanded = world_motion::expand(source)?;
        let path = format!("{base}/motion-{slot}.glb");
        files.push((
            path.clone(),
            world_motion::encode_bound(&expanded, &glb, &bindings)?,
        ));
        clips.push(clip(path, slot, None));
    }
    let aliased =
        field_core::optional_section(&package, 15)?.context("soldier motion 13 is absent")?;
    let original =
        field_core::optional_section(&package, 12)?.context("soldier motion 10 is absent")?;
    ensure!(
        aliased == original,
        "soldier motion 13 does not alias motion 10"
    );
    clips.push(clip(format!("{base}/motion-10.glb"), 13, None));
    let external = world_motion::expand(&resource(root, exe, 0x10aa0)?)?;
    let local = world_motion::expand(
        field_core::optional_section(&package, 9)?.context("soldier motion 7 is absent")?,
    )?;
    ensure!(
        external == local,
        "soldier external pose differs from shared local motion 7"
    );
    clips.push(clip(format!("{base}/motion-7.glb"), 0, Some(0x10aa0)));
    Ok((
        Actor {
            character: None,
            source: ActorSource::Model {
                path: resonance_content::model_preview::Key::new(
                    "models/previews/figurines/renegade-0150",
                )?,
                body_parts: None,
            },
            clips,
            appearance: Some(AppearanceTextures {
                eyes: None,
                mouth: Some(2),
                variant: Some(AtlasChannel {
                    texture: 1,
                    frames: 4,
                }),
                costume: None,
            }),
        },
        files,
    ))
}

fn write(library: &Path, path: &str, bytes: &[u8]) -> Result<()> {
    crate::output::write(&library.join(path), bytes)
}

fn actor_path(name: &str) -> String {
    format!("battle/events/actors/{name}/actor.jsonc")
}

/// Resource selections for the two fixed native SSB programs. Sound names are
/// catalogue IDs; this small maintained list lives beside their event recipes.
fn audio(library: &Path, rescue: bool) -> Result<Selection> {
    let mut sounds: BTreeSet<u16> = [
        1, 2, 3, 4, 6, 28, 29, 30, 31, 32, 33, 38, 41, 42, 43, 62, 87, 104, 107, 110, 129, 130,
        132, 191, 194, 236, 263, 270, 272, 287, 289, 330, 414,
    ]
    .into_iter()
    .collect();
    let voices: BTreeSet<u32> = if rescue {
        sounds.extend([54, 63, 72, 195, 199]);
        [655401, 655402, 655403, 655404].into_iter().collect()
    } else {
        sounds.insert(111);
        [655400].into_iter().collect()
    };
    Ok(Selection {
        sounds: crate::authoring::native_keys(
            library,
            resonance_content::field_audio::document::EFFECTS,
            sounds.into_iter().map(u32::from),
        )?,
        streams: BTreeSet::new(),
        voices: crate::authoring::native_keys(
            library,
            resonance_content::field_audio::document::SPEECH,
            voices,
        )?,
        music: BTreeSet::new(),
    })
}

/// Convert shared actor references and the soldier's native local motions.
pub fn cook(root: &Path, library: &Path, selected: Option<u16>) -> Result<()> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let events = match selected {
        Some(id) => {
            ensure!(
                matches!(id, 2 | 3),
                "battle event {id} has no authored actor binding"
            );
            vec![BattleEventId::try_from(id)?]
        }
        None => vec![BattleEventId::VidarrOpening, BattleEventId::VidarrRescue],
    };
    let common = [
        ("lloyd", party_actor(root, &exe, 1, &[0x3008e, 0x300a8])?),
        ("colette", party_actor(root, &exe, 2, &[0x4008e, 0x400a8])?),
        ("genis", party_actor(root, &exe, 3, &[0x5008e, 0x500a8])?),
        (
            "vidarr",
            Actor {
                character: None,
                source: ActorSource::Model {
                    path: resonance_content::model_preview::Key::new(
                        "models/previews/monsters/vidarr-0219",
                    )?,
                    body_parts: Some(2),
                },
                clips: Vec::new(),
                appearance: None,
            },
        ),
    ];
    for (name, actor) in common {
        write(
            library,
            &actor_path(name),
            &resonance_asset_writer::json::encode(&actor)?,
        )?;
    }
    for event in events {
        let name = event.resource_name().context("battle event has no name")?;
        let mut actors = BTreeMap::from([
            (1, actor_path("lloyd")),
            (2, actor_path("colette")),
            (3, actor_path("genis")),
            (17, actor_path("vidarr")),
        ]);
        if event.raw() == 2 {
            let (soldier, files) = soldier(root, &exe)?;
            write(
                library,
                &actor_path("soldier"),
                &resonance_asset_writer::json::encode(&soldier)?,
            )?;
            actors.insert(0x2005d, actor_path("soldier"));
            for (path, bytes) in files {
                write(library, &path, &bytes)?;
            }
        } else {
            let kratos = party_actor(root, &exe, 9, &[0xb008e])?;
            write(
                library,
                &actor_path("kratos"),
                &resonance_asset_writer::json::encode(&kratos)?,
            )?;
            actors.insert(9, actor_path("kratos"));
        }
        let definition = Definition {
            script: format!("battle/events/{name}/scenario.sym"),
            messages: Some(format!("battle/events/{name}/messages.jsonc")),
            blink: None,
            audio: audio(library, event.raw() == 3)?,
            actors,
        };
        write(
            library,
            &format!("battle/events/{name}/event.jsonc"),
            &resonance_asset_writer::json::encode(&definition)?,
        )?;
        ensure!(
            matches!(name, "vidarr-opening" | "vidarr-rescue"),
            "unknown event media owner"
        );
    }
    Ok(())
}
