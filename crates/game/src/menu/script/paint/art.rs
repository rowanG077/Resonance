//! Closed sets of drawing operations, sprite groups and control hints.
//! The atlas indices and the text or assets selected by the script stay dynamic.
use anyhow::{Context, Result, bail};
use resonance_content::Required;
use resonance_content::{input::StandardAction as Button, menu::Sprite};
use symphonia_script::authored::{
    Type,
    Type::{Bool, F32, I32},
};

// The VM passes every geometry operand as raw f32 bits. Check the same
// bounds for every primitive, including fractional and negative positions.
const LIMIT: f32 = 8192.;

fn decode(value: i32) -> f32 {
    f32::from_bits(value as u32)
}

pub fn at(x: i32, y: i32) -> Result<[f32; 2]> {
    let [x, y] = [x, y].map(decode);
    (x.abs() <= LIMIT && y.abs() <= LIMIT)
        .require_with(|| format!("invalid menu position ({x}, {y})"))?;
    Ok([x, y])
}

pub fn dimension(bits: i32) -> Result<f32> {
    let value = decode(bits);
    (0.0..=LIMIT)
        .contains(&value)
        .require_with(|| format!("invalid menu dimensions {value}"))?;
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
    rgba.iter()
        .all(|v| (0.0..=1.0).contains(v))
        .require("invalid menu color")?;
    Ok(rgba)
}

pub fn half_cells(text: &str) -> i32 {
    use resonance_content::font::uses_proportional_advance;
    text.chars()
        .map(|ch| if uses_proportional_advance(ch) { 1 } else { 2 })
        .sum()
}

const ATLAS_REGION: Type = super::super::array(&I32, 4);
pub(in crate::menu::script) const F32X4: Type = super::super::array(&F32, 4);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotation {
    pub degrees: f32,
    pub tilt: f32,
    /// Translate the sprite relative to its center before rotating it.
    pub offset: [f32; 2],
}

// A drawing variant has a script payload, a validated Rust representation
// and one conversion between them. The VM has checked the packet width.
// A second wire tag (+) may construct the same backend image, as with
// the optional transform on an atlas region.
macro_rules! drawing {
    (@arg) => { i32 };
    (@arg $ty:ty) => { $ty };
    ($(#[$meta:meta])* $kind:ident = $name:ident;
     $vis:vis fn $decode:ident($tag:ident $(, $arg:ident $(: $input:ty)?)*) $invalid:literal;
     $(let $local:pat = $check:expr;)*
     $($n:literal $([$($param:expr),+])? => $case:ident
        $(($($ty:ty),+))? $({$($field:ident: $value:ty),+})?
        $(if $guard:expr)? => $body:expr;
        $(alias $alt:literal [$($extra:expr),+] => $alias:ident => $decode_alt:expr;)?
     )+) => {
        pub(in crate::menu::script) const $kind: Type = variants!(
            concat!("game::paint::", stringify!($name)),
            $($case $(($($param),+))? = $n, $($alias($($extra),+) = $alt,)?)+
        );
        $(#[$meta])*
        pub enum $name {
            $($case $(($($ty),+))? $({ $($field: $value),+ })?),+
        }
        $vis fn $decode($tag: i32, $($arg: drawing!(@arg $($input)?)),*) -> Result<$name> {
            use $name::*;
            $(let $local = $check;)*
            Ok(match $tag {
                $($n $(if $guard)? => $body, $($alt => $decode_alt,)?)+
                _ => bail!($invalid),
            })
        }
    };
}

drawing! {
    #[derive(Debug, Clone, Copy, PartialEq)]
    TEXTURE = Texture;
    fn texture(tag, data: [i32; 9]) "invalid texture source";
    let [i, j, a, b, color, degrees, tilt, dx, dy] = data;
    let atlas = |rotation| Atlas { region: [i, j, a, b], color: color.to_be_bytes(), rotation };
    0 [ATLAS_REGION, I32] => Atlas {
        region: [i32; 4], color: [u8; 4], rotation: Option<Rotation>
    } => atlas(None);
    1 [I32, I32, F32, F32] => Layer { slot: i32, image: i32, opacity: f32, glow: f32 } => {
        let [opacity, glow] = [a, b].map(decode);
        ((0.0..=1.0).contains(&opacity) && (0.0..=1.0).contains(&glow)).require("invalid layer tint")?;
        Layer { slot: i, image: j, opacity, glow }
    };
    2 [I32] => Map(i32) => Map(i);
    3 [I32] => Illustration(i32) => Illustration(i);
    alias 4 [ATLAS_REGION, I32, F32, F32, F32, F32] => RotatedAtlas => {
        let [degrees, tilt] = [degrees, tilt].map(decode);
        (degrees.abs() <= LIMIT && tilt.abs() <= LIMIT).require("invalid atlas rotation")?;
        atlas(Some(Rotation { degrees, tilt, offset: at(dx, dy)? }))
    };
    5 [I32] => Screenshot(i32) => Screenshot(i);
}

impl Texture {
    pub(super) fn decode(args: &[i32]) -> Result<(Self, [f32; 4])> {
        let (&tag, args) = args.split_first().context("invalid texture arguments")?;
        let (source, bounds) = args
            .split_first_chunk()
            .context("invalid texture arguments")?;
        let &[x, y, w, h] = bounds else {
            bail!("invalid texture arguments")
        };
        Ok((texture(tag, *source)?, rect(x, y, w, h)?))
    }
}

drawing! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    FONT = Font;
    pub fn font(tag) "invalid paint Font";
    0 => Dialogue => Dialogue;
    1 => Hud => Hud;
}

drawing! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    WINDOW = WindowStyle;
    pub(in crate::menu::script) fn window(tag, r, g, b, a) "invalid window style";
    0 => Normal => Normal;
    1 => Popup => Popup;
    2 => Dim => Dim;
    3 [I32, I32, I32, I32] => Rgba([u8; 4]) => Rgba(rgba([r, g, b, a])?);
    4 [I32] => Backing(u8) => Backing(r.try_into().context("invalid backing opacity")?);
}

pub(in crate::menu::script) fn rgba(channels: [i32; 4]) -> Result<[u8; 4]> {
    let [r, g, b, a] = channels.map(|v| u8::try_from(v).context("menu color outside 0..255"));
    Ok([r?, g?, b?, a?])
}

drawing! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    CURSOR = Cursor;
    pub(in crate::menu::script) fn cursor(tag, opacity) "invalid cursor style";
    let alpha = u8::try_from(opacity).context("invalid cursor opacity")?;
    0 => Animated => Animated;
    1 [I32] => Fixed(u8) => Fixed(alpha);
    2 [I32] => Trail(u8) => Trail(alpha);
}

pub(in crate::menu::script) const AREA: Type = variants! {
    "game::paint::Area",
    Screen = 0, Rect(F32, F32, F32, F32) = 1, Edges(F32, F32, F32, F32) = 2,
};

drawing! {
    #[derive(Debug, Clone, Copy, PartialEq)]
    BRUSH = Brush;
    fn brush(tag, a, b, c, d) "invalid brush";
    0 [F32, F32, F32, F32] => Solid([f32; 4]) => Solid(color(a, b, c, d)?);
    // Authors pass the corners in reading order. Quad vertices wind clockwise.
    1 [I32, I32, I32, I32] => Gradient([[f32; 4]; 4]) =>
        Gradient([a, b, d, c].map(|v| v.to_be_bytes().map(|n| f32::from(n) / 255.)));
    2 [Bool] => Shade(bool) => Shade(a != 0);
    3 [F32, F32, F32, F32] => Overlay([f32; 4]) => Overlay(color(a, b, c, d)?);
    4 [I32, I32, I32] => Texture(usize, u32, u32) if c <= b =>
        Texture(a.try_into()?, b.try_into()?, c.try_into()?);
    5 [I32, I32] => Bar(usize, u8) => Bar(a.try_into()?, b.try_into()?);
    6 [I32, I32] => Number(usize, u32) => Number(a.try_into()?, b.try_into()?);
    7 [I32, I32] => Selection(i32, u8) if (-1..=8).contains(&a) => Selection(a, b.try_into()?);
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
    Ok(super::Draw::Quad {
        bounds,
        brush: brush(tag, a, b, c, d)?,
        skew: at(skew, 0)?[0],
    })
}

macro_rules! atlas_enum {
    ($id:ident, $ty:ident, $decode:ident) => {
        pub(in crate::menu::script) const $id: Type = Type::Enum {
            name: concat!("game::paint::", stringify!($ty)),
            variants: $ty::SCRIPT_VARIANTS,
        };
        pub fn $decode(tag: i32) -> Result<$ty> {
            $ty::ALL
                .get(tag as usize)
                .copied()
                .context(concat!("invalid paint ", stringify!($ty)))
        }
    };
}
atlas_enum!(SPRITE, Sprite, sprite);
atlas_enum!(BUTTON, Button, button);

drawing! {
    #[derive(Debug, Clone, Copy, PartialEq)]
    SPRITE_STYLE = SpriteStyle;
    fn sprite_style(tag, data: &[i32]) "invalid sprite style";
    let &[u, v, s, t] = data.first_chunk().context("invalid sprite style")?;
    0 [F32X4] => Whole([f32; 4]) => Whole(color(u, v, s, t)?);
    1 [F32X4, F32X4, F32X4] => Region {
        crop: [f32; 4], upper: [f32; 4], lower: [f32; 4]
    } if data.len() == 12 => Region {
        crop: corners(u, v, s, t)?,
        upper: color(data[4], data[5], data[6], data[7])?,
        lower: color(data[8], data[9], data[10], data[11])?,
    };
    2 [F32X4] => Ellipse([f32; 4]) => Ellipse(corners(u, v, s, t)?);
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
        let style = sprite_style(tag, data)?;
        Ok(Self {
            group: sprite(group)?,
            id: id.try_into()?,
            bounds: corners(l, t, r, b)?,
            style,
        })
    }
}

drawing! {
    PORTRAIT = Portrait;
    pub fn portrait(tag, i, j) "invalid portrait source";
    0 [I32] => Party(usize) => Party(i.try_into()?);
    1 [I32, I32] => Saved(i32, usize) => Saved(i, j.try_into()?);
    2 [I32] => Member(usize) => Member(i.try_into()?);
    3 [I32] => Doll(usize) => Doll(i.try_into()?);
}

drawing! {
    #[derive(Debug, PartialEq, Eq)]
    BINDING_SOURCE = BindingSource;
    pub fn binding_source(tag, index, caster, id) "invalid binding source";
    0 [I32] => Action(Button) => Action(button(index)?);
    1 [I32, I32, I32] => Arte { owner: usize, caster: usize, id: u16 } =>
        Arte { owner: index.try_into()?, caster: caster.try_into()?, id: id.try_into()? };
    2 => KeyCapture => KeyCapture;
    3 => ArteCapture => ArteCapture;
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
