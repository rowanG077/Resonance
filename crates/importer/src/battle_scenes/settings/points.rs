//! Source coordinates are addresses of constants in Z/Y/X order. A zero
//! address denotes a literal zero, distinct from a pointer to a zero value.
use crate::pe::Image;
use anyhow::Result;

type Ground = [u32; 2];

fn ring([p, n]: Ground, [d, b]: Ground, offset: u32) -> [Ground; 8] {
    [
        [0, p],
        [d, d],
        [p, offset],
        [d, b],
        [0, n],
        [b, b],
        [n, 0],
        [b, d],
    ]
}

pub(super) fn ray(offset: u32) -> Vec<Ground> {
    let ring = ring([0x88396c, 0x7a36d4], [0x882efc, 0x882ac8], offset);
    ring.into_iter().chain([[0, 0]]).collect()
}

// Maxwell rotates Meteor Storm's ground pattern by a quarter turn.
// Its zeroes are immediate rather than loaded.
pub(super) fn meteors(maxwell: bool) -> Vec<Ground> {
    let (p, n, a, b) = (0x88396c, 0x7a36d4, 0x8834a0, 0x8838a4);
    let [center, east, west, right, left] = if maxwell {
        [0, n, p, b, a]
    } else {
        [0x883f0c, p, n, a, b]
    };
    let mut points = vec![
        [0, center],
        [n, right],
        [p, left],
        [n, center],
        [a, east],
        [n, left],
        [p, center],
        [b, east],
        [a, west],
        [b, west],
        [0, east],
        [0, west],
        [p, right],
        [0, center],
    ];
    if maxwell {
        for point in &mut points {
            point.reverse();
        }
    }
    points
}

fn scalar(image: &Image, address: u32) -> Result<f32> {
    if address == 0 {
        Ok(0.)
    } else {
        image.float(address)
    }
}

pub(super) fn ground(image: &Image, [z, x]: Ground) -> Result<[f32; 3]> {
    Ok([scalar(image, x)?, 0., scalar(image, z)?])
}

pub(super) fn strike_points(image: &Image, id: u16) -> Result<Vec<[f32; 3]>> {
    let points = match id {
        281 => {
            // Divine Judgment alternates axis distances every eight ticks.
            let (d, b) = (0x8ad124, 0x883130);
            [(0x8830a0, 0x883178), (0x72f400, 0x883d48)]
                .into_iter()
                .flat_map(|(p, n)| {
                    [
                        [0, p],
                        [0, n],
                        [p, 0],
                        [n, 0],
                        [d, d],
                        [d, b],
                        [b, d],
                        [b, b],
                    ]
                })
                .collect()
        }
        // Judgment and Holy Judgment share two rings around a central hit.
        269 | 290 | 296 => {
            let outer = ring([0x88396c, 0x7a36d4], [0x8833f0, 0x883f24], 0x883f0c);
            let inner = ring([0x883f20, 0x883f18], [0x883f1c, 0x88377c], 0x883f0c);
            outer.into_iter().chain([[0, 0]]).chain(inner).collect()
        }
        292 => meteors(true),
        _ => return Ok(Vec::new()),
    };
    points
        .into_iter()
        .map(|point| ground(image, point))
        .collect()
}

pub(crate) fn unison(image: &Image, native: u16) -> Result<Vec<[f32; 3]>> {
    let (points, count) = match native {
        321 => {
            let (n, p) = (0x883d48, 0x72f400);
            (
                vec![
                    [0, 0, n],
                    [n, 0, 0],
                    [0, 0, p],
                    [p, 0, 0],
                    [p, 0, n],
                    [n, 0, n],
                    [p, 0, p],
                    [n, 0, p],
                ],
                10,
            )
        }
        324 => (
            vec![
                [0, 0, 0x883cbc],
                [0x883d48, 0x8ad124, 0],
                [0, 0x882dc8, 0x7d9220],
                [0x72f400, 0x883f14, 0],
                [0x7d9220, 0x882e10, 0x883cbc],
                [0x883d48, 0, 0x883d48],
                [0x7d9220, 0x8ad124, 0x7d9220],
                [0x883d48, 0x883f10, 0x72f400],
                [0, 0x882e10, 0x883cbc],
                [0x883d48, 0x883f14, 0],
            ],
            20,
        ),
        326 => (
            ray(0x883f0c).into_iter().map(|[z, x]| [z, 0, x]).collect(),
            12,
        ),
        _ => return Ok(Vec::new()),
    };
    points
        .into_iter()
        .cycle()
        .take(count)
        .map(|[z, y, x]| {
            let [z, y, x] = [scalar(image, z)?, scalar(image, y)?, scalar(image, x)?];
            Ok([x, y, z])
        })
        .collect()
}
