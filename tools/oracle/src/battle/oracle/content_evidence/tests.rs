use super::*;
use resonance_content::observe;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn pin(root: &Path, path: &str, bytes: &[u8]) -> Result<Value> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, bytes)?;
    Ok(
        json!({"path": path, "sha256": Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>()}),
    )
}

#[test]
fn current_scene_evidence_verifies_documents_and_original_byte_ranges() -> Result<()> {
    let work = tempfile::tempdir()?;
    let root = work.path();
    let artwork = json!({"programs":[],"artwork":{"textures":{"scene":[
        {"images":[{"image":"sprites#rain","size":[128,128]}]}
    ]}}});
    let documents = [
        (
            "battle/scenes/rain/scene.jsonc",
            json!({"effects":"battle/scenes/rain/effects/effects.jsonc", "cutin":null, "weapon":null,
            "projectiles":[], "actions":{},
            "actions_error":null, "duration":120, "stage_color":null, "camera":null,
            "recovery":[], "spell_recipe":null}),
        ),
        ("battle/scenes/rain/effects/effects.jsonc", artwork.clone()),
    ];
    let mut files = BTreeMap::new();
    for (path, value) in documents {
        files.insert(
            path.to_owned(),
            pin(root, path, &serde_json::to_vec(&value)?)?,
        );
    }
    let sheet = "_packed/effects/rain.ktx2";
    files.insert(
        sheet.into(),
        pin(
            root,
            sheet,
            resonance_content::input_prompts::fixture::test_image(),
        )?,
    );
    let binding = serde_json::to_vec(&json!({"source":sheet,"region":[1,2,128,128]}))?;
    let media = json!({"sprites#rain":pin(root, "media/sprites#rain.json", &binding)?});
    let bank = b"ef1\0original effect evidence";
    let package = [b"header".as_slice(), bank.as_slice(), b"tail".as_slice()].concat();
    let source = pin(root, "evidence/package.bin", &package)?;
    let bank_source = pin(root, "evidence/effects.bin", bank)?;
    let effects: BTreeMap<_, _> = files
        .iter()
        .filter(|(path, _)| path.contains("/effects/"))
        .map(|(path, pin)| (path.clone(), pin.clone()))
        .collect();
    let mut registration = json!({
        "package_sha256":source["sha256"], "bank_sha256":bank_source["sha256"],
        "effects_range":[6, 6+bank.len()],
        "scene":{"version":1,"entry":"battle/scenes/rain/scene.jsonc","files":files,"media":media,"source":source},
        "effects":{"version":1,"entry":"battle/scenes/rain/effects/effects.jsonc",
            "files":effects,"media":media,"source":bank_source},
    });
    let (scene, effects) = registered_scene(&registration)?;
    observe!(scene.duration => 120, effects.programs.is_empty());
    let image = &effects.art.unwrap().textures[&6][0].images[0];
    observe!(image.path => "sprites#rain", image.region => Some([1, 2, 128, 128]));
    let evidence = Evidence::parse(&registration["scene"])?;
    observe!(
        evidence.read(&image.path)?.as_ref() => resonance_content::input_prompts::fixture::test_image(),
        evidence.read(sheet).is_err(),
        serde_json::to_value(&scene)?.get("source_sha256").is_none(),
    );

    registration["effects_range"][0] = json!(5);
    assert!(registered_scene(&registration).is_err());
    registration["effects_range"][0] = json!(6);
    fs::write(root.join("media/sprites#rain.json"), b"{}")?;
    assert!(evidence.read(&image.path).is_err());
    assert!(
        registered_scene(&registration).is_err(),
        "changed sprite selection must fail its pin"
    );
    fs::write(root.join("media/sprites#rain.json"), binding)?;
    fs::write(
        root.join("battle/scenes/rain/effects/effects.jsonc"),
        br#"{"programs":[[]]}"#,
    )?;
    assert!(
        registered_scene(&registration).is_err(),
        "changed effect input must fail its pin"
    );
    fs::write(
        root.join("battle/scenes/rain/effects/effects.jsonc"),
        serde_json::to_vec(&artwork)?,
    )?;
    fs::write(root.join("evidence/effects.bin"), b"changed original")?;
    assert!(
        registered_scene(&registration).is_err(),
        "changed original input must fail its pin"
    );
    assert!(
        Evidence::parse(&registration["scene"]["files"]["battle/scenes/rain/scene.jsonc"]).is_err(),
        "an old single-file scene pin must not activate an old cooked reader"
    );
    Ok(())
}

#[test]
fn original_template_receipt_is_independent_of_current_order() -> Result<()> {
    let value = json!({"version":1,"entry":"effects.json","files":{"effects.json":{"path":"unused","sha256":"unused"}},
        "source":{"path":"unused","sha256":"unused"},"effect_templates":[[19],[2,7],[0]]});
    let evidence = Evidence::parse(&value)?;
    assert_eq!(evidence.current_template(19)?, 0);
    assert_eq!(evidence.current_template(7)?, 1);
    assert_eq!(evidence.source_template(2)?, 0);
    assert!(evidence.current_template(8).is_err());
    assert!(evidence.source_template(3).is_err());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; reads one enemy without cooking"]
fn enemy_evidence_retains_named_rules_and_selected_actions() -> Result<()> {
    use resonance_content::{battle_enemy, library::Library, prepared::Files};
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
    let work = tempfile::tempdir()?;
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = Library::open(Path::new(&root), &[])?.prepare(diagnostics, &|| false);
    let key = snapshot
        .document::<resonance_content::resources::NativeBindings<battle_enemy::document::Entry>>(
            battle_enemy::document::MAPPINGS,
        )?
        .target(0)?
        .clone();
    let entry = key.entry_path();
    let expected = battle_enemy::document::capture(&mut snapshot, &key, &mut Default::default())?;
    let captured = Files::from_snapshot(snapshot)?;
    let mut files = BTreeMap::new();
    for (name, bytes) in captured.iter() {
        let binding = captured.resolve(name)?;
        let path = binding.source.as_str();
        if !files.contains_key(path) {
            files.insert(path.to_owned(), pin(work.path(), path, bytes)?);
        }
    }
    let mut media = BTreeMap::new();
    for (name, binding) in captured.bindings() {
        let path = format!("media/{name}.json");
        media.insert(
            name,
            pin(work.path(), &path, &serde_json::to_vec(binding)?)?,
        );
    }
    // Compare the actual selected inputs, without claiming native-byte parity.
    let source = pin(
        work.path(),
        "fixture-source.bin",
        b"enemy expansion fixture",
    )?;
    let evidence = Evidence::parse(&json!({
        "version": 1, "entry": entry, "files": files, "media": media, "source": source
    }))?;
    let (actual, _) = evidence.enemy(0)?;
    let actions = captured.catalogue::<action::Definition>()?;
    let selected = actions.select(expected.actions.into_keys())?;
    assert!(
        selected
            .keys()
            .all(|key| captured.contains_key(&key.entry_path()))
    );
    observe!(
        serde_json::to_value(&actual.rules)? => serde_json::to_value(&expected.definition)?,
        actual.actions.len() => selected.len(),
    );
    for (key, action) in selected.iter() {
        observe!(serde_json::to_value(actual.actions.get(key)?)? => serde_json::to_value(action)?);
    }
    for (index, row) in expected.definition.actions.rows.iter().enumerate() {
        let track = row
            .execution
            .as_ref()
            .and_then(|choice| choice.action())
            .map(|key| selected.get(key))
            .transpose()?
            .and_then(action::Definition::enemy);
        observe!(serde_json::to_value(actual.track(index)?)? => serde_json::to_value(track)?);
    }
    assert!(
        actual
            .actions
            .values()
            .filter_map(action::Definition::enemy)
            .any(|track| {
                track.events().iter().any(|(_, event)| {
                    matches!(
                        event,
                        resonance_content::battle_action::EnemyEvent::Projectile { .. }
                    )
                })
            })
    );
    assert!(
        evidence.enemy(1).is_err(),
        "enemy ID must match the pinned owner"
    );
    Ok(())
}
