//! Check the destination before materializing an editable replacement.
use super::*;
use crate::Required;

pub(super) fn preflight(asset: &Asset, root: &Path) -> Result<PathBuf> {
    let output = root.join(&asset.replacement);
    reject_links(&output)?;
    root.is_dir().require_with(|| {
        format!(
            "choose an existing mod root. Create one with `resonance mod init {}`",
            root.display()
        )
    })?;

    let index = &asset.library.index;
    let destination = Source::directory(root)?.origin();
    let position = index
        .layers
        .iter()
        .position(|layer| layer.source.origin() == destination);
    (position != Some(0)).require("choose a mod directory outside the base library")?;
    // A disabled mod still owns its declarations, but none of its scripts
    // need to run. Enabled mods already have a complete inventory.
    let disabled;
    let package = if let Some(position) = position {
        &asset.packages[position]
    } else {
        disabled = selection::Choices::default().scan(None, Layer::package(root)?)?;
        check_translation(asset, &disabled.layer, &disabled.package)?;
        &disabled.package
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
        package
            .supplier(&asset.replacement)?
            .is_none()
            .require_with(|| format!("{} already exists", output.display()))?;
    }
    if let Some(position) = position {
        let file = &index.files[asset.owner.as_str()];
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
            index.layers[..=position]
                .iter()
                .any(|entry| &entry.name == first)
                .require_with(|| {
                    format!(
                        "{} needs {} from {first}. Choose a mod that loads after it",
                        asset.name, asset.owner
                    )
                })?;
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
            .get(&asset.owner)
            .map(Arc::as_ref)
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
    use crate::library::tests::{Destination::*, Fixture};
    use serde_json::json;

    let f = Fixture::new();
    let directory = f.path("mods");
    let fee = "mods/000200-fee";
    let late = "mods/000300-late";
    let [early, middle, last] = f.packages(["mods/000100-early", fee, late])?;
    let apple = "items/apple/item.jsonc";
    let berry = "items/berry/item.jsonc";
    let pear = "items/pear/item.jsonc";
    let french = format!("localization/french/{apple}");
    let lime = "localization/french/items/lime/item.jsonc";
    let fruit = |price| json!({"category":"gel","price":price,"text":{"name":"Fruit"}});
    for path in [apple, berry, pear] {
        f.base(path, fruit(50));
    }
    f.base(&french, json!({"/text/name":"Pomme"}));
    crate::check::install! { f, fee;
        "items/lime/item.jsonc" => json {"category":"gel","price":20,"text":{"name":"Lime"}};
        lime => json {"/text/name":"Citron"};
    }
    f.overlay(
        fee,
        r#"
        library.items["items/apple"].price = original.items["items/apple"].price + 10;
        library.items["items/berry"].price = library.items["items/apple"].price;
    "#,
    );
    let mods = discover_mods(&directory)?;
    let nested = early.join("custom");
    fs::create_dir(&nested)?;
    let [new] = f.packages(["new"])?;
    f.destinations(
        &mods,
        apple,
        &[
            Reject(&directory),
            Reject(&nested),
            Conflict(&early, "overlay.sym"),
            Conflict(&middle, "overlay.sym"),
            Write(&last, apple),
            Write(&new, apple),
        ],
    )?;
    f.destinations(&mods, lime, &[Reject(&early), Write(&last, lime)])?;
    // The sparse translation contains only the name and is safe before the fee.
    f.destinations(&mods, &french, &[Write(&early, &french)])?;
    f.destinations(&mods, pear, &[Write(&middle, pear)])?;

    // Exporting Apple's final price before the fee would raise Berry to 110.
    f.publish(
        late,
        &format!("localization/english/{apple}"),
        json!({"/price":100}),
    );
    let localized = [Conflict(&early, "localization/english")];
    f.destinations(&mods, apple, &localized)?;
    // The same constraint applies to a property the overlay only reads.
    f.overlay(
        fee,
        r#"library.items["items/berry"].price = original.items["items/apple"].price;"#,
    );
    f.destinations(&mods, apple, &localized)?;

    f.patch(
        late,
        "items/berry/item.patch.sym",
        "Item",
        "let mut item = original; item.price = original.price + 10; return item;",
    );
    f.destinations(&mods, berry, &[Conflict(&middle, "item.patch.sym")])?;
    f.publish(late, apple, fruit(100));
    f.destinations(&mods, apple, &[Conflict(&early, "mod late")])?;
    assert!(!early.join(apple).exists());
    Ok(())
}
