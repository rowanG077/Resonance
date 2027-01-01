use std::path::Path;

pub(crate) fn images<'a>(
    app: &'a mut bevy::prelude::App,
    root: &Path,
) -> &'a mut bevy::prelude::App {
    use bevy::prelude::*;
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: root.to_string_lossy().into_owned(),
            ..default()
        },
    ))
    .init_asset::<Image>()
}

/// Headless title compositing still tracks the selected overlay and brightness.
pub(super) fn title_output(
    app: &mut bevy::prelude::App,
) -> bevy::prelude::Handle<crate::materials::TitleOutput> {
    use crate::test_support::TestApp;
    app.add_asset(crate::materials::TitleOutput {
        source: Default::default(),
        overlay: None,
        brightness: bevy::prelude::Vec4::X,
    })
}

/// A synthetic atlas with independently authored advances for each test glyph.
pub(crate) fn font(
    size: u32,
    rect: [u32; 4],
    advances: impl IntoIterator<Item = (char, u32)>,
) -> super::BitmapFont {
    use resonance_content::font::Glyph;
    super::BitmapFont {
        texture: String::new(),
        width: size,
        height: size,
        line_height: rect[3],
        glyphs: advances
            .into_iter()
            .map(|(c, advance)| (c, Glyph { rect, advance }))
            .collect(),
    }
}

/// A real scene operation, including the completion token handed to its caller.
pub(super) fn call(op: symphonia_script::NativeCall, args: &[i32]) -> Vec<u8> {
    let mut words = vec![4u16, 0, 0, 0];
    for &arg in args {
        words.extend([
            0x0200,
            arg as u16,
            (arg as u32 >> 16) as u16,
            0x3000,
            0x4000,
        ]);
    }
    words.extend([0x2000 | op as u16, 0x20ff]);
    words.into_iter().flat_map(u16::to_be_bytes).collect()
}

pub(super) use crate::menu_fixture::{record, tap};
