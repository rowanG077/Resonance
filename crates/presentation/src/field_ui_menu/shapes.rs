//! Drawing operations shared by menu paint programs.
use super::*;
use anyhow::{bail, ensure};

pub(super) use paint_art::{at, dimension};
#[cfg(test)]
use paint_art::{rect, size};
use resonance_game::menu::script::paint::Operation;

pub(super) fn bounds([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x, y, x + w, y + h]
}

fn line(draw: &mut Drawing<'_>, [x0, y0]: [f32; 2], [x1, y1]: [f32; 2], thickness: f32) {
    // Expand the line across its shorter axis in the authored canvas.
    let half = thickness / 2.;
    let [dx, dy] = if (x1 - x0).abs() >= (y1 - y0).abs() {
        [0., half]
    } else {
        [half, 0.]
    };
    let points = [
        [x0 - dx, y0 - dy],
        [x1 - dx, y1 - dy],
        [x1 + dx, y1 + dy],
        [x0 + dx, y0 + dy],
    ];
    let start = draw.batch(FONT).positions.len();
    let offset = draw.offset;
    draw.quad(FONT, [0., 0., 1., 1.], [0.5; 4], [0., 0., 0., 1.]);
    for (vertex, [x, y]) in draw.batch(FONT).positions[start..].iter_mut().zip(points) {
        let [x, y] = [x + offset[0], y + offset[1]];
        let [x, y, _, _] = super::super::super::choice_cursor::overlay_rect([x, y, x, y]);
        *vertex = [x - 320., 240. - y, 0.];
    }
}

impl Canvas<'_, '_> {
    pub(super) fn shape(&mut self, op: Operation) -> Result<i32> {
        match op {
            Operation::Line([x0, y0, x1, y1, thickness]) => {
                let thickness = dimension(thickness)?;
                ensure!(thickness > 0., "invalid line thickness");
                line(self.draw, at(x0, y0)?, at(x1, y1)?, thickness);
            }
            Operation::Portrait([source, i, j, x, y]) => {
                let member = match paint_art::portrait(source, i, j)? {
                    paint_art::Portrait::Party(slot) => self.formation_member(slot)?,
                    paint_art::Portrait::Doll(slot) => {
                        let [x, y] = at(x, y)?;
                        if let Some(key) = &self.formation_member(slot)?.narikiri_doll {
                            self.draw.doll_portrait(key, [x, y, x + 64., y + 64.]);
                        }
                        return Ok(0);
                    }
                    paint_art::Portrait::Saved(slot, actor) => {
                        let resonance_game::menu::Slot::Saved { party, .. } =
                            self.save_slot(slot)?
                        else {
                            bail!("no save in this slot")
                        };
                        Self::member_at(party, actor)?
                    }
                    paint_art::Portrait::Member(index) => self
                        .party()?
                        .members
                        .get(index)
                        .context("invalid portrait member")?,
                };
                self.draw.portrait(member, at(x, y)?)?;
            }
            _ => bail!("unsupported field drawing operation {op:?}"),
        }
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_coordinates_preserve_subpixels_and_reject_invalid_geometry() -> Result<()> {
        use paint_art::{color, corners};
        let bits = |v: f32| v.to_bits() as i32;
        let area = rect(bits(-8.5), bits(3.25), bits(12.5), bits(0.))?;
        assert_eq!(bounds(area), [-8.5, 3.25, 4., 3.25]);
        let [l, t, r, b] = area.map(bits);
        assert_eq!(corners(l, t, r, b)?, area);
        assert!(corners(0, 0, bits(8193.), 0).is_err());
        assert!(color(0, 0, 0, bits(f32::NAN)).is_err());
        assert!(color(0, bits(1.1), 0, 0).is_err());
        assert!(at(bits(f32::NAN), 0).is_err());
        assert!(size(0, bits(f32::INFINITY)).is_err());
        assert!(at(bits(-8193.), 0).is_err());
        assert!(size(0, bits(-1.)).is_err());
        Ok(())
    }
}
