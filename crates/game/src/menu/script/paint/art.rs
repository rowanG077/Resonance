//! Closed sets of drawing operations, sprite groups and control hints.
//! The atlas indices and the text or assets selected by the script stay dynamic.
use anyhow::{Context, Result, bail, ensure};
use resonance_content::{input::StandardAction as Button, menu::Sprite};
use symphonia_script::authored::Type;

// The VM passes every geometry operand as raw f32 bits. Check the same
// bounds for every primitive, including fractional and negative positions.
const LIMIT: f32 = 8192.;

fn decode(value: i32) -> f32 {
    f32::from_bits(value as u32)
}

pub fn at(x: i32, y: i32) -> Result<[f32; 2]> {
    let [x, y] = [x, y].map(decode);
    ensure!(
        x.abs() <= LIMIT && y.abs() <= LIMIT,
        "invalid menu position ({x}, {y})"
    );
    Ok([x, y])
}

pub fn dimension(bits: i32) -> Result<f32> {
    let value = decode(bits);
    ensure!(
        (0.0..=LIMIT).contains(&value),
        "invalid menu dimensions {value}"
    );
    Ok(value)
}

pub fn size(w: i32, h: i32) -> Result<[f32; 2]> {
    Ok([dimension(w)?, dimension(h)?])
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Result<[f32; 4]> {
    let [x, y] = at(x, y)?;
    let [w, h] = size(w, h)?;
    Ok([x, y, w, h])
}

pub fn corners(left: i32, top: i32, right: i32, bottom: i32) -> Result<[f32; 4]> {
    let [l, t] = at(left, top)?;
    let [r, b] = at(right, bottom)?;
    Ok([l, t, r, b])
}

pub fn color(r: i32, g: i32, b: i32, a: i32) -> Result<[f32; 4]> {
    let rgba = [r, g, b, a].map(decode);
    ensure!(
        rgba.iter().all(|v| (0.0..=1.0).contains(v)),
        "invalid menu color"
    );
    Ok(rgba)
}

pub fn half_cells(text: &str) -> i32 {
    use resonance_content::font::uses_proportional_advance;
    text.chars()
        .map(|ch| if uses_proportional_advance(ch) { 1 } else { 2 })
        .sum()
}

// Keep the script declaration and the canvas decoder on the same Rust tags.
// Sprite and Button can use the content library's enums directly.
macro_rules! art_enum {
    ($id:ident, $decode:ident, enum $ty:ident { $($name:ident),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $ty { $($name),+ }
        art_enum!($id, $decode, $ty { $($name),+ });
    };
    ($id:ident, $decode:ident, $ty:ident { $($name:ident),+ $(,)? }) => {
        pub(in crate::menu::script) const $id: Type =
            variants!(concat!("game::paint::", stringify!($ty)), $ty, $($name),+);

        pub fn $decode(tag: i32) -> Result<$ty> {
            [$($ty::$name),+]
                .into_iter()
                .find(|value| *value as i32 == tag)
                .context(concat!("invalid paint ", stringify!($ty)))
        }
    };
}

const ATLAS_REGION: Type = Type::Array {
    element: &Type::I32,
    len: 4,
};

pub(super) const TEXTURE: Type = variants!(
    "game::paint::Texture",
    Atlas(ATLAS_REGION, Type::I32) = 0,
    Layer(Type::I32, Type::I32, Type::F32, Type::F32) = 1,
    Map(Type::I32) = 2,
    Illustration(Type::I32) = 3,
    RotatedAtlas(
        ATLAS_REGION,
        Type::I32,
        Type::F32,
        Type::F32,
        Type::F32,
        Type::F32
    ) = 4,
    Screenshot(Type::I32) = 5,
);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotation {
    pub degrees: f32,
    pub tilt: f32,
    /// Translate the sprite relative to its center before rotating it.
    pub offset: [f32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Texture {
    Atlas {
        region: [i32; 4],
        color: [u8; 4],
        rotation: Option<Rotation>,
    },
    Layer {
        slot: i32,
        image: i32,
        opacity: f32,
        glow: f32,
    },
    Map(i32),
    Illustration(i32),
    Screenshot(i32),
}

impl Texture {
    pub(super) fn decode(args: &[i32]) -> Result<(Self, [f32; 4])> {
        let &[tag, i, j, a, b, color, degrees, tilt, dx, dy, x, y, w, h] = args else {
            bail!("invalid texture arguments")
        };
        let source = match tag {
            0 | 4 => Self::Atlas {
                region: [i, j, a, b],
                color: color.to_be_bytes(),
                rotation: if tag == 4 {
                    let [degrees, tilt] = [degrees, tilt].map(decode);
                    ensure!(
                        degrees.abs() <= LIMIT && tilt.abs() <= LIMIT,
                        "invalid atlas rotation"
                    );
                    Some(Rotation {
                        degrees,
                        tilt,
                        offset: at(dx, dy)?,
                    })
                } else {
                    None
                },
            },
            1 => {
                let [opacity, glow] = [a, b].map(decode);
                ensure!(
                    (0.0..=1.0).contains(&opacity) && (0.0..=1.0).contains(&glow),
                    "invalid layer tint"
                );
                Self::Layer {
                    slot: i,
                    image: j,
                    opacity,
                    glow,
                }
            }
            2 => Self::Map(i),
            3 => Self::Illustration(i),
            5 => Self::Screenshot(i),
            _ => bail!("invalid texture source"),
        };
        Ok((source, rect(x, y, w, h)?))
    }
}

art_enum!(
    FONT,
    font,
    enum Font {
        Dialogue,
        Hud,
    }
);
pub(in crate::menu::script) const WINDOW: Type = variants!(
    "game::paint::WindowStyle",
    Normal = 0,
    Popup = 1,
    Dim = 2,
    Rgba(Type::I32, Type::I32, Type::I32, Type::I32) = 3,
    Backing(Type::I32) = 4,
);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowStyle {
    Normal,
    Popup,
    Dim,
    Rgba([u8; 4]),
    Backing(u8),
}
pub(in crate::menu::script) const CURSOR: Type = variants!(
    "game::paint::Cursor",
    Animated = 0,
    Fixed(Type::I32) = 1,
    Trail(Type::I32) = 2,
);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    Animated,
    Fixed(u8),
    Trail(u8),
}

pub(in crate::menu::script) const AREA: Type = variants!(
    "game::paint::Area",
    Screen = 0,
    Rect(Type::F32, Type::F32, Type::F32, Type::F32) = 1,
    Edges(Type::F32, Type::F32, Type::F32, Type::F32) = 2,
);
pub(in crate::menu::script) const BRUSH: Type = variants!(
    "game::paint::Brush",
    Solid(Type::F32, Type::F32, Type::F32, Type::F32) = 0,
    Gradient(Type::I32, Type::I32, Type::I32, Type::I32) = 1,
    Shade(Type::Bool) = 2,
    Overlay(Type::F32, Type::F32, Type::F32, Type::F32) = 3,
    Texture(Type::I32, Type::I32, Type::I32) = 4,
    Bar(Type::I32, Type::I32) = 5,
    Number(Type::I32, Type::I32) = 6,
    Selection(Type::I32, Type::I32) = 7,
);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Brush {
    Solid([f32; 4]),
    Gradient([[f32; 4]; 4]),
    Shade(bool),
    Overlay([f32; 4]),
    Texture(usize, u32, u32),
    Bar(usize, u8),
    Number(usize, u32),
    Selection(i32, u8),
}

pub(in crate::menu::script) fn quad(args: &[i32]) -> Result<super::Draw> {
    let &[area, x, y, w, h, tag, a, b, c, d, skew] = args else {
        bail!("invalid quad arguments")
    };
    let bounds = match area {
        0 => None,
        1 => {
            let [x, y, w, h] = rect(x, y, w, h)?;
            Some([x, y, x + w, y + h])
        }
        2 => Some(corners(x, y, w, h)?),
        _ => bail!("invalid drawing area"),
    };
    let brush = match tag {
        0 => Brush::Solid(color(a, b, c, d)?),
        // Authors pass the corners in reading order. Quad vertices wind clockwise.
        1 => Brush::Gradient([a, b, d, c].map(|v| v.to_be_bytes().map(|n| f32::from(n) / 255.))),
        2 => Brush::Shade(a != 0),
        3 => Brush::Overlay(color(a, b, c, d)?),
        4 if c <= b => Brush::Texture(a.try_into()?, b.try_into()?, c.try_into()?),
        5 => Brush::Bar(a.try_into()?, b.try_into()?),
        6 => Brush::Number(a.try_into()?, b.try_into()?),
        7 if (-1..=8).contains(&a) => Brush::Selection(a, b.try_into()?),
        _ => bail!("invalid brush"),
    };
    Ok(super::Draw::Quad {
        bounds,
        brush,
        skew: at(skew, 0)?[0],
    })
}

art_enum!(
    SPRITE,
    sprite,
    Sprite {
        Buttons,
        ItemImages,
        Recipes,
        CookingStars,
        ItemTabs,
        TechRanks,
        Elements,
        Items,
        Portraits,
        PetrifiedPortraits,
        ConditionIcons,
        EquipmentMarkers,
        StrategyCharacters,
        Technique,
        Numbers,
        Leader,
        WorldHud,
        Blackjack,
        Slots,
        CasinoPortraits,
        CasinoLabels,
    }
);

pub(in crate::menu::script) const F32X4: Type = Type::Array {
    element: &Type::F32,
    len: 4,
};
pub(in crate::menu::script) const SPRITE_STYLE: Type = variants!(
    "game::paint::SpriteStyle",
    Whole(F32X4) = 0,
    Region(F32X4, F32X4, F32X4) = 1,
    Ellipse(F32X4) = 2,
);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpriteStyle {
    Whole([f32; 4]),
    Region {
        crop: [f32; 4],
        upper: [f32; 4],
        lower: [f32; 4],
    },
    Ellipse([f32; 4]),
}

/// Destination and cell-relative crop use left, top, right, bottom edges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blit {
    pub group: Sprite,
    pub id: usize,
    pub bounds: [f32; 4],
    pub style: SpriteStyle,
}

impl Blit {
    pub(in crate::menu::script) fn decode(args: &[i32]) -> Result<Self> {
        let &[group, id, l, t, r, b, tag, ref data @ ..] = args else {
            bail!("invalid sprite bounds");
        };
        let style = match (tag, data) {
            (0, &[r, g, b, a, ..]) => SpriteStyle::Whole(color(r, g, b, a)?),
            (1, &[u, v, s, t, r, g, b, a, r1, g1, b1, a1]) => SpriteStyle::Region {
                crop: corners(u, v, s, t)?,
                upper: color(r, g, b, a)?,
                lower: color(r1, g1, b1, a1)?,
            },
            (2, &[u, v, s, t, ..]) => SpriteStyle::Ellipse(corners(u, v, s, t)?),
            _ => bail!("invalid sprite style"),
        };
        Ok(Self {
            group: sprite(group)?,
            id: id.try_into()?,
            bounds: corners(l, t, r, b)?,
            style,
        })
    }
}

art_enum!(
    BUTTON,
    button,
    Button {
        Confirm,
        Cancel,
        Alternate,
        Menu,
        Previous,
        Next,
        Skit,
        Start,
        MoveLeft,
        MoveRight,
        MoveDown,
        MoveUp,
        OrderLeft,
        OrderRight,
        OrderCancel,
        OrderUp,
        CameraLeft,
        CameraRight,
        CameraDown,
        CameraUp,
        Walk,
        Perspective,
        Fullscreen,
        PerformanceOverlay,
        PerformanceSnapshot,
        SpeedToggle,
        Pause,
        SkipEvent,
    }
);

pub(super) const PORTRAIT: Type = variants!(
    "game::paint::Portrait",
    Party(Type::I32) = 0,
    Saved(Type::I32, Type::I32) = 1,
    Member(Type::I32) = 2,
    Doll(Type::I32) = 3,
);

pub enum Portrait {
    Party(usize),
    Saved(i32, usize),
    Member(usize),
    Doll(usize),
}

pub fn portrait(tag: i32, i: i32, j: i32) -> Result<Portrait> {
    Ok(match tag {
        0 => Portrait::Party(i.try_into()?),
        1 => Portrait::Saved(i, j.try_into()?),
        2 => Portrait::Member(i.try_into()?),
        3 => Portrait::Doll(i.try_into()?),
        _ => bail!("invalid portrait source"),
    })
}

pub(super) const BINDING_SOURCE: Type = variants!(
    "game::paint::BindingSource",
    Action(Type::I32) = 0,
    Arte(Type::I32, Type::I32, Type::I32) = 1,
    KeyCapture = 2,
    ArteCapture = 3
);

#[derive(Debug, PartialEq, Eq)]
pub enum BindingSource {
    Action(Button),
    Arte {
        owner: usize,
        caster: usize,
        id: u16,
    },
    KeyCapture,
    ArteCapture,
}

pub fn binding_source(tag: i32, index: i32, caster: i32, id: i32) -> Result<BindingSource> {
    Ok(match tag {
        0 => BindingSource::Action(button(index)?),
        1 => BindingSource::Arte {
            owner: index.try_into()?,
            caster: caster.try_into()?,
            id: id.try_into()?,
        },
        2 => BindingSource::KeyCapture,
        3 => BindingSource::ArteCapture,
        _ => bail!("invalid binding source"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_regions_keep_mirrored_subpixel_edges_and_both_tints() -> Result<()> {
        let bits = |v: f32| v.to_bits() as i32;
        let mut args = [0; 6 + SPRITE_STYLE.slots()];
        let bounds = [-3.25, 1., 8., 12.5];
        let crop = [16., 0.25, 0., 8.];
        let upper = [1., 0.5, 0.25, 1.];
        let lower = [0., 0., 0., 0.75];
        args[..2].copy_from_slice(&[Sprite::Slots as i32, 3]);
        args[2..6].copy_from_slice(&bounds.map(bits));
        args[6] = 1;
        args[7..11].copy_from_slice(&crop.map(bits));
        args[11..15].copy_from_slice(&upper.map(bits));
        args[15..].copy_from_slice(&lower.map(bits));
        let sprite = Blit::decode(&args)?;
        assert_eq!(sprite.bounds, bounds);
        assert_eq!(sprite.style, SpriteStyle::Region { crop, upper, lower });
        args[18] = bits(1.1);
        assert!(Blit::decode(&args).is_err());
        args[6] = 2;
        assert_eq!(Blit::decode(&args)?.style, SpriteStyle::Ellipse(crop));
        args[6] = 0;
        args[7..11].copy_from_slice(&upper.map(bits));
        assert_eq!(Blit::decode(&args)?.style, SpriteStyle::Whole(upper));
        args[6] = -1;
        assert!(Blit::decode(&args).is_err());
        Ok(())
    }

    #[test]
    fn texture_preserves_subpixels_and_requires_a_valid_tag() -> Result<()> {
        let mut args = [0; TEXTURE.slots() + 4];
        args[..6].copy_from_slice(&[0, 2, 3, 5, 6, -9]);
        let rect = [-5.5_f32, 6.25, 7., 8.];
        args[TEXTURE.slots()..].copy_from_slice(&rect.map(|v| v.to_bits() as i32));
        let (source, bounds) = Texture::decode(&args)?;
        assert_eq!(bounds, rect);
        assert_eq!(
            source,
            Texture::Atlas {
                region: [2, 3, 5, 6],
                color: (-9i32).to_be_bytes(),
                rotation: None,
            }
        );
        args[0] = 4;
        args[6..10].copy_from_slice(&[12.5_f32, 20., -14., 3.75].map(|v| v.to_bits() as i32));
        assert_eq!(
            Texture::decode(&args)?,
            (
                Texture::Atlas {
                    region: [2, 3, 5, 6],
                    color: (-9i32).to_be_bytes(),
                    rotation: Some(Rotation {
                        degrees: 12.5,
                        tilt: 20.,
                        offset: [-14., 3.75],
                    }),
                },
                rect,
            )
        );
        args[6] = f32::NAN.to_bits() as i32;
        assert!(Texture::decode(&args).is_err());
        args[6..10].fill(0);
        args[0] = -1;
        assert!(Texture::decode(&args).is_err());
        Ok(())
    }
}
