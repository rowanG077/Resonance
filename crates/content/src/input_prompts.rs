//! Required cooked input icon atlas and its editable layout.
use anyhow::Result;
use std::collections::BTreeMap;

pub const IMAGE_PATH: &str = "ui/controls/input-prompts.ktx2";
pub const MANIFEST_PATH: &str = "ui/controls/input-prompts.jsonc";
pub const LICENSE_PATH: &str = "ui/controls/input-prompts-license.txt";
/// Script-authored controller-help bank. The indices are part of the field
/// script contract; button pixels come exclusively from the configurable atlas.
pub const FIELD_BANK_PATH: &str = "ui/controls/gamecube.jsonc";
pub const FIELD_GLYPHS: usize = 32;
pub const PANEL_GLYPHS: std::ops::RangeInclusive<usize> = 19..=21;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerGlyph {
    Action(crate::input::StandardAction, bool),
    Movement,
    Camera,
    Orders,
    Horizontal,
    Panel,
}
// The same indices select inline text, menu sprites and the three window panels.
macro_rules! controller_glyphs {
    ($($text:ident: $action:expr),+ $(,)?) => {
        pub(crate) const BUTTONS: [&str; FIELD_GLYPHS] = [$(stringify!($text)),+];
        const FIELD_ACTIONS: [ControllerGlyph; FIELD_GLYPHS] = [$($action),+];
    };
}

use crate::input::StandardAction as A;
use ControllerGlyph::*;
controller_glyphs! {
    stick: Movement,
    stick_up: Action(A::MoveUp, false),
    stick_down: Action(A::MoveDown, false),
    stick_right: Action(A::MoveRight, false),
    stick_left: Action(A::MoveLeft, false),
    a: Action(A::Confirm, false),
    a_pressed: Action(A::Confirm, true),
    b: Action(A::Cancel, false),
    b_pressed: Action(A::Cancel, true),
    x: Action(A::Alternate, false),
    x_pressed: Action(A::Alternate, true),
    y: Action(A::Menu, false),
    y_pressed: Action(A::Menu, true),
    l: Action(A::Previous, false),
    l_pressed: Action(A::Previous, true),
    r: Action(A::Next, false),
    r_pressed: Action(A::Next, true),
    start: Action(A::Start, false),
    start_pressed: Action(A::Start, true),
    panel_left: Panel,
    panel_middle: Panel,
    panel_right: Panel,
    z: Action(A::Skit, false),
    z_pressed: Action(A::Skit, true),
    c_stick: Camera,
    c_stick_up: Action(A::CameraUp, false),
    c_stick_down: Action(A::CameraDown, false),
    d_pad: Orders,
    d_pad_up: Action(A::OrderUp, false),
    d_pad_down: Action(A::OrderCancel, false),
    d_pad_right: Action(A::OrderRight, false),
    d_pad_left: Action(A::OrderLeft, false),
}

const EXTENDED_ACTIONS: [ControllerGlyph; 7] = [
    Horizontal,
    Action(A::MoveUp, true),
    Action(A::MoveDown, true),
    Action(A::MoveLeft, true),
    Action(A::MoveRight, true),
    Action(A::CameraUp, true),
    Action(A::CameraDown, true),
];

/// Inline text, menu sprites and the script-created controller bank share
/// the first 32 slots. Menu-only pressed directions follow those slots.
pub fn controller_glyph(id: usize) -> Option<ControllerGlyph> {
    if id < FIELD_GLYPHS {
        Some(FIELD_ACTIONS[id])
    } else {
        EXTENDED_ACTIONS.get(id - FIELD_GLYPHS).copied()
    }
}

#[symphonia_script::asset]
pub struct Atlas {
    pub size: [u32; 2],
    pub icons: BTreeMap<String, [u32; 4]>,
    #[serde(default)]
    pub pressed: BTreeMap<String, [u32; 4]>,
}
impl Atlas {
    pub fn validate(&self) -> Result<()> {
        requirements! {
            "invalid input atlas dimensions" =>
                self.size.into_iter().all(|v| (1..=16384).contains(&v));
            "input atlas needs a fallback button icon" => self.icons.contains_key("button");
        }
        for (name, &[x, y, w, h]) in self.icons.iter().chain(&self.pressed) {
            anyhow::ensure!(
                crate::contains_rect(self.size, [x, y, w, h]),
                "input icon {name} is outside its atlas"
            );
        }
        Ok(())
    }
}

/// Capture required files through the same layered library as other interface art.
pub fn capture(snapshot: &mut crate::library::Snapshot) -> Result<Atlas> {
    let atlas = snapshot.document::<Atlas>(MANIFEST_PATH)?.clone();
    snapshot.read(IMAGE_PATH, crate::preparation::ASSET_LIMIT)?;
    Ok(atlas)
}

#[cfg(any(test, feature = "test-support"))]
pub mod fixture {
    pub const IMAGE: &[u8] = include_bytes!("../../../resources/input-prompts/atlas.ktx2");
    pub const MANIFEST: &[u8] = include_bytes!("../../../resources/input-prompts/atlas.json");
    pub static ATLAS: std::sync::LazyLock<super::Atlas> = std::sync::LazyLock::new(|| {
        serde_json::from_slice(MANIFEST).expect("embedded input atlas manifest")
    });
    pub fn default_atlas() -> &'static super::Atlas {
        &ATLAS
    }
    pub fn test_image() -> &'static [u8] {
        IMAGE
    }
}

#[cfg(test)]
mod tests {
    use super::{fixture::*, *};
    use crate::library::tests::{Fixture, expect_failure};
    use resonance_formats::texture::Pixels;
    use std::{collections::BTreeSet, sync::LazyLock};

    static PIXELS: LazyLock<Pixels> =
        LazyLock::new(|| resonance_formats::texture::ktx2(IMAGE).unwrap().remove(0));
    type Rect = [u32; 4];

    // Compare exported pixels in the original 64px design grid. Keep alpha
    // so comparing two regions also detects changes to their silhouettes.
    fn region([x, y, w, h]: Rect) -> Vec<[u8; 4]> {
        let pixels = PIXELS.rgba.as_chunks::<4>().0;
        let mut tile = Vec::with_capacity((w * h) as usize);
        for row in y..y + h {
            let start = (row * PIXELS.width + x) as usize;
            tile.extend_from_slice(&pixels[start..start + w as usize]);
        }
        assert!(
            tile.iter().any(|pixel| pixel[3] > 0),
            "empty artwork at ({x},{y})"
        );
        tile
    }
    fn pixel([left, top, ..]: Rect, x: u32, y: u32) -> [u8; 4] {
        PIXELS.rgba.as_chunks::<4>().0[((top + y * 4) * PIXELS.width + left + x * 4) as usize]
    }

    #[test]
    fn library_capture_requires_both_assets_and_keeps_mod_overrides() -> Result<()> {
        let files = Fixture::new();
        let load = |layers: &[&str]| capture(&mut files.snapshot(layers)?);
        expect_failure(load(&[]), &[MANIFEST_PATH]);
        files.write(&format!("base/{MANIFEST_PATH}"), MANIFEST);
        expect_failure(load(&[]), &[IMAGE_PATH]);
        files.write(&format!("base/{IMAGE_PATH}"), IMAGE);
        let mut atlas = load(&[])?;
        let changed = [0, 0, 512, 512];
        atlas.icons.insert("key_z".into(), changed);
        files.publish("mod", MANIFEST_PATH, atlas);
        assert_eq!(load(&["mod"])?.icons["key_z"], changed);
        Ok(())
    }

    crate::scenarios! {
        setup { let atlas = &*ATLAS; }

        every_icon_has_a_visible_distinct_pressed_frame {
            assert!(atlas.icons.keys().eq(atlas.pressed.keys()));
            for (name, &normal) in &atlas.icons {
                let pressed = atlas.pressed[name];
                assert_eq!(normal[2..], pressed[2..]);
                assert!(
                    region(normal) != region(pressed),
                    "missing pressed artwork for {name}"
                );
            }
        }

        multipart_controls_keep_unactuated_parts_unchanged {
            for (name, fixed) in [
                ("pad_dpad_up", [42, 23, 14, 18]),
                ("pad_dpad_left", [42, 23, 14, 18]),
                ("stick_l_up", [15, 55, 34, 3]),
                ("button", [15, 54, 34, 4]),
            ] {
                let crop = |[left, top, ..]: Rect| {
                    let [x, y, w, h] = fixed.map(|v| v * 4);
                    region([left + x, top + y, w, h])
                };
                assert!(
                    crop(atlas.icons[name]) == crop(atlas.pressed[name]),
                    "unactuated part changed: {name}"
                );
            }
        }

        every_letter_and_labeled_controller_button_has_distinct_rendered_pixels {
            let distinct = |names: Vec<String>| {
                let tiles: BTreeSet<_> = names.iter().map(|name| region(atlas.icons[name])).collect();
                assert_eq!(tiles.len(), names.len(), "duplicate tiles in {names:?}");
            };
            distinct(('a'..='z').map(|letter| format!("key_{letter}")).collect());
            distinct(
                ["a", "b", "x", "y"]
                    .map(|letter| format!("pad_{letter}"))
                    .into(),
            );
            distinct(atlas.icons.keys().cloned().collect());
            for side in ["l", "r"] {
                for number in 1..=5 {
                    let name = format!("pad_{side}{number}");
                    assert!(atlas.icons.contains_key(&name), "missing {name}");
                    assert!(atlas.pressed.contains_key(&name), "missing pressed {name}");
                }
            }
            assert!(
                atlas
                    .icons
                    .keys()
                    .all(|name| !name.starts_with("mouse") && !name.starts_with("key_arrows"))
            );
            for removed in [
                "keyboard",
                "pad_select",
                "pad_south",
                "pad_east",
                "pad_west",
                "pad_north",
                "pad_left_trigger",
                "pad_right_trigger",
                "pad_left_shoulder",
                "pad_right_shoulder",
                "button_trigger_a",
                "button_trigger_b",
                "button_trigger_c",
            ] {
                assert!(
                    !atlas.icons.contains_key(removed),
                    "uncurated icon {removed}"
                );
            }
        }
    }
    #[test]
    fn cooked_defaults_and_modded_layouts_validate() {
        let mut atlas = ATLAS.clone();
        atlas.validate().unwrap();
        atlas.icons.insert("key_z".into(), [0, 0, 512, 512]);
        atlas.validate().unwrap();
        atlas.icons.insert("button".into(), [u32::MAX, 0, 256, 256]);
        assert!(atlas.validate().is_err());
    }

    crate::scenarios! {
        setup { let atlas = &*ATLAS; }

        keyboard_and_controller_faces_use_the_selected_color_families {
            let sample = |tile, x, y| {
                let [r, g, b, a] = pixel(tile, x, y);
                assert_eq!(a, 255);
                [r, g, b]
            };
            for name in ["key_a", "pad_l1", "pad_l3", "pad_r5"] {
                let [r, _, b] = sample(atlas.icons[name], 16, 16);
                assert!(b > r, "normal {name} should have a blue face");
                let [r, _, b] = sample(atlas.pressed[name], 16, 16);
                assert!(r > b, "pressed {name} should have a gold face");
            }
            let [r, g, b] = sample(atlas.icons["pad_a"], 32, 16);
            assert!(g > r && g > b);
            let [r, g, b] = sample(atlas.icons["pad_b"], 32, 16);
            assert!(r > g && r > b);
            let [r, _, b] = sample(atlas.icons["pad_x"], 32, 16);
            assert!(b > r);
            let [r, g, b] = sample(atlas.icons["pad_y"], 32, 16);
        } => [r > b && g > b];

        direction_accents_cover_the_arrow_without_recoloring_its_surroundings {
            for direction in ["up", "down", "left", "right"] {
                let name = format!("pad_dpad_{direction}");
                let pressed = region(atlas.pressed[&name]);
                assert!(
                    pressed.iter().all(|[r, _, b, a]| *a == 0 || r >= b),
                    "blue leaked into pressed {name}"
                );
                for side in ["l", "r"] {
                    let name = format!("stick_{side}_{direction}");
                    let normal = region(atlas.icons[&name]);
                    let pressed = region(atlas.pressed[&name]);
                    // Subpath edges can round alpha differently but cannot add pixels.
                    let mut pixels = normal.into_iter().zip(pressed);
                    assert!(
                        pixels.all(|(n, p)| p[3] == 0 || n[3] > 0),
                        "accent outside {name}"
                    );
                }
            }
            for (name, x, y, gold, min_alpha) in [
                ("stick_l_down", 32, 44, true, 255),
                ("stick_r_down", 32, 44, true, 255),
                ("stick_l_down", 32, 54, false, 255),
                ("stick_r_down", 32, 54, false, 255),
                ("stick", 32, 7, true, 255),
                ("stick", 25, 12, false, 201), // rim beside the click arrow
            ] {
                let [red, _, blue, alpha] = pixel(atlas.pressed[name], x, y);
                let color = if gold { red > blue } else { blue > red };
                assert!(
                    alpha >= min_alpha && color,
                    "wrong accent on {name} at ({x},{y})"
                );
            }
        }
    }
}
