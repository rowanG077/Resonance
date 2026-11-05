use super::*;

#[test]
#[ignore = "requires current opening field/menu assets; no output devices"]
fn malformed_optional_label_is_admitted_before_startup_and_rejected_on_use() -> Result<()> {
    use resonance_content::menu_data::{ItemUse, MenuData};
    use resonance_game::menu::{Menu, Page, Resources};
    let root = asset_root();
    let package = iselia_package(&root)?;
    let field = package.assets.key.clone();
    let healthy = package.files;
    let mut checkpoint = field_checkpoint(&healthy)?;
    let original = MenuData::load(&healthy)?;
    let item = original
        .items
        .iter()
        .find_map(|(key, item)| {
            matches!(item.field_use, Some(ItemUse::EncounterRate { rate: 1 })).then(|| key.clone())
        })
        .context("fixture has no Holy Bottle")?;
    checkpoint.progress.party.items = [(item.clone(), 1)].into();
    let item_ui = original.item_ui_handle(&item)?;
    let namespace = healthy.library().context("fixture namespace is missing")?;
    let bad_title: resonance_content::titles::Key = native_key(namespace, 1)?;
    let good_title: resonance_content::titles::Key = native_key(namespace, 2)?;
    let shop: resonance_content::menu_data::world_map::ShopKey = native_key(namespace, 0)?;
    let bad_recipe: resonance_content::cooking::Key = native_key(namespace, 0)?;
    let good_recipe: resonance_content::cooking::Key = native_key(namespace, 1)?;
    let mut source = namespace.snapshot();
    let overrides = tempfile::tempdir()?;
    init_mod(overrides.path())?;
    // Change only presentation fields, retaining the underlying gameplay records.
    use resonance_content::menu_data::{PRESENTATION_PATH, WORLD_MAP_PATH};
    let mut edit = |path: &str, apply: fn(&mut serde_json::Value)| {
        let mut document = source.json(path, resonance_content::preparation::JSON_LIMIT)?;
        apply(&mut document);
        write_layer(
            overrides.path(),
            path,
            serde_json::to_vec_pretty(&document)?,
        )
    };
    edit(PRESENTATION_PATH, |d| {
        d["labels"]["holy_aura"] = serde_json::json!({"unexpected":"object"});
        d["status"]["technical_type"] = false.into();
    })?;
    edit(WORLD_MAP_PATH, |d| d["names"]["sylvarant"] = false.into())?;
    for path in [bad_title.entry_path(), bad_recipe.entry_path()] {
        edit(&path, |d| d["text"]["description"] = false.into())?;
    }
    edit(resonance_content::ex_skills::PATH, |d| {
        d["labels"]["title"] = serde_json::json!({"unexpected":"object"})
    })?;
    edit(resonance_content::strategy::PATH, |d| {
        d["keyboard"]["rows"] = serde_json::json!([1, 2])
    })?;
    let library = Library::open_paths(&root, &[overrides.path().to_owned()])?;
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let loaded = FieldPackage::capture(
            &library,
            &field,
            &mut Default::default(),
            || false,
            diagnostics.clone(),
        )
        .and_then(|package| {
            Session::load_prepared(Arc::new(package), Some(checkpoint.clone()), None)
        });
        assert!(
            diagnostics
                .entries()
                .iter()
                .any(|entry| entry.scope == "menu label holy_aura")
        );
        if paranoid {
            assert!(loaded.is_err());
            continue;
        }
        let session = loaded?;
        assert_shared_definitions(&session);
        let data = session.field().menu_data().unwrap();
        let item_name = |data: &MenuData| -> Result<_> {
            Ok(data.items_text()?.items[&item]
                .as_ref()
                .unwrap()
                .name
                .clone())
        };
        observe!(
            data.label("holy_aura").is_err(), data.presentation.world_map.is_none(),
            data.world_map_text().is_err(), data.title_text(&bad_title).is_err(),
            data.title_text(&good_title)?.name => original.title_text(&good_title)?.name,
            data.shop_text(&shop)? => original.shop_text(&shop)?,
            data.strategy_text()?.keyboard().is_err(),
            data.strategy_presets()? => original.strategy_presets()?,
            data.ex_skill_text().is_err(), data.status_text().is_err(),
            data.cooking_text()?.recipe(&bad_recipe).is_err(),
            data.cooking_text()?.recipe(&good_recipe)?.name => original.cooking_text()?.recipe(&good_recipe)?.name,
            item_name(data)? => item_name(&original)?,
        );
        let mut menu = Menu::new(
            Page::Items,
            Some(resonance_game::Checkpoint::Field(checkpoint.clone())),
            false,
        );
        menu.resources = Some(Arc::new(Resources {
            session: session.data().clone(),
            data: data.clone(),
            files: session.files(),
            scripts: Some(session.field_package().menu_scripts.clone()),
        }));
        let category = original.items[&item].inventory_category().unwrap();
        menu.ui.set("menu::items_state::category", category as i32);
        let before = serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress().party)?;
        observe!(
            menu.inventory_items(category as usize, false) => [item_ui],
            menu.step(press(Button::Accept)) => Some(4),
            menu.notice.as_deref().is_some_and(|text| text.contains("Item notice unavailable")),
            menu.take_failure().is_none(),
            serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress().party)? => before,
            menu.page() => Page::Items,
            diagnostics.entries().iter().any(|e| e.scope == "Item notice unavailable"),
        );
        menu.step(press(Button::Cancel));
        assert!(menu.notice.is_none());
        menu.step(press(Button::Cancel));
        menu.step(press(Button::Cancel));
        for _ in 0..60 {
            if menu.page() == Page::Main {
                break;
            }
            menu.step(FieldInput::default());
        }
        assert_eq!(menu.page(), Page::Main);

        let invalid_gameplay = tempfile::tempdir()?;
        init_mod(invalid_gameplay.path())?;
        write_layer(
            invalid_gameplay.path(),
            &item.entry_path(),
            serde_json::to_vec(&"malformed gameplay record")?,
        )?;
        assert!(Library::open_paths(&root, &[invalid_gameplay.path().to_owned()]).is_err());
    }
    Ok(())
}
