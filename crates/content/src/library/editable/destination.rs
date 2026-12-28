//! Check the destination before materializing an editable replacement.
use super::*;

pub(super) fn preflight(asset: &Asset, root: &Path) -> Result<PathBuf> {
    let output = root.join(&asset.replacement);
    reject_links(&output)?;
    ensure!(
        root.is_dir(),
        "choose an existing mod root. Create one with `resonance mod init {}`",
        root.display()
    );

    let index = &asset.library.index;
    let destination = Source::directory(root)?.origin();
    let position = index
        .layers
        .iter()
        .position(|layer| layer.source.origin() == destination);
    ensure!(
        position != Some(0),
        "choose a mod directory outside the base library"
    );
    // A disabled mod still owns its declarations, but none of its scripts
    // need to run. Enabled mods already have a complete inventory.
    let disabled;
    let package = if let Some(position) = position {
        &asset.packages[position]
    } else {
        let mut layer = Layer::package(root)?;
        disabled = selection::Choices::default().scan(&mut layer)?.package;
        check_translation(asset, &layer, &disabled)?;
        &disabled
    };
    if let Some(source) = package.supplier(&asset.name)? {
        anyhow::bail!(
            "{} already supplies {} through {source}. Edit that declaration or export to another mod",
            root.display(),
            asset.name
        );
    }
    // A language-specific file wins over a general one in the same mod.
    // Check the declarations even when the destination isn't enabled.
    if asset.name == asset.owner && matches!(asset.kind, Kind::Media(_) | Kind::File) {
        let localized = format!("localization/{}/{}", Language::English.name(), asset.name);
        if let Some(source) = package.supplier(&localized)? {
            anyhow::bail!(
                "{} would be hidden by {source} in {}. Edit {localized} there instead",
                asset.name,
                root.display()
            );
        }
    }
    if asset.replacement != asset.name {
        ensure!(
            package.supplier(&asset.replacement)?.is_none(),
            "{} already exists",
            output.display()
        );
    }
    if let Some(position) = position {
        let file = &index.files[&asset.owner];
        // A full replacement erases the previous property writers. An export
        // before it could still change what intervening overlays read.
        if let Some(owner) = file.layer.filter(|&ordinal| ordinal > position) {
            anyhow::bail!(
                "{} would be hidden by {}. Export to a mod that loads after that layer",
                asset.name,
                index.layers[owner].contribution(&asset.owner)
            );
        }
        // A translation needs an owner when its layer loads, even if a
        // later mod would supply both the owner and its translation.
        if asset.name != asset.owner {
            let first = asset
                .overrides()
                .first()
                .map_or(&asset.source.layer, |entry| &entry.previous);
            ensure!(
                index.layers[..=position]
                    .iter()
                    .any(|entry| &entry.name == first),
                "{} needs {} from {first}. Choose a mod that loads after it",
                asset.name,
                asset.owner
            );
        }
        // Translations load after this layer's edits.
        check_order(asset, position + usize::from(asset.name != asset.owner))?;
    }
    Ok(output)
}

// A localization diff needs the original lines even if a later edit
// has replaced all its properties in the final document.
fn check_translation(asset: &Asset, layer: &Layer, package: &PackageInventory) -> Result<()> {
    let conflict = if matches!(asset.kind, Kind::Document) && asset.name == asset.owner {
        package.translation_diff(&asset.owner)
    } else {
        layer
            .translations
            .document(&asset.owner)
            .filter(|path| path.ends_with(".patch") || *path == asset.name)
    };
    if let Some(path) = conflict {
        anyhow::bail!(
            "{} would change the input to {}. Export to a mod that loads after that layer",
            asset.name,
            layer.contribution(path)
        );
    }
    Ok(())
}

fn check_order(asset: &Asset, start: usize) -> Result<()> {
    let remaining = asset
        .library
        .index
        .layers
        .get(start..)
        .context("invalid mod position")?;
    for (layer, package) in remaining.iter().zip(&asset.packages[start..]) {
        check_translation(asset, layer, package)?;
    }

    // A full document contains every resolved property, including English
    // translations. Moving any of them earlier can change what overlays
    // read, even when those overlays only write to other documents.
    // Preflight already checked physical owners. Only scripts and messages
    // can have a text patch in addition to the selected file.
    let text = matches!(asset.kind, Kind::Script | Kind::Messages).then_some(("$", &asset.source));
    let edits = asset.library.property_sources(&asset.owner);
    for (property, source) in text.into_iter().chain(edits) {
        if !remaining.iter().any(|layer| layer.name == source.layer) {
            continue;
        }
        // A sparse translation can leave the patched property untouched. A
        // change to a whole parent (e.g. a resized array) covers its children.
        if matches!(asset.kind, Kind::Document)
            && asset.name != asset.owner
            && !asset
                .translation()?
                .properties
                .iter()
                .any(|path| path.starts_with(property) || property.starts_with(path))
        {
            continue;
        }
        anyhow::bail!(
            "{} already includes edits from {source}. Export to a mod that loads after that layer",
            asset.name
        );
    }
    Ok(())
}

#[test]
fn composed_exports_must_load_after_their_edits() -> Result<()> {
    use crate::library::tests::Fixture;
    use serde_json::json;

    let f = Fixture::new();
    let root = f.0.path();
    let base = root.join("base");
    let directory = root.join("mods");
    for name in ["000100-early", "000200-fee", "000300-late"] {
        init_mod(&directory.join(name))?;
    }
    let apple = "items/apple/item.jsonc";
    let berry = "items/berry/item.jsonc";
    let pear = "items/pear/item.jsonc";
    for path in [apple, berry, pear] {
        f.publish(
            "base",
            path,
            json!({"category":"gel","price":50,"text":{"name":"Fruit"}}),
        );
    }
    f.write(
        "mods/000200-fee/overlay.sym",
        br#"script assets; use assets::Library;
        pub fn patch(original: Library) -> Library {
            let mut library = original;
            library.items["items/apple"].price = original.items["items/apple"].price + 10;
            library.items["items/berry"].price = library.items["items/apple"].price;
            return library;
        }"#,
    );
    let french = format!("localization/french/{apple}");
    f.publish("base", &french, json!({"/text/name":"Pomme"}));
    f.publish(
        "mods/000200-fee",
        "items/lime/item.jsonc",
        json!({"category":"gel","price":20,"text":{"name":"Lime"}}),
    );
    let lime = "localization/french/items/lime/item.jsonc";
    f.publish("mods/000200-fee", lime, json!({"/text/name":"Citron"}));
    let mods = discover_mods(&directory)?;
    let item = Asset::open(&base, &mods, apple)?;
    assert!(item.destination(&directory).is_err());
    let nested = mods[0].join("custom");
    fs::create_dir(&nested)?;
    assert!(item.destination(&nested).is_err());
    let late_owner = Asset::open(&base, &mods, lime)?;
    assert!(late_owner.destination(&mods[0]).is_err());
    late_owner.destination(&mods[2])?;
    // The sparse translation contains only the name and is safe before the fee.
    let translated = Asset::open(&base, &mods, &french)?;
    assert_eq!(translated.destination(&mods[0])?, mods[0].join(&french));
    for target in &mods[..2] {
        let error = item.destination(target).unwrap_err();
        assert!(error.to_string().contains("overlay.sym"), "{error}");
    }
    assert_eq!(item.destination(&mods[2])?, mods[2].join(apple));
    init_mod(&root.join("new"))?;
    assert_eq!(
        item.destination(&root.join("new"))?,
        root.join("new").join(apple)
    );
    let other = Asset::open(&base, &mods, pear)?;
    assert_eq!(other.destination(&mods[1])?, mods[1].join(pear));

    // Exporting Apple's final price before the fee would raise Berry to 110.
    f.publish(
        "mods/000300-late",
        &format!("localization/english/{apple}"),
        json!({"/price":100}),
    );
    let localized = Asset::open(&base, &mods, apple)?;
    let error = localized.destination(&mods[0]).unwrap_err();
    assert!(
        error.to_string().contains("localization/english"),
        "{error}"
    );
    // Overlays can also read a property without ever writing it.
    f.write(
        "mods/000200-fee/overlay.sym",
        br#"script assets; use assets::Library;
        pub fn patch(original: Library) -> Library {
            let mut library = original;
            library.items["items/berry"].price = original.items["items/apple"].price;
            return library;
        }"#,
    );
    let localized = Asset::open(&base, &mods, apple)?;
    let error = localized.destination(&mods[0]).unwrap_err();
    assert!(
        error.to_string().contains("localization/english"),
        "{error}"
    );

    f.write(
        "mods/000300-late/items/berry/item.patch.sym",
        br#"script assets; use assets::Item;
        pub fn patch(original: Item) -> Item {
            let mut item = original;
            item.price = original.price + 10;
            return item;
        }"#,
    );
    let patched = Asset::open(&base, &mods, berry)?;
    let error = patched.destination(&mods[1]).unwrap_err();
    assert!(error.to_string().contains("item.patch.sym"), "{error}");

    f.publish(
        "mods/000300-late",
        apple,
        json!({"category":"gel","price":100,"text":{"name":"Fruit"}}),
    );
    let replaced = Asset::open(&base, &mods, apple)?;
    let error = replaced.destination(&mods[0]).unwrap_err();
    assert!(error.to_string().contains("mod late"), "{error}");
    assert!(!mods[0].join(apple).exists());
    Ok(())
}
