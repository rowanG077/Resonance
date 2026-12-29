//! A menu owns its script and artwork. Its incoming links can add commands to
//! other screens without replacing those screens' source or metadata.
use crate::{
    diagnostics::Diagnostics, library::Snapshot, preparation::ASSET_LIMIT, resources::Resource,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use symphonia_script::AssetSchema;

pub use crate::items::Icon as Image;
pub type Key = crate::resources::Key<Screen>;

/// Which gameplay context to request when another script opens this screen.
/// A request never bypasses the owning scene's admission checks.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    Script,
    /// Only the scene or a validated game operation can open this screen.
    Scene,
    Cooking,
    Equip,
    ExSkills,
    Items,
    Status,
    Strategy,
    Synopsis,
    System,
    Tech,
    Unison,
}

/// Maximum image name length in bytes, also enforced on each draw command.
pub const IMAGE_NAME_LIMIT: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize, AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    pub module: String,
    #[serde(default)]
    pub access: Access,
    /// Optional read-only drawing task, selected by page::paint().
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint: Option<String>,
    /// Each parent lists this screen using the corresponding entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub entries: BTreeMap<Key, Entry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub images: BTreeMap<String, Image>,
}

#[derive(Debug, Clone, Serialize, Deserialize, AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub order: i32,
    pub label: String,
    /// Ask Main to choose a party member before opening this command.
    #[serde(default)]
    pub pick_character: bool,
    /// The caller can keep its own layout visible while the child opens.
    #[serde(default)]
    pub overlay: bool,
}

impl std::borrow::Borrow<str> for Key {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl Resource for Screen {
    const FAMILY: &'static str = "menu-screen";
    const ROOT: &'static str = "menus";
    const ENTRY: &'static str = "screen.jsonc";

    fn validate(&self) -> Result<()> {
        let valid_label = |text: &str, limit| {
            !text.trim().is_empty() && text.len() <= limit && !text.chars().any(char::is_control)
        };
        let validate_module = |role: &str, module: &str| -> Result<()> {
            ensure!(
                module.split("::").all(crate::script_identifier),
                "invalid {role} module {module:?}"
            );
            Ok(())
        };
        validate_module("menu", &self.module)?;
        if let Some(module) = &self.paint {
            validate_module("paint", module)?;
        }
        for (parent, entry) in &self.entries {
            ensure!(
                valid_label(&entry.label, 4096),
                "invalid menu label for {parent}"
            );
        }
        for (name, image) in &self.images {
            ensure!(
                valid_label(name, IMAGE_NAME_LIMIT),
                "invalid menu image name {name:?}"
            );
            crate::library::validate_path(&image.image)?;
            ensure!(
                crate::contains_rect(image.size, image.rect),
                "menu image {name:?} rectangle {:?} is empty or outside {:?}",
                image.rect,
                image.size
            );
        }
        Ok(())
    }
}

/// Missing artwork follows the other UI textures' diagnostic policy. The mod
/// checker passes strict diagnostics to require every declared image.
pub fn capture_images(
    snapshot: &mut Snapshot,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let font_path = crate::menu::MenuArt::FONT_PATH;
    if snapshot.library().contains_key(font_path) {
        diagnostics.preload("menu font", cancelled, || {
            let font = snapshot.capture_resource(&crate::font::Key::from_entry_path(font_path)?)?;
            let bytes = snapshot.read(&font.texture, ASSET_LIMIT)?;
            resonance_asset_writer::texture::dimensions(&bytes)
                .with_context(|| format!("{font_path} refers to {}", font.texture))
        })?;
    }
    let screens = snapshot.capture_catalogue::<Screen>(cancelled)?;
    for (key, screen) in screens.iter() {
        for (name, image) in &screen.images {
            diagnostics.preload("menu image", cancelled, || {
                snapshot
                    .read(&image.image, ASSET_LIMIT)
                    // The declared atlas uses logical coordinates. A replacement
                    // texture may have a different physical resolution.
                    .and_then(|bytes| resonance_asset_writer::texture::dimensions(&bytes))
                    .with_context(|| format!("{key} image {name:?} refers to {}", image.image))
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Library, init_mod, tests::Fixture};
    use serde_json::json;

    fn french<const N: usize>(fixture: &Fixture, layers: [&str; N]) -> Result<Library> {
        let root = fixture.0.path();
        let mods = layers.map(|name| root.join(name));
        for layer in &mods {
            init_mod(layer)?;
        }
        Library::open_paths_with_languages(&root.join("base"), &mods, "french", "english")
    }

    #[test]
    fn layers_add_translate_and_patch_entries_by_parent_key() -> Result<()> {
        let fixture = Fixture::new();
        let main = Key::new("menus/main")?;
        let child = Key::new("menus/example/help")?;
        let old = fixture.open(&[])?;
        assert!(old.catalogue::<Screen>()?.is_empty());
        capture_images(&mut old.snapshot(), &Diagnostics::new(true), &|| false)?;

        fixture.publish(
            "help",
            "menus.collection.jsonc",
            json!({(child.entry_path()): {
                "module": "example::help",
                "entries": {"menus/main": {"order": 10, "label": "Help"}}
            }}),
        );
        // A later layer can supply the parent, but a missing parent is an error.
        assert!(fixture.open(&["help"]).is_err());
        fixture.publish("root", &main.entry_path(), json!({"module":"menu::main"}));
        fixture.write(
            "edit/menus/example/help/screen.patch.sym",
            br#"script assets; use assets::MenuScreen;
            pub fn patch(original: MenuScreen) -> MenuScreen {
                let mut screen = original;
                screen.entries["menus/main"].order = 25;
                screen.entries["menus/main"].pick_character = true;
                return screen;
            }"#,
        );
        fixture.publish(
            "edit",
            "localization/french/menus/example/help/screen.jsonc",
            json!({"/entries/menus~1main/label":"Aide"}),
        );
        let library = french(&fixture, ["help", "root", "edit"])?;
        let screens = library.catalogue::<Screen>()?;
        let entry = &screens.get(&child)?.entries[&main];
        assert_eq!((entry.order, entry.label.as_str()), (25, "Aide"));
        assert!(entry.pick_character);
        assert_eq!(
            library
                .asset_reference("game::ui::Screen", child.as_str())?
                .family,
            Screen::FAMILY
        );
        Ok(())
    }

    #[test]
    fn image_capture_respects_selection_diagnostics_and_cancellation() -> Result<()> {
        let fixture = Fixture::new();
        fixture.publish(
            "help",
            "menus/help/screen.jsonc",
            json!({
                "module": "example::help",
                "images": {"book":{"image":"ui/book.ktx2","rect":[4,8,4,8],"size":[8,16]}}
            }),
        );
        let strict = Diagnostics::new(true);
        let tolerant = Diagnostics::default();
        let library = fixture.open(&["help"])?;
        assert!(capture_images(&mut library.snapshot(), &strict, &|| false).is_err());
        capture_images(&mut library.snapshot(), &tolerant, &|| false)?;
        assert!(tolerant.has_errors());
        fixture.write("help/ui/book.ktx2", b"invalid image");
        let invalid = fixture.open(&["help"])?;
        assert!(capture_images(&mut invalid.snapshot(), &strict, &|| false).is_err());

        let translated = resonance_asset_writer::ktx2::encode_levels(2, 4, &[&[255; 32]])?;
        fixture.write("help/localization/french/ui/book.ktx2", &translated);
        let library = french(&fixture, ["help"])?;
        let mut snapshot = library.snapshot();
        assert!(capture_images(&mut snapshot, &tolerant, &|| true).is_err());
        capture_images(&mut snapshot, &strict, &|| false)?;
        assert!(snapshot.contains_key("ui/book.ktx2"));
        assert_eq!(&*snapshot.read("ui/book.ktx2", ASSET_LIMIT)?, translated);
        Ok(())
    }

    #[test]
    fn reject_invalid_module_labels_and_image_bounds() -> Result<()> {
        let screen: Screen = serde_json::from_value(json!({
            "module":"menu::main",
            "entries":{"menus/start":{"order":0,"label":"Start"}},
            "images":{"star":{"image":"ui/star.ktx2","rect":[0,0,1,1],"size":[1,1]}}
        }))?;
        screen.validate()?;
        for module in ["", "menu/main", "menu::", "menu::1main"] {
            let mut invalid = screen.clone();
            invalid.module = module.into();
            assert!(invalid.validate().is_err());
            invalid.module = screen.module.clone();
            invalid.paint = Some(module.into());
            assert!(invalid.validate().is_err());
        }
        let mut invalid = screen.clone();
        invalid.entries.values_mut().next().unwrap().label = " ".into();
        assert!(invalid.validate().is_err());
        for rect in [[0, 0, 0, 1], [1, 0, 1, 1], [0, u32::MAX, 1, 1]] {
            let mut invalid = screen.clone();
            invalid.images.get_mut("star").unwrap().rect = rect;
            assert!(invalid.validate().is_err());
        }
        let mut invalid = screen;
        let mut image = invalid.images.remove("star").unwrap();
        invalid
            .images
            .insert("x".repeat(IMAGE_NAME_LIMIT + 1), image.clone());
        assert!(invalid.validate().is_err());
        image.image = "../star.ktx2".into();
        invalid.images = [("star".into(), image)].into();
        assert!(invalid.validate().is_err());
        Ok(())
    }
}
