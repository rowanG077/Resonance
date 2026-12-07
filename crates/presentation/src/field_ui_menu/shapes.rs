//! Drawing operations shared by menu paint programs.
use super::*;
#[cfg(test)]
use paint_art::{at, rect, size};

pub(super) use crate::field_ui::bounds;

pub(super) fn line(draw: &mut Drawing<'_>, [x0, y0]: [f32; 2], [x1, y1]: [f32; 2], thickness: f32) {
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
    let offset = draw.offset;
    draw.shape(
        (DrawRole::Text, FONT),
        [0.; 4],
        [0.5; 4],
        [[0., 0., 0., 1.]; 4],
        0.,
        |line| {
            for (vertex, [x, y]) in line.positions.iter_mut().zip(points) {
                let [x, y] = [x + offset[0], y + offset[1]];
                let [x, y, _, _] = overlay_rect([x, y, x, y]);
                *vertex = [x - 320., 240. - y, 0.];
            }
        },
    );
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
