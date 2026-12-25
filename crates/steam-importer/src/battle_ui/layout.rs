//! Convert the native battle draw parameters into the shared 640 × 480 layout.
use super::atlas::Atlas;
use crate::pe::{self, Image};
use anyhow::{Result, ensure};
use resonance_content::{
    WIDTH,
    battle_ui::{
        Art, ComboArt, CommandArt, CommandMotion, DamageNumbers, FeedbackArt, MeterColors,
        NoticeArt, document,
    },
    font::UiTexture,
    input_prompts,
};
use std::path::Path;

type Color = [u8; 4];

/// The HUD routines build short arrays of RGBA or packed (x, y) pairs with
/// MOV [ebp/esp + displacement], imm32. The renderer expects unscaled channels.
fn stack<const N: usize>(image: &Image, mut address: u32) -> Result<[[u8; 4]; N]> {
    let mut words = [[0; 4]; N];
    for word in &mut words {
        let instruction = image.slice(address, 11)?;
        let offset = match instruction[..3] {
            [0xc7, 0x45, _] => 3,
            [0xc7, 0x85, _] => 6,
            [0xc7, 0x44, 0x24] => 4,
            [0xc7, 0x84, 0x24] => 7,
            _ => anyhow::bail!("unexpected HUD initializer at {address:#x}"),
        };
        word.copy_from_slice(&instruction[offset..offset + 4]);
        address += offset as u32 + 4;
    }
    Ok(words)
}

fn pair([a, b, c, d]: [u8; 4]) -> [u16; 2] {
    [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])]
}

fn trail(image: &Image) -> Result<Color> {
    // The red channel shares a store with the end of the quad descriptor.
    let [[_, _, _, red]] = stack(image, 0x449d9a)?;
    let gb = image.slice(0x449da1, 6)?;
    let alpha = image.slice(0x449da7, 4)?;
    ensure!(
        gb.starts_with(&[0x66, 0xc7, 0x45]) && alpha.starts_with(&[0xc6, 0x45]),
        "unexpected HUD meter trail initializer"
    );
    Ok([red, gb[4], gb[5], alpha[3]])
}

fn unison_text(image: &Image) -> Result<[Color; 2]> {
    // The two gradients use separate word and byte stores, with the last blue
    // channel from BL. The renderer replaces both alpha values each frame.
    let rg = |at| -> Result<_> {
        let op = image.slice(at, 9)?;
        ensure!(
            op.starts_with(&[0x66, 0xc7, 0x85]),
            "unexpected Unison color at {at:#x}"
        );
        Ok([op[7], op[8]])
    };
    let [r, g] = rg(0x449649)?;
    let [r2, g2] = rg(0x449659)?;
    ensure!(
        image.slice(0x449652, 2)? == [0xc6, 0x85]
            && image.byte(0x4495b2)? == 0xbb
            && image.slice(0x449662, 2)? == [0x88, 0x9d],
        "unexpected Unison blue channel"
    );
    Ok([
        [r, g, image.byte(0x449658)?, 176],
        [r2, g2, image.byte(0x4495b3)?, 176],
    ])
}

fn motion(image: &Image) -> Result<CommandMotion> {
    // Read the x87 coefficients at their use sites. Only sprite displacements
    // use 1.5 screen pixels per layout unit. Angles and label amplitudes do not.
    let coefficient = |at| -> Result<f32> {
        let op = image.slice(at, 6)?;
        ensure!(
            matches!(op[..2], [0xdc, 0x05 | 0x0d]),
            "unexpected HUD motion at {at:#x}"
        );
        image.double_as_float(pe::word(op, 2)?)
    };
    let offset = |at| -> Result<f32> { Ok((coefficient(at)? / 1.5).round()) };
    Ok(CommandMotion {
        selected_shade: [coefficient(0x46a965)?, coefficient(0x46a95f)?],
        bob: offset(0x46aa3a)?,
        tilt: 0., // FLDZ
        small_bob: offset(0x46add1)?,
        strategy_rotation: coefficient(0x46af48)?,
        lift: offset(0x46afd9)?,
        label_bob: coefficient(0x46c076)?,
        item_sway: coefficient(0x46b3a4)?,
        escape_rotation: coefficient(0x46ba3a)?,
        cursor_bob: offset(0x4493fd)?,
        selector_bob: coefficient(0x46c4e3)?,
    })
}

fn command_icons() -> [Vec<[u16; 4]>; 6] {
    // The 48-unit emblem cells have a single-unit border.
    [
        (1, 160, 3),
        (2, 320, 5),
        (4, 160, 4),
        (8, 160, 2),
        (0, 208, 3),
        (3, 208, 1),
    ]
    .map(|(column, y, count)| {
        (column..column + count)
            .map(|x| [48 * x + 1, y + 1, 46, 46])
            .collect()
    })
}

fn commands(image: &Image) -> Result<CommandArt> {
    let [text_color] = stack(image, 0x46b685)?;
    let [shadow_color, pending_item_color] = stack(image, 0x46a6cf)?;
    Ok(CommandArt {
        texture: UiTexture {
            path: "ui/battle/commands/atlas.ktx2".into(),
            width: 512,
            height: 1024,
        },
        icons: command_icons(),
        faces: std::array::from_fn(|i| [64 + 32 * i as u16, 104, 32, 32]),
        background: [0, 160, 48, 48],
        shadow: [0, 160, 48, 48],
        disabled: [192, 256, 48, 48],
        plate: [304, 0, 80, 40],
        cursor: [160, 72, 32, 32],
        cursor_shadow: [160, 72, 32, 32],
        names: Default::default(),
        cancel_escape: String::new(),
        // Shared controller markers use the number before the player suffix.
        player_format: "%dP".into(),
        player_colors: stack(image, 0x46a67f)?,
        text_color,
        shadow_color,
        pending_item_color,
        selector_labels: Default::default(),
        selector_colors: [stack(image, 0x46a68f)?, stack(image, 0x46a69f)?],
        selector_plate_colors: stack(image, 0x46a6af)?,
        motion: motion(image)?,
    })
}

pub(super) fn read(image: &Image, atlas: &mut Atlas<'_>, library: &Path) -> Result<Art<String>> {
    let [shadow] = stack(image, 0x44962f)?;
    // There is a register load between the third and fourth item bar corners.
    let [tl, tr, bl] = stack(image, 0x4500e5)?;
    let [br] = stack(image, 0x4500fc)?;
    let frame = atlas.notice_border(library)?;
    // The HUD sheet uses double-density texels. Damage glyphs have truncated
    // 1.5x dimensions, so recover the original size by rounding up.
    let icon_origins = stack(image, 0x44d5f5)?.map(|word| pair(word).map(|v| v / 2));
    let sizes = stack(image, 0x44f934)?
        .map(|word| pair(word).map(|v| (u32::from(v) * 2).div_ceil(3) as u16));
    // The shared layout leaves eight units at the edges for the 144-wide dial
    // and the combo strips, which extend 80 units beyond their number anchors.
    const EDGE: u16 = 8;
    const RIGHT: u16 = WIDTH as u16 - EDGE;
    Ok(Art {
        font: document::FONT.into(),
        captions: Default::default(),
        portraits: Default::default(),
        meters: MeterColors {
            bars: [stack(image, 0x4495df)?, stack(image, 0x449607)?],
            numbers: [stack(image, 0x4495b7)?, stack(image, 0x4495cb)?],
            trail: trail(image)?,
            shadow,
        },
        damage: DamageNumbers {
            colors: [stack(image, 0x44f90a)?, stack(image, 0x44f918)?],
            sizes,
        },
        recovery_colors: [stack(image, 0x44e27d)?, stack(image, 0x44e28b)?],
        result_colors: [
            stack(image, 0x48257d)?,
            stack(image, 0x4825bf)?,
            stack(image, 0x482601)?,
        ],
        targets: atlas.sequence(library, 16)?,
        stun: atlas.publish(library, 62)?,
        notices: NoticeArt {
            fill: frame.clone(),
            frame,
            icons: atlas.sequence(library, 82)?,
            icon_origins,
            defeated: String::new(),
            escaped: String::new(),
            faces: atlas.sequence(library, 32)?,
        },
        combo: ComboArt {
            anchors: [80, RIGHT - 80],
            number_colors: stack(image, 0x44f346)?,
            bar_colors: [stack(image, 0x44f37e)?, stack(image, 0x44f39a)?],
        },
        stat_colors: stack(image, 0x44fb9e)?,
        stat_backdrops: [stack(image, 0x44fbac)?, stack(image, 0x44fbcb)?],
        stat_icons: atlas.palettes(library, [94, 93, 91, 87, 89, 90, 42, 43, 88, 92])?,
        unison_buttons: std::array::from_fn(|_| UiTexture {
            path: input_prompts::IMAGE_PATH.into(),
            width: 512,
            height: 512,
        }),
        commands: commands(image)?,
        feedback: FeedbackArt {
            item_label: String::new(),
            item_bar: [tl, tr, bl, br],
            item_text: stack(image, 0x450103)?,
            scan_vitals: [stack(image, 0x4620c9)?, stack(image, 0x4620da)?],
            scan_icons: atlas.sequence(library, 48)?,
            unison_frame: atlas.publish(library, 27)?,
            unison_ready: String::new(),
            unison_text: unison_text(image)?,
            escape: atlas.sequence(library, 29)?,
            escape_positions: [[EDGE, 32], [RIGHT - 144, 32]],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_emblems_fit_the_hud_page() {
        let icons = command_icons();
        assert_eq!(icons.each_ref().map(Vec::len), [3, 5, 4, 2, 3, 1]);
        for [x, y, w, h] in icons.into_iter().flatten() {
            assert!(x + w <= 512 && y + h <= 512);
        }
    }
}
