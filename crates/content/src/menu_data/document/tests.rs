use super::*;
use crate::{diagnostics::Diagnostics, library::Library, prepared::Files};
use serde_json::json;
use std::path::PathBuf;

fn fixture(strict: bool) -> Result<Files> {
    let root = PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let mods = std::env::var_os("RESONANCE_TEST_MOD_ASSETS")
        .map(PathBuf::from)
        .into_iter()
        .collect::<Vec<_>>();
    let diagnostics = Diagnostics::new(strict);
    let mut snapshot = Library::open_paths(&root, &mods)?.snapshot();
    crate::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    Files::from_snapshot(snapshot, || false, diagnostics)
}

#[test]
#[ignore = "requires named menu library; checks catalogue references without media conversion"]
fn current_menu_references_follow_supplied_catalogue_sizes() -> Result<()> {
    let files = fixture(true)?;
    let session = crate::session::SessionData::load(&files)?;
    assert_eq!(
        serde_json::to_value(session.game_text(files.diagnostics())?)?,
        serde_json::to_value(crate::session::GameText::load(&files)?)?,
    );
    let mut menu = MenuData::load(&files)?;
    let first = menu
        .techniques
        .keys()
        .next()
        .context("empty arte fixture")?
        .clone();
    let outside = crate::arte::document::Key::new("battle/artes/outside-test-catalogue")?;
    let original = menu.techniques[&first].clone();
    menu.validate_gameplay()?;
    menu.techniques.get_mut(&first).unwrap().prerequisite = Some(outside.clone());
    assert!(menu.validate_gameplay().is_err());
    menu.techniques.get_mut(&first).unwrap().prerequisite = None;
    menu.techniques.get_mut(&first).unwrap().alternatives = vec![outside.clone()];
    assert!(menu.validate_gameplay().is_err());
    menu.techniques.insert_sorted(outside.clone(), original);
    menu.techniques.get_mut(&first).unwrap().prerequisite = Some(outside);
    menu.validate_gameplay()?;
    let item = menu
        .items
        .keys()
        .next()
        .context("empty item fixture")?
        .clone();
    let present = menu.items.keys().last().unwrap().clone();
    let missing = crate::items::Key::new("items/outside-test-catalogue")?;
    let item_count = menu.items.len();
    menu.items.get_mut(&item).unwrap().transforms_to = Some(present);
    menu.validate_gameplay()?;
    menu.monsters()?.validate(item_count)?;
    menu.items.get_mut(&item).unwrap().transforms_to = Some(missing.clone());
    assert!(menu.validate_gameplay().is_err());
    let added = menu.items[&item].clone();
    menu.items.insert_sorted(missing, added);
    menu.validate_gameplay()?;
    menu.monsters()?.validate(menu.items.len())?;

    // The book's persistent item references are admitted through actual source
    // metadata, including an installed item with no native selector.
    let monster_key = menu
        .monsters()?
        .records
        .keys()
        .next()
        .context("empty monster fixture")?
        .clone();
    let mut monster = files
        .catalogue::<crate::monster::Monster>()?
        .get(&monster_key)?
        .clone();
    let added_item = crate::items::Key::new("items/book-added-owner")?;
    monster.drops[0] = Some(added_item.clone());
    let layer = tempfile::tempdir()?;
    let path = layer.path().join(monster_key.entry_path());
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, serde_json::to_vec(&monster)?)?;
    let root = PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let mut layers: Vec<_> = std::env::var_os("RESONANCE_TEST_MOD_ASSETS")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    layers.push(layer.path().to_owned());
    assert!(Library::open_paths(&root, &layers).is_err());
    let path = layer.path().join(added_item.entry_path());
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, br#"{"category":"gel"}"#)?;
    let admitted = Library::open_paths(&root, &layers)?;
    assert_eq!(
        admitted
            .catalogue::<crate::monster::Monster>()?
            .get(&monster_key)?
            .drops[0],
        Some(added_item)
    );

    let namespace = files.library().context("missing prepared library")?.clone();
    let mut view = namespace.snapshot();
    let mut art = crate::menu::MenuArt::decode(
        &view.read("ui/menu.jsonc", crate::preparation::JSON_LIMIT)?,
        &Diagnostics::new(true),
    )?;
    art.prepare_resources(
        |path| view.read(path, crate::preparation::ASSET_LIMIT),
        &namespace,
    )?;
    let recipes = files.catalogue::<crate::cooking::Recipe>()?.len();
    let characters = files.catalogue::<crate::characters::Entry>()?.len();
    art.validate(item_count, recipes, characters)?;
    assert!(art.validate(menu.items.len(), recipes, characters).is_err());
    let sprites = art
        .sprites
        .rects
        .get_mut(&crate::menu::Sprite::ItemImages)
        .unwrap();
    sprites.push(sprites[1]);
    art.validate(menu.items.len(), recipes, characters)?;
    let pattern = art.windows[&0].patterns[0];
    art.windows.get_mut(&0).unwrap().patterns[0] = usize::MAX;
    assert!(art.validate(menu.items.len(), recipes, characters).is_err());
    art.windows.get_mut(&0).unwrap().patterns[0] = pattern;
    art.textures
        .remove(&(crate::menu::MenuArt::PORTRAIT_TEXTURES.end - 1));
    assert!(art.validate(menu.items.len(), recipes, characters).is_err());
    Ok(())
}

#[test]
#[ignore = "requires named menu library; checks authored edits and isolated captions"]
fn named_menu_edits_retain_ids_order_and_independent_presets() -> Result<()> {
    let files = fixture(true)?;
    let library = files.library().context("missing prepared library")?;
    let original = serde_json::to_value(files.document::<Presentation>(PRESENTATION_PATH)?)?;
    for section in [
        "strategy",
        "cooking",
        "ex_skills",
        "names",
        "titles",
        "techniques",
        "shops",
        "world_map",
    ] {
        let mut misplaced = original.clone();
        misplaced[section] = json!({});
        assert!(serde_json::from_value::<Presentation>(misplaced).is_err());
    }
    let shop = library.native_key::<world_map::Shop>(1)?;
    let item1 = library.native_key::<crate::items::Entry>(1)?;
    let item3 = library.native_key::<crate::items::Entry>(3)?;
    let character = library.native_key::<crate::characters::Entry>(1)?;
    let vendor = library.native_key::<crafting::Vendor>(1)?;
    let mut changed_shop = files.catalogue::<world_map::Shop>()?.get(&shop)?.clone();
    changed_shop.name = "A merchant".into();
    changed_shop.stock = [
        (
            "third".into(),
            world_map::Stock {
                item: item3.clone(),
                order: 0,
            },
        ),
        (
            "first".into(),
            world_map::Stock {
                item: item1.clone(),
                order: 1,
            },
        ),
    ]
    .into();
    let selected = files
        .catalogue::<crafting::Vendor>()?
        .get(&vendor)?
        .recipes()[0]
        .clone();
    let mut recipe = files
        .catalogue::<crafting::Recipe>()?
        .get(&selected)?
        .clone();
    recipe.ingredients = [(item1.clone(), 2)].into();
    let mut world_map = files
        .document::<world_map::document::Document>(WORLD_MAP_PATH)?
        .clone();
    world_map.names["sylvarant"] = "Home world".into();
    let layer = tempfile::tempdir()?;
    let write = |path: &str, value: &serde_json::Value| -> Result<()> {
        let path = layer.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        Ok(std::fs::write(path, serde_json::to_vec(value)?)?)
    };
    write(&shop.entry_path(), &serde_json::to_value(&changed_shop)?)?;
    write(&selected.entry_path(), &serde_json::to_value(&recipe)?)?;
    write(WORLD_MAP_PATH, &serde_json::to_value(world_map)?)?;
    let root = PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let mut mods: Vec<_> = std::env::var_os("RESONANCE_TEST_MOD_ASSETS")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    mods.push(layer.path().to_owned());
    let mut selected_snapshot = Library::open_paths(&root, &mods)?.snapshot();
    crate::preparation::gameplay(&mut selected_snapshot, &Diagnostics::new(true), &|| false)?;
    let changed_files = Files::from_snapshot(selected_snapshot, || false, Diagnostics::new(true))?;
    let changed = MenuData::load(&changed_files)?;
    assert_eq!(
        changed.world_map.shops[&shop].items(),
        [item3, item1.clone()]
    );
    assert_eq!(
        changed.presentation.shops.as_ref().unwrap()[&shop],
        "A merchant"
    );
    assert_eq!(
        changed.presentation.world_map.as_ref().unwrap().names[0],
        "Home world"
    );
    assert_eq!(
        changed.crafting.recipes[&selected].ingredients,
        [(item1, 2)].into()
    );
    assert_eq!(changed.crafting.vendors[&vendor].recipes().len(), 3);
    let retained = MenuData::load(&files)?;
    assert_ne!(
        retained.world_map.shops[&shop].items(),
        changed.world_map.shops[&shop].items()
    );
    let mut malformed = serde_json::to_value(&changed_shop)?;
    malformed["name"] = 42.into();
    write(&shop.entry_path(), &malformed)?;
    assert!(
        Library::open_paths(&root, &mods).is_err(),
        "typed shop metadata is required even when captions are optional"
    );
    let mut journal: Value = files.json(SYNOPSIS_PATH)?;
    let key = journal["mappings"]["0"].as_str().unwrap().to_owned();
    journal["entries"][&key]["text"] = json!(["A modded journal."]);
    let renamed = journal["entries"]
        .as_object_mut()
        .unwrap()
        .remove(&key)
        .unwrap();
    journal["entries"]["opening"] = renamed;
    for target in journal["mappings"].as_object_mut().unwrap().values_mut() {
        if *target == key {
            *target = "opening".into();
        }
    }
    let journal: SynopsisData = serde_json::from_value(journal)?;
    assert_eq!(
        journal.record(0)?.lines(1)[0].0[0].text,
        "A modded journal."
    );
    let mut rename: Value = files.json(RENAME_PATH)?;
    rename["defaults"][character.as_str()] = "Reset preset".into();
    rename["commands"]["confirm"] = "Apply".into();
    rename["keyboard"].as_array_mut().unwrap().swap(0, 1);
    let renamed: RenameData = serde_json::from_value(rename)?;
    renamed.validate()?;
    assert_eq!(renamed.defaults[&character], "Reset preset");
    assert_eq!(renamed.commands[0], "Apply");
    assert_eq!(&renamed.keyboard[..13], "NOPQRSTUVWXYZ");
    let mut legacy = original;
    legacy["version"] = 37.into();
    assert!(serde_json::from_value::<Presentation>(legacy).is_err());
    Ok(())
}
