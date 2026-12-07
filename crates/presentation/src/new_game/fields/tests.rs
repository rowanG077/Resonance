use super::*;
use crate::loading::Resident;
use crate::new_game::tests::{drive_field, expect_flags, updates};
use crate::test_support::{
    Install, await_preparation, capture_field, encode_field_save, field_checkpoint,
    installed_assets, load_save, observe, scenarios, write_layer,
};
use resonance_content::field::document::EntryWhen;
use resonance_content::{
    diagnostics::Diagnostics,
    library::{Library, Mod, init_mod},
};
use std::fs;

const ISELIA_MESSAGES: &str = "localization/english/fields/iselia-0332/scenario.messages";

fn patch_iselia_line(root: &Path, from: &str, to: &str) -> Result<()> {
    write_layer(
        root,
        &format!("{ISELIA_MESSAGES}.patch"),
        format!(
            r#"--- a/{ISELIA_MESSAGES}
+++ b/{ISELIA_MESSAGES}
@@ -20 +20 @@
-    line_0018 = u"{from}\0";
+    line_0018 = u"{to}\0";
"#
        ),
    )
}

fn restore(
    package: &FieldPackage,
    checkpoint: &FieldCheckpoint,
) -> Result<(FieldSession, Option<FieldCheckpoint>)> {
    let fields = package
        .menu
        .files
        .catalogue()?
        .select([package.assets.key.clone()])?;
    package.restore(checkpoint, fields)
}

fn check_skits(base: &Library, first: &FieldPackage) -> Result<usize> {
    use resonance_content::skit::document::{capture, capture_scenario};
    let baseline = capture(&mut base.snapshot(), &|| false)?;
    let skits = first.resources.skits.as_ref().unwrap();
    observe!(
        skits.preview_order => baseline.preview_order,
        skits.definitions.len() => baseline.definitions.len(),
        skits.voices.is_empty(),
    );
    // Select individually. Shared preparation should never retain all the conversations.
    let mut voices = 0;
    for (key, original) in baseline.definitions.iter() {
        let prepared = skits.definitions.get(key)?;
        observe!(key;
            prepared.allow_skip => original.allow_skip, "skip policy";
            prepared.title => original.title;
            prepared.script => original.script;
        );
        let mut selected = base.snapshot_with(&first.menu.files)?;
        let (captured, _) = capture_scenario(&mut selected, key, &|| false)?;
        let files = Files::from_snapshot(selected, || false, Diagnostics::new(true))?;
        assert_eq!(captured.selected.as_ref(), Some(key));
        assert!(!files.read(&prepared.script)?.is_empty(), "skit {key}");
        voices += captured.voices.len();
        for (voice, media) in &captured.voices {
            let sound = base.entry(voice)?;
            let (_, rate) = sound.voice().context("skit voice is not recorded speech")?;
            let clock = media.source;
            observe!(voice;
                clock.frames > 0 && media.playback_rate > 0;
                media.playback_rate => prepared.playback_rate(rate.unwrap_or(clock.sample_rate))?;
            );
            if let Some(path) = &media.recording {
                let bytes = files.read(path)?;
                let source = resonance_content::flac::Reader::from_bytes(&bytes)?;
                assert_eq!(source.format(), clock, "skit {key} media {voice}");
            }
        }
    }
    Ok(voices)
}

scenarios! {
    "requires current named content at RESONANCE_TEST_ASSETS; no output devices";

    edited_save_amounts_survive_field_setup_and_progress_restoration(
        package = Install::new()?.field(332)?
    ) {
        {
            let mut checkpoint = field_checkpoint(&package.menu.files)?;
            let party = &mut checkpoint.progress.party;
            party.gald = u32::MAX;
            party.members[0].hp = u16::MAX;
            party.members[0].tp = u16::MAX;
            party.members[0].overlimit = u8::MAX;
            let session = Session::load_prepared(Arc::new(package.clone()), Some(&checkpoint), None)?;
            let live = session.field().checkpoint()?;
            let party = &live.progress.party;
            let member = &party.members[0];
        } => [
            party.gald => 99_999_999, [member.hp, member.tp] => member.maximum_vitals(),
            member.overlimit => 100,
            serde_json::to_value(party)? =>
                serde_json::to_value(&session.restored_checkpoint.as_ref().unwrap().progress.party)?,
        ];
    }

    original_named_field_prepares_and_restores_without_inventory(i = Install::new()?) {
        {
            let key = i.base.native_key(332)?;
            let mut cache = Cache::default();
            let first = capture_field(&i.base, &key, &mut cache)?;
        } => [
            i.base.catalogue()?.resolve(&key).is_ok(),
            first.menu.files.keys().all(|p| !p.starts_with("assets/") && !p.ends_with(".preload.json")),
            !i.root.join("shared.preload.json").exists(), !i.root.join("game/skits.json").exists(),
        ];
        {
            let checkpoint = field_checkpoint(&first.menu.files)?;
            let session = Session::load_prepared(Arc::new(first.clone()), Some(&checkpoint), None)?;
            let saved = encode_field_save("Named field", "Iselia", checkpoint.clone())?;
            let resident = Resident::default();
            resident.files.install(first.menu.files.clone());
            let loaded = load_save(&i.root, &resident, &saved)?;
            let (field, restored) = restore(&first, &checkpoint)?;
            let voices = check_skits(&i.base, &first)?;
        } => [
            session.field_key() => Some(&key), loaded.field_key() => Some(&key),
            std::ptr::eq(session.events.resources(), first.resources.as_ref()),
            field.events.resources().fields.len() => 1,
            first.resources.fields.len() => i.base.catalogue::<resonance_content::field::document::Definition>()?.len(),
            field.player_has_control(), voices > 0,
            serde_json::to_value(restored.as_ref().context("missing restored checkpoint")?)? =>
                serde_json::to_value(&field.checkpoint()?)?,
        ];
        {
            // A one-file mod inherits the field, shared roots, scripts and artwork.
            let root = i.path("dialogue");
            patch_iselia_line(&root, "It's locked.", "Edited village dialogue.")?;
            let library = Library::open(&i.root, &[Mod {name: "dialogue".into(), root}])?;
            let second = capture_field(&library, &key, &mut cache)?;
            let (field, _) = restore(&second, &checkpoint)?;
        } => [
            field.events.program().string(18).as_deref() => Some("Edited village dialogue."),
            first.menu.files.read(&first.assets.script)? != second.menu.files.read(&second.assets.script)?,
            library.provenance(ISELIA_MESSAGES, "$").is_some_and(|writer| writer.layer == "dialogue"),
        ];
        {
            // Missing unrelated resources must not block this save.
            let gameplay = i.path("gameplay");
            init_mod(&gameplay)?;
            let mut declaration = i.base.catalogue()?.get(&key)?.clone();
            declaration.script = "fields/unrelated/scenario.sym".into();
            write_layer(&gameplay, "fields/unrelated/field.jsonc", serde_json::to_vec_pretty(&declaration)?)?;
            write_layer(&gameplay, "items/unnamed/item.jsonc", r#"{"category":"gel"}"#)?;
            let edited = i.open(std::slice::from_ref(&gameplay))?;
            let reader = Files::from_snapshot(edited.snapshot(), || false, Diagnostics::new(true))?;
            resident.files.install(Arc::new(reader));
        } => [load_save(&i.root, &resident, &saved)?.field_key() => Some(&key)];
        {
            // Reuse the cache to check that stale code cannot hide an invalid edit.
            write_layer(&gameplay, "scripts/field/memory.sym", "this is not a valid script")?;
            let restarted = i.open(&[gameplay])?;
            let error = capture_field(&restarted, &key, &mut cache).err()
                .context("invalid edited service reused a previous compilation")?;
            let error = format!("{error:#}");
            assert!(error.contains("memory") || error.contains("script"), "{error}");
        } => [FieldPackage::capture(&library, &key, &mut cache, || true, Diagnostics::new(false)).is_err()];
    }

    named_mod_layers_survive_worker_preparation_and_restore(i = Install::new()?) {
        {
            let key = i.base.native_key(332)?;
            let mods = [i.path("first"), i.path("second")];
            for layer in &mods { init_mod(layer)?; }
            patch_iselia_line(&mods[0], "It's locked.", "First translation")?;
            let write = |text| patch_iselia_line(&mods[1], "First translation", text);
            write("Selected translation")?;
            let first = capture_field(&i.open(&mods)?, &key, &mut Default::default())?;
            let checkpoint = field_checkpoint(&first.menu.files)?;
            let (active, _) = restore(&first, &checkpoint)?;
        } => [active.events.program().string(18).as_deref() => Some("Selected translation")];
        {
            let saved = encode_field_save("Mod fixture", "Iselia", checkpoint.clone())?;
            let resident = Resident::default();
            resident.files.install(first.menu.files.clone());
            write("Newly edited translation")?;
            let task = crate::loading::FieldPending::field(i.root.clone(), key, &resident)?;
            let fresh = await_preparation(&task)?;
            let (revisited, _) = restore(&fresh, &checkpoint)?;
        } => [
            revisited.events.program().string(18).as_deref() => Some("Newly edited translation"),
            active.events.program().string(18).as_deref() => Some("Selected translation"),
        ];
        {
            resident.files.install(fresh.menu.files.clone());
            write("Save restored")?;
            let restored = load_save(&i.root, &resident, &saved)?;
        } => [restored.field().events.program().string(18).as_deref() => Some("Save restored")];
    }

    named_field_save_loads_after_authored_gameplay_edits(i = Install::new()?) {
        {
            let key = i.base.native_key(332)?;
            let layer = i.path("entry");
            let source = "script field; use game::story; pub task run() { story::set_flag(41, true); }";
            let script = i.entry(332, &layer, EntryWhen::Entry, source)?;
            let library = i.open(std::slice::from_ref(&layer))?;
            let mut cache = Cache::default();
            let package = capture_field(&library, &key, &mut cache)?;
            let saved = encode_field_save("Field entry fixture", "Iselia", field_checkpoint(&package.menu.files)?)?;
            let mut initial = i.load(&library, &saved)?;
        } => [initial.field_key() => Some(&key)];
        {
            expect_flags(initial.field_mut(), 8, 41, 42)?;
            fs::write(&script, source.replace("41", "42"))?;
            expect_flags(i.load(&library, &saved)?.field_mut(), 8, 42, 41)?;
        } => [i.load(&i.base, &saved)?.field_key() => Some(&key)];
        {
            // Old preparations retain their entry task when reloading the same save.
            for (package, present, absent) in [
                (package, 41, 42),
                (capture_field(&library, &key, &mut cache)?, 42, 41),
            ] {
                let checkpoint = field_checkpoint(&package.menu.files)?;
                let (mut field, _) = package.restore(&checkpoint, package.menu.files.catalogue()?.clone())?;
                expect_flags(&mut field, 8, present, absent)?;
            }
            fs::write(&script, format!("// Modder's notes\n{source}"))?;
            let relocated = i.path("relocated");
            fs::rename(&layer, &relocated)?;
        } => [i.load(&i.open(&[relocated])?, &saved)?.field_key() => Some(&key)];
    }
}

scenarios! {
    #[ignore = "requires current named content at RESONANCE_TEST_ASSETS"]
    scenario_path_mods_enter_field_prepare_effect_and_battle_and_reload(
        cache = Cache::default()
    ) {
        {
            use resonance_content::{arte, characters, field::document, items, scenario};
            use resonance_events::{animation::AnimationSource, EventRuntime, GameWorld, party::Party};
            use resonance_game::battle::encounter::{Assets, PrepareOptions};
            let root = installed_assets()?;
            let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
            let mut mods = ["traveller", "moonlit-pass", "ossa-duel", "ghost-wolf", "martel-chamber"]
                .map(|m| examples.join(m));
            let library = Library::open_paths(&root, &mods)?;
            let fields = library.catalogue::<document::Definition>()?;
            let trail = document::Key::new("fields/ossa-trail-0350")?;
            let pass = document::Key::new("fields/moonlit-pass")?;
            let start = capture_field(&library, &trail, cache).context("capture trail")?;
            let source = start.menu.files.read("fields/ossa-trail-0350/scenario.sym")?;
            // Run the patched battle call itself without replaying the preceding dialogue.
            let (_, battle) = std::str::from_utf8(&source)?.split_once("native::start_battle(")
                .context("Sheena battle")?;
            let (arguments, _) = battle.split_once(");").context("battle arguments")?;
        } => [arguments.contains("ClumsyAssassinAndGuardianWind")];
        {
            let mut files = (*start.menu.files).clone();
            let test_script = "fields/ossa-trail-0350/test.sym";
            let script = format!(
                r#"script scenario;
                use std::battle;
                events {{ entry entry; }}
                pub task entry() {{
                    result = native::change_item_count("items/momentum-ring", 1);
                    native::learn_technique("characters/lloyd", "battle/artes/ghost-wolf");
                    result = native::start_battle({arguments});
                    end;
                }}"#
            );
            files.insert(test_script.into(), Arc::from(script.into_bytes()));
            let program = scenario::program(&files, test_script)?;
            let progress = field_checkpoint(&start.menu.files)?.progress;
            let mut field = start.enter(FieldEntry {
                persistent: progress.into_state(&start.menu.session)?,
                available_fields: fields.clone(),
                position: [-586., 366., -149.],
                ..Default::default()
            }).context("enter trail")?;
            let mut greeting_visible = false;
            updates(180, || {
                if field.player_has_control() {
                    return Ok(true);
                }
                field.step(Default::default())?;
                let world = &field.events.world;
                if world.brightness() > 0.
                    && let Some(actor) = world.actors.get(&world.controlled_actor)
                    && actor.scripted_animation
                    && actor.animation.as_ref().is_some_and(|a| a.source == AnimationSource::Resource)
                {
                    greeting_visible = true;
                }
                Ok(false)
            })?;
            assert!(greeting_visible, "Lloyd's greeting must play after the fade starts");
        } => [field.player_has_control()];
        {
            let world = &field.events.world;
            let id = world.controlled_actor;
            let leader = &world.actors[&id];
            assert!(!leader.scripted_animation, "greeting must release locomotion");
            let part = crate::field_view::ActorPart::new(id, leader, 0, 0, vec![]);
            let model = start.assets.actors.iter().find(|m| m.resource == part.resource)
                .context("Traveller field model")?;
            let animation = leader.animation.as_ref().context("automatic animation")?;
            assert!(part.clip_index(animation, &model.parts[0].clips).is_some(),
                "the costume must supply Lloyd's automatic pose");
            let party = world.party.as_ref().unwrap();
            let lloyd = characters::Key::new("characters/lloyd")?;
        } => [party.member(&lloyd).unwrap().costume.as_str() => "costumes/lloyd/traveller"];
        {
            let mut world = GameWorld::default();
            world.party = Some(party.clone());
            let duel = EventRuntime::with_state(
                program, Arc::new(field.events.resources().clone()), world, Default::default(),
            )?;
            let party = duel.world.party.as_ref().unwrap();
            let wolf = arte::document::Key::new("battle/artes/ghost-wolf")?;
        } => [
            party.items.get(&items::Key::new("items/momentum-ring")?) => Some(&1),
            party.member(&lloyd).unwrap().techniques.contains(&wolf),
        ];
        {
            let setup = &duel.world.battle_request.as_ref().context("missing duel")?.setup;
            let battle = |field: &FieldPackage, party: &Party, setup| {
                let mut snapshot = library.snapshot_with(&field.menu.files)?;
                let assets = Assets::capture(
                    &mut snapshot, &field.menu.session, party, setup, Diagnostics::new(true), &|| false,
                )?;
                assets.prepare_named(PrepareOptions::default())
            };
            let (_, prepared, selection) = battle(&start, party, setup.clone())?;
        } => [
            prepared.music.as_str() => "audio/music/ossa-duel/quickstep",
            selection.music.contains(&prepared.music), field.events.trigger(1001, true)?,
        ];
        {
            drive_field(&mut field, 120, Default::default(), |f| f.events.world.field_transition.is_some())?;
        } => [field.events.world.field_transition.as_ref().unwrap().map => pass];
        {
            let state = FieldState {
                party: field.events.world.party.as_ref(),
                assets: &field.events.persistent_assets()?,
            };
            let next = FieldPackage::capture_publishing(
                &library, &pass, cache, || false, Diagnostics::new(true), |_, _, _| Ok(()), state,
            ).context("capture pass")?;
            let mut field = next.transition(&field).context("enter pass")?;
            let beacon = field.events.world.effects.billboards.values().next().context("missing beacon")?;
            let sprite = &next.effects.sprites[&beacon.recipe];
        } => [sprite.texture => "effects/moonlit-pass/beacon/star.ktx2"];
        {
            resonance_formats::texture::ktx2(&next.menu.files.read(&sprite.texture)?)?;
            drive_field(&mut field, 120, Default::default(), FieldSession::player_has_control)?;
            let progress = field.events.save_progress()?;
        } => [field.events.trigger(2000, false)?];
        {
            field.events.step()?;
            let request = field.events.world.battle_request.as_ref()
                .context("missing sentry encounter")?;
        } => [request.setup.formation()?.as_str() => "battle/formations/moonlit-pass/sentry"];
        {
            let _ = battle(&next, &progress.party, request.setup.clone())?;
            let saved = serde_json::to_vec(&progress)?;
            mods.reverse();
            let reopened = Library::open_paths(&root, &mods)?;
            let reloaded = capture_field(&reopened, &pass, &mut Cache::default())?;
            let saved: resonance_events::SavedProgress = serde_json::from_slice(&saved)?;
            let party = saved.into_state(&reloaded.menu.session)?.party.unwrap();
        } => [party.member(&lloyd).unwrap().costume.as_str() => "costumes/lloyd/traveller"];
    }
}
