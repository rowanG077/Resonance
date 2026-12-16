//! One-way save upgrades. Only the importer knows the old representations.
use anyhow::{Context, Result, ensure};
use resonance_content::{
    diagnostics::Diagnostics,
    field::{collision_mesh, document::Definition},
    library::{Library, discover_mods},
    preparation,
    prepared::Files,
    session::SessionData,
};
use resonance_game::{Checkpoint, field::FieldCheckpoint, menu};
use resonance_persistence::{self as persistence, Header, Save, SlotId, Store, VERSION};
use serde::de::IgnoredAny;
use serde_json::Value;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use symphonia_constants::{FieldId, PartyCharacterId, StoryFlag};

mod upgrade;

pub fn directory(root: Option<PathBuf>, protected: &[&Path]) -> Result<Option<PathBuf>> {
    let root = match root.map(Ok).unwrap_or_else(persistence::default_directory) {
        Ok(root) => root,
        Err(error) => {
            eprintln!("Skipping save migration: {error}");
            return Ok(None);
        }
    };
    for name in ["saves", "quicksaves", "backups"] {
        resonance_importer::check_separate_directory(&root.join(name), protected)?;
    }
    Ok(Some(root))
}

struct Converter {
    original: Library,
    session: SessionData,
}

impl Converter {
    fn open(assets: &Path, mods: &Path) -> Result<Self> {
        // An overlay can redirect a selector. Resolve old numbers against the
        // original game, then check the resulting keys against the installed game.
        let mods = discover_mods(mods)?;
        let original = Library::open(assets, &[])?;
        let installed = if mods.is_empty() {
            original.clone()
        } else {
            Library::open_paths(assets, &mods).context("open installed mods for save validation")?
        };
        let mut snapshot = installed.snapshot();
        preparation::records(&mut snapshot, &|| false)?;
        let files = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
        let session = SessionData::load(&files)?;
        Ok(Self { original, session })
    }

    fn check_ground(&self, field: &FieldCheckpoint) -> Result<()> {
        if field.starts_new_game_plus() {
            return Ok(());
        }
        let definition = self.session.catalogue::<Definition>()?.get(&field.field)?;
        let path = definition
            .collision
            .as_deref()
            .context("missing field collision")?;
        let bytes = self
            .session
            .namespace
            .as_ref()
            .context("missing library")?
            .snapshot()
            .read(path, preparation::ASSET_LIMIT)?;
        field.validate_ground(&collision_mesh::decode(&bytes)?.ground)
    }

    // Niflheim builds rooms and stores the pre-challenge formation in field
    // locals. Quicksaves only captured globals. Mirror the dungeon's exit
    // (sub_2F91), including clearing its temporary solo battle restrictions.
    fn leave_niflheim(&self, field: &mut FieldCheckpoint) -> Result<()> {
        field.field = self
            .original
            .native_key::<Definition>(FieldId::Sybak0445.into())?;
        field.position = [-200., 610., 85.];
        field.heading = 135.;
        field.camera = None;
        let party = &mut field.progress.party;
        party.battle_rules = Default::default();
        if party.formation.len() == 1 {
            let absent = if field
                .progress
                .event_flags
                .contains(&StoryFlag::ZelosDied.raw())
            {
                PartyCharacterId::Zelos
            } else {
                PartyCharacterId::Kratos
            };
            party.formation = PartyCharacterId::ALL
                .into_iter()
                .filter(|&id| id != absent)
                .map(|id| self.original.native_key(id.into()))
                .collect::<Result<_>>()?;
            party.restore_field_leader();
        }
        let rules = self.session.rules.as_ref().context("missing world map")?;
        party.travel.enter_field(&rules.world_map, &field.field);
        self.check_ground(field)
    }

    fn convert(&self, bytes: &[u8], quick: bool) -> Result<Vec<u8>> {
        let Save {
            mut header,
            mut state,
        } = serde_json::from_slice::<Save<Value>>(bytes)?;
        if header.version != VERSION {
            upgrade::checkpoint(&mut state, header.version, &self.original)?;
        }
        let mut checkpoint = serde_json::from_value::<Checkpoint>(state)?;
        if header.version == 10 {
            // Early v10 had separate left/right slots. Keep the first saved
            // owner when both collapse to one horizontal direction.
            let mut assigned = std::collections::BTreeSet::new();
            for member in &mut checkpoint.progress_mut().party.members {
                member.arte_bindings.retain_mut(|binding| {
                    let Some(inputs) = binding.chord.stored_inputs() else {
                        return false;
                    };
                    binding.chord.0 = inputs;
                    assigned.insert(binding.chord.0.clone())
                });
            }
        }
        if let Checkpoint::Field(field) = &mut checkpoint {
            if quick
                && header.version == 10
                && field.field
                    == self
                        .original
                        .native_key::<Definition>(FieldId::Niflheim0524.into())?
            {
                self.leave_niflheim(field)?;
                header.location = format!("Field {}", FieldId::Sybak0445.raw());
                eprintln!(
                    "Niflheim quicksave: returning to Sybak because the dungeon room was temporary."
                );
            } else {
                self.check_ground(field)?;
            }
        }
        header.version = VERSION;
        ensure!(
            header.location.chars().all(|c| !c.is_control()),
            "invalid slot location label"
        );
        let encoded = persistence::encode(&header, &checkpoint)?;
        // Use the same admission path as a player selecting the rewritten slot.
        persistence::decode::<Checkpoint>(&encoded)?
            .state
            .validate(&self.session)?;
        Ok(encoded)
    }
}

// A prior import may have committed the player slot before archiving the
// quicksave. Only the complete converted save identifies that copy.
fn quicksave_target(store: &Store, upgraded: &[u8]) -> Result<Option<SlotId>> {
    let mut vacant = None;
    for index in 0..menu::SLOTS_PER_BANK * 2 {
        let slot = SlotId::new(menu::save_slot_name(index)?)?;
        match store.path(&slot).symlink_metadata() {
            Ok(meta) => {
                if meta.is_file()
                    && meta.len() == upgraded.len() as u64
                    && store.read(&slot)? == upgraded
                {
                    return Ok(None);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                vacant.get_or_insert(slot);
            }
            Err(error) => return Err(error.into()),
        }
    }
    vacant
        .map(Some)
        .context("no free regular slot for quicksave")
}

fn backup_directory(root: &Path) -> Result<PathBuf> {
    let backups = root.join("backups");
    fs::create_dir_all(&backups)?;
    let dir = tempfile::Builder::new()
        .prefix(&format!("before-save-v{VERSION}-"))
        .tempdir_in(&backups)?
        .keep();
    println!("Backing up original player data to {}", dir.display());
    Ok(dir)
}

// The previous settings format retained a seven-action permutation alongside
// the physical keymap. Apply it exactly once, even when no saves need conversion.
fn upgrade_preferences(root: &Path, backup: &mut Option<PathBuf>) -> Result<()> {
    use resonance_content::menu_data::CustomizeSettings;
    let path = root.join("config.toml");
    match path.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
        Ok(meta) => ensure!(
            meta.is_file(),
            "expected a regular file at {}",
            path.display()
        ),
    }
    let original = fs::read_to_string(&path)?;
    let mut table: toml::Table = toml::from_str(&original)?;
    let Some(buttons) = table.remove("button_map") else {
        return Ok(());
    };
    let buttons: [usize; 7] = buttons.try_into()?;
    let mut order = buttons;
    order.sort_unstable();
    ensure!(
        order == [0, 1, 2, 3, 4, 5, 6],
        "invalid button_map permutation"
    );
    table.entry("experimental_high_fps").or_insert(false.into());
    if table.get("graphics_backend").and_then(toml::Value::as_str) == Some("opengl") {
        table.insert("graphics_backend".into(), "automatic".into());
    }
    let mut settings: CustomizeSettings = table.try_into()?;
    let bindings = settings.keymap.bindings.clone();
    for (physical, action) in buttons.into_iter().enumerate() {
        settings.keymap.bindings[action] = bindings[physical].clone();
    }
    settings.validate()?;
    let mut staged = tempfile::NamedTempFile::new_in(root)?;
    staged.write_all(toml::to_string_pretty(&settings)?.as_bytes())?;
    staged.as_file().sync_all()?;
    let backup = backup.insert(backup_directory(root)?);
    backup_file(&backup.join("config.toml"), original.as_bytes())?;
    ensure!(
        fs::read_to_string(&path)? == original,
        "preferences changed during migration"
    );
    staged.persist(&path)?;
    Ok(())
}

fn backup_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut copy = File::create_new(path)?;
    copy.write_all(bytes)?;
    copy.sync_all()?;
    #[cfg(unix)]
    File::open(path.parent().unwrap())?.sync_all()?;
    Ok(())
}

fn replace(
    store: &Store,
    slot: &SlotId,
    bytes: &[u8],
    upgraded: &[u8],
    backup: &Path,
) -> Result<()> {
    let path = store.path(slot);
    let parent = backup.join("saves");
    fs::create_dir_all(&parent)?;
    backup_file(&parent.join(path.file_name().unwrap()), bytes)?;
    ensure!(store.read(slot)? == bytes, "save changed during migration");
    store.write(slot, upgraded)
}

fn import_quick(
    store: &Store,
    path: &Path,
    bytes: &[u8],
    upgraded: &[u8],
    backup: &Path,
) -> Result<()> {
    let target = quicksave_target(store, upgraded)?;
    let archive = backup.join("quicksaves");
    fs::create_dir_all(&archive)?;
    ensure!(
        persistence::read_bounded(path)? == bytes,
        "quicksave changed during migration"
    );
    if let Some(target) = target {
        store.write_new(&target, upgraded)?;
        println!(
            "Imported {} as {}",
            path.display(),
            store.path(&target).display()
        );
    } else {
        println!("Found an identical player save for {}", path.display());
    }
    // The original stays in place until the new slot has been committed.
    fs::rename(path, archive.join(path.file_name().unwrap()))?;
    Ok(())
}

fn read(store: &Store, slot: &SlotId) -> Result<(Header, Vec<u8>)> {
    let bytes = store.read(slot)?;
    let header = serde_json::from_slice::<Save<IgnoredAny>>(&bytes)?.header;
    ensure!(
        matches!(header.version, VERSION | 10 | 30),
        "unsupported save version {}",
        header.version
    );
    Ok((header, bytes))
}

pub fn migrate(root: &Path, assets: &Path, mods: &Path) -> Result<()> {
    let store = Store::new(root);
    let quicksaves = Store::in_directory(root.join("quicksaves"));
    let mut converter = None;
    // A malformed preferences file must not prevent other files from migrating.
    let mut backup = None;
    let preferences = upgrade_preferences(root, &mut backup)
        .with_context(|| format!("upgrade {}", root.join("config.toml").display()));
    let mut converted = 0;
    let mut failed = 0;
    for (source, quick) in [(&store, false), (&quicksaves, true)] {
        for slot in source.list()? {
            let path = source.path(&slot);
            let (header, bytes) = match read(source, &slot) {
                Ok(pair) => pair,
                Err(error) => {
                    eprintln!("{}: {error:#}", path.display());
                    failed += 1;
                    continue;
                }
            };
            if !quick && header.version == VERSION {
                continue;
            }
            // Global setup errors stop the pass. A broken slot only skips itself.
            let converter = match &converter {
                Some(existing) => existing,
                None => converter.insert(Converter::open(assets, mods)?),
            };
            let result = converter.convert(&bytes, quick).and_then(|upgraded| {
                let backup = match &backup {
                    Some(existing) => existing,
                    None => backup.insert(backup_directory(root)?),
                };
                if quick {
                    import_quick(&store, &path, &bytes, &upgraded, backup)
                } else {
                    replace(&store, &slot, &bytes, &upgraded, backup)
                }
            });
            match result {
                Ok(()) => converted += 1,
                Err(error) => {
                    eprintln!("{}: {error:#}", path.display());
                    failed += 1;
                }
            }
        }
    }
    println!("Migrated {converted} saves to version {VERSION}.");
    preferences?;
    ensure!(failed == 0, "could not migrate {failed} save(s)");
    Ok(())
}

#[test]
fn matching_quicksave_headers_do_not_hide_distinct_checkpoints() -> Result<()> {
    let root = tempfile::tempdir()?;
    let store = Store::new(root.path());
    let header = Header {
        version: VERSION,
        label: "Quick".into(),
        location: "Field".into(),
        played_ticks: 1,
        saved_unix_seconds: 2,
    };
    let first = persistence::encode(&header, &1)?;
    let second = persistence::encode(&header, &2)?;
    store.write_new(&SlotId::new(menu::save_slot_name(1)?)?, &first)?;
    assert_eq!(quicksave_target(&store, &first)?, None);
    assert_eq!(
        quicksave_target(&store, &second)?,
        Some(SlotId::new(menu::save_slot_name(0)?)?)
    );
    Ok(())
}
