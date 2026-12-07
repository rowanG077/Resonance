use super::*;
use crate::{
    diagnostics::Diagnostics,
    library::{Library, tests::Fixture},
    prepared::Files,
};
use serde_json::json;
use std::path::PathBuf;

fn installed(extra: &[PathBuf]) -> Result<Library> {
    let root = crate::library::tests::installed_root()?;
    let mods = std::env::var_os("RESONANCE_TEST_MOD_ASSETS")
        .map(PathBuf::from)
        .into_iter()
        .chain(extra.iter().cloned())
        .collect::<Vec<_>>();
    Library::open_paths(&root, &mods)
}
fn fixture(extra: &[PathBuf]) -> Result<Files> {
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = installed(extra)?.snapshot();
    crate::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    Files::from_snapshot(snapshot, || false, diagnostics)
}

crate::scenarios! {
    setup { let files = fixture(&[])?; }

    #[ignore = "requires named menu library; checks catalogue references without media conversion"]
    current_menu_references_follow_supplied_catalogue_sizes {
        let namespace = files.library().context("missing prepared library")?;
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
        let mut monster = namespace.entry(&monster_key)?.clone();
        let added_item = crate::items::Key::new("items/book-added-owner")?;
        monster.drops[0] = Some(added_item.clone());
        let layer = Fixture::new();
        let mods = layer.packages(["book"])?;
        layer.publish("book", &monster_key.entry_path(), &monster);
        assert!(installed(&mods).is_err());
        layer.publish("book", &added_item.entry_path(), json!({"category":"gel"}));
        let admitted = installed(&mods)?;
        assert_eq!(admitted.entry(&monster_key)?.drops[0], Some(added_item));

        let mut view = namespace.snapshot();
        let mut art = crate::menu::MenuArt::decode(
            &view.read("ui/menu.jsonc", crate::preparation::JSON_LIMIT)?,
            &Diagnostics::new(true),
        )?;
        art.prepare_resources(
            |path| view.read(path, crate::preparation::ASSET_LIMIT),
            namespace,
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
        let pattern = art.windows[&0].patterns;
        art.windows.get_mut(&0).unwrap().patterns = Some([usize::MAX; 5]);
        assert!(art.validate(menu.items.len(), recipes, characters).is_err());
        art.windows.get_mut(&0).unwrap().patterns = pattern;
        art.textures
            .remove(&(crate::menu::MenuArt::PORTRAIT_TEXTURES.end - 1));
    } => [art.validate(menu.items.len(), recipes, characters).is_err()];

    #[ignore = "requires named menu library; checks authored edits and isolated captions"]
    named_menu_edits_retain_ids_order_and_independent_presets {
        let library = files.library().context("missing prepared library")?;
        let original = serde_json::to_value(files.document::<Presentation>(PRESENTATION_PATH)?)?;
        let sections = [
            "/strategy",
            "/cooking",
            "/ex_skills",
            "/names",
            "/titles",
            "/techniques",
            "/shops",
            "/world_map",
        ];
        crate::check::reject_changes::<Presentation>(&original, sections.map(|name| (name, json!({}))));
        let shop = library.native_key::<world_map::Shop>(1)?;
        let item1 = library.native_key::<crate::items::Entry>(1)?;
        let item3 = library.native_key::<crate::items::Entry>(3)?;
        let character = library.native_key::<crate::characters::Entry>(1)?;
        let vendor = library.native_key::<crafting::Vendor>(1)?;
        let mut changed_shop = library.entry(&shop)?.clone();
        changed_shop.name = "A merchant".into();
        changed_shop.stock = [(item3.clone(), 0), (item1.clone(), 1)].into();
        let selected = library.entry(&vendor)?.recipes()[0].clone();
        let mut recipe = library.entry(&selected)?.clone();
        recipe.ingredients = [(item1.clone(), 2)].into();
        let mut world_map = files
            .document::<world_map::document::Document>(WORLD_MAP_PATH)?
            .clone();
        world_map.names[0] = "Home world".into();
        let layer = Fixture::new();
        let mods = layer.packages(["journal"])?;
        layer.publish("journal", &shop.entry_path(), &changed_shop);
        layer.publish("journal", &selected.entry_path(), &recipe);
        layer.publish("journal", WORLD_MAP_PATH, &world_map);
        let changed_files = fixture(&mods)?;
        let changed = MenuData::load(&changed_files)?;
        crate::observe!("edited shop and vendor catalogues";
            changed.world_map.shops[&shop].items() => [item3, item1.clone()];
            changed.presentation.shops.as_ref().unwrap()[&shop] => "A merchant";
            changed.presentation.world_map.as_ref().unwrap().names[0] => "Home world";
            changed.crafting.recipes[&selected].ingredients => [(item1, 2)].into();
            changed.crafting.vendors[&vendor].recipes().len() => 3;
        );
        let retained = MenuData::load(&files)?;
        assert_ne!(
            retained.world_map.shops[&shop].items(),
            changed.world_map.shops[&shop].items()
        );
        let mut malformed = serde_json::to_value(&changed_shop)?;
        malformed["name"] = 42.into();
        layer.publish("journal", &shop.entry_path(), malformed);
        assert!(
            installed(&mods).is_err(),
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
            journal.record(0)?.lines(1)[0].text().texts().next(),
            Some("A modded journal.")
        );
        let mut rename: Value = files.json(RENAME_PATH)?;
        rename["defaults"][character.as_str()] = "Reset preset".into();
        rename["commands"][0] = "Apply".into();
        let mut keys: Vec<_> = rename["keyboard"].as_str().unwrap().chars().collect();
        keys[..26].rotate_left(13);
        rename["keyboard"] = keys.into_iter().collect::<String>().into();
        let renamed: RenameData = serde_json::from_value(rename)?;
        renamed.validate()?;
        assert_eq!(renamed.defaults[&character], "Reset preset");
        assert_eq!(renamed.commands[0], "Apply");
        assert_eq!(&renamed.keyboard[..13], "NOPQRSTUVWXYZ");
        let mut legacy = original;
        legacy["version"] = 37.into();
    } => [serde_json::from_value::<Presentation>(legacy).is_err()];
}
