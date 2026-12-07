use super::*;
use crate::{battle_fixtures::remaps, effect_atlas::Table};
use resonance_content::battle_effect::{ScheduledEvent, visual::UvLayout};
use resonance_content::observe;
use resonance_formats::texture::Pixels;

fn bank(rect: Rect) -> Result<Definition> {
    sprite(rect, ParticleShape::Quad)
}

fn sprite(rect: Rect, geometry: ParticleShape) -> Result<Definition> {
    let actor: Declaration = serde_json::from_value(serde_json::json!({
        "kind":"particle", "template":{"lifetime":400,"state":{
            "geometry":{"Size":{"value":[1.,1.,1.],"velocity":[0.,0.,0.],"acceleration":[0.,0.,0.]}},
            "colors":[[128,128,128,128],[128,128,128,128]], "uv":rect
        }},
        "visual":{"geometry":geometry,"orientation":"world",
            "texture":{"kind":"atlas","slot":"scene","dual":true},"blend":"alpha"}
    }))?;
    Ok(Definition {
        document: None,
        actors: vec![actor],
        template_names: vec!["sprite".into()],
        programs: vec![],
        art: None,
    })
}

/// A row of two-unit-high panels, given as source x, destination x and width.
fn panels(cells: [(f32, f32, f32); 2]) -> Table {
    remaps(
        2,
        cells.map(|(x, to, w)| ([x, 1., x + w, 3.], [to, 1., to + w, 3.])),
    )
}

fn pixels(width: u32, height: u32, paint: impl Fn(u32, u32) -> [u8; 4]) -> Pixels {
    let rgba = (0..width * height)
        .flat_map(|i| paint(i % width, i / width))
        .collect();
    Pixels {
        width,
        height,
        rgba,
    }
}

fn indexed_pixels(width: u32, green: u8, blue: u8) -> Pixels {
    pixels(width, 4, |x, y| [(y * width + x) as u8, green, blue, 255])
}

// Map each output texel to its expected source, including filter margins.
// Keep these coordinates independent from the production packing algorithm.
fn check_texels(
    image: &Pixels,
    source: &Pixels,
    [x, y, w, h]: Rect,
    map: impl Fn(i16, i16) -> [i16; 2],
) {
    let sample = |image: &Pixels, x: i16, y: i16| {
        assert!((x as u32) < image.width && (y as u32) < image.height);
        image.rgba.as_chunks::<4>().0[(y as u32 * image.width + x as u32) as usize]
    };
    for v in 0..h {
        for u in 0..w {
            let [sx, sy] = map(u, v);
            let expected = sample(source, sx, sy);
            assert_eq!(sample(image, x + u, y + v), expected, "source ({sx}, {sy})");
        }
    }
}

fn draw(min: f32, max: f32, step: f32, index: u8, reverse: bool) -> ValueRange {
    ValueRange {
        min,
        max,
        step,
        draw: Some(index.into()),
        reverse,
    }
}

fn ring(rect: Rect, segments: u8, uv_layout: UvLayout) -> Result<Definition> {
    sprite(
        rect,
        ParticleShape::Ring {
            segments,
            flared: false,
            hidden: false,
            uv_layout,
        },
    )
}

fn loop_frames(rects: impl IntoIterator<Item = Rect>) -> Option<UvAnimation> {
    Some(UvAnimation::Frames {
        frames: rects
            .into_iter()
            .map(|rect| UvFrame {
                duration: 1,
                change: UvChange::Rectangle { rect },
            })
            .collect(),
        loop_start: Some(0),
    })
}

fn plan(mut bank: Definition) -> Result<Plan> {
    plans(&mut bank)?
        .into_values()
        .flatten()
        .next()
        .context("missing sprite")
}

fn plan_with_births(
    mut bank: Definition,
    births: impl IntoIterator<Item = ParticleBirth>,
) -> Result<Plan> {
    bank.programs.push(
        births
            .into_iter()
            .map(|birth| ScheduledEvent {
                at: 0,
                operation: EffectOperation::Spawn {
                    particle: 0,
                    blend: None,
                    palette: None,
                    birth: Box::new(birth),
                },
            })
            .collect(),
    );
    // Publishing checks absolute draw references before making them birth-local.
    serde_json::to_writer(std::io::sink(), &bank)?;
    plan(bank)
}

#[test]
fn packed_cells_keep_every_native_texel_and_the_authored_uv_extent() -> Result<()> {
    let plan = plan(bank([1, 1, 2, 2])?)?;
    let source = pixels(6, 6, |x, y| {
        [x * 40, y * 40, 80, x * 20 + y * 5].map(|v| v as u8)
    });
    let target = plan.rectangle([1, 1, 2, 2])?;
    for (packed, density) in [([0., 0., 4., 4.], [2, 2]), ([4., 1., 0., 3.], [2, 1])] {
        let table = remaps(7, [([1., 1., 3., 3.], packed)]);
        let image = plan.image(&source, Some(&table), 7)?;
        observe!(
            [image.width, image.height] => [plan.size[0] * density[0], plan.size[1] * density[1]],
        );
        let region = std::array::from_fn(|i| target[i] * density[i % 2] as i16);
        check_texels(&image, &source, region, |x, y| {
            let sx = if packed[2] < packed[0] { 3 - x } else { x };
            [sx, packed[1] as i16 + y]
        });
    }
    assert_eq!(&target[2..], &[2, 2]);
    Ok(())
}

#[test]
fn sixty_four_native_rows_survive_a_sixty_two_unit_panel() -> Result<()> {
    let rect = [0, 65, 32, 62];
    let plan = plan(bank(rect)?)?;
    let source = pixels(32, 64, |col, row| [row as u8, col as u8, 0, 255]);
    let table = remaps(6, [([0., 65., 32., 127.], [0., 0., 32., 64.])]);
    let image = plan.image(&source, Some(&table), 6)?;
    let [x, y, w, h] = plan.rectangle(rect)?;
    let dy = image.height / plan.size[1];
    let mut rows = BTreeSet::new();
    for py in (y as u32) * dy..((y + h) as u32) * dy {
        let offset = (py * image.width + x as u32) as usize * 4;
        let row = image.rgba[offset];
        rows.insert(row);
        let original = row as usize * source.width as usize * 4;
        let bytes = w as usize * 4;
        observe!(&image.rgba[offset..offset + bytes] => &source.rgba[original..original + bytes]);
    }
    assert_eq!(rows, (0..64).collect());
    Ok(())
}

#[test]
fn inherited_uv_sums_keep_each_draw_and_sample_the_repacked_frames() -> Result<()> {
    let previous = ParticleBirth {
        random_draws: 1,
        ..Default::default()
    };
    let terms = vec![draw(1., 97., 32., 0, true), draw(0., 96., 32., 1, false)];
    let mut birth = ParticleBirth {
        random_draws: 1,
        uv: [Some(Parameter::Sum(terms.clone())), None, None, None],
        ..Default::default()
    };
    let plan = plan_with_births(bank([1, 1, 6, 6])?, [previous, birth.clone()])?;
    plan.rewrite_birth(&mut birth)?;
    assert_eq!(birth.random_draws, 1);
    let result = birth.uv[0].as_ref().unwrap().terms();
    for (a, b) in terms.iter().zip(result) {
        observe!((a.draw, a.reverse) => (b.draw, b.reverse), a.choice_count() => b.choice_count());
    }
    for a in [0., 0.3, 0.6, 0.9] {
        for b in [0., 0.3, 0.6, 0.9] {
            let source = terms[0].sample(a) + terms[1].sample(b);
            let target = result[0].sample(a) + result[1].sample(b);
            observe!(target.round() as i16 => plan.rectangle([source.round() as i16, 1, 6, 6])?[0]);
        }
    }
    Ok(())
}

#[test]
fn atlas_remaps_chain_in_source_order_and_select_the_native_palette() {
    let table = panels([(1., 5., 2.), (5., 9., 2.)]);
    let quad = [[1., 1.], [3., 1.], [1., 3.], [3., 3.]];
    let mut output = [quad];
    table.remap(1, &mut output);
    assert_eq!(output[0], quad);
    table.remap(2, &mut output);
    assert_eq!(output[0], [[9., 1.], [11., 1.], [9., 3.], [11., 3.]]);
}

fn check_random_origins(rect: Rect, count: i16) -> Result<Plan> {
    let source = draw(rect[0] as f32, (rect[0] + count - 1) as f32, 1., 1, true);
    let mut birth = ParticleBirth {
        random_draws: 2,
        uv: [Some(source.into()), None, None, None],
        ..Default::default()
    };
    let plan = plan_with_births(bank(rect)?, [birth.clone()])?;
    plan.rewrite_birth(&mut birth)?;
    let result = birth.uv[0].as_ref().and_then(Parameter::as_range).unwrap();
    observe!(
        (birth.random_draws, result.draw, result.reverse) => (2, source.draw, source.reverse),
        result.choice_count() => f32::from(count),
    );
    for i in 0..count {
        let unit = f32::from(i) / f32::from(count);
        let mut choice = rect;
        choice[0] = source.sample(unit) as i16;
        assert_eq!(result.sample(unit) as i16, plan.rectangle(choice)?[0]);
    }
    Ok(plan)
}

#[test]
fn separate_and_overlapping_random_origins_keep_draws_and_sampling() -> Result<()> {
    let separate = check_random_origins([257, 129, 30, 30], 8)?;
    assert_eq!(separate.size, [256, 32]);
    let plan = check_random_origins([257, 145, 190, 46], 64)?;
    assert_eq!(plan.size, [255, 48]);
    let source = pixels(512, 256, |x, y| {
        [((x + y * 512) % 251) as u8, y as u8, 9, 255]
    });
    let image = plan.image(&source, None, 19)?;
    for x in 257..=320 {
        let [u, v, ..] = plan.rectangle([x, 145, 190, 46])?;
        check_texels(&image, &source, [u, v, 190, 46], |i, j| [x + i, 145 + j]);
    }
    let incompatible = remaps(19, [([257., 145., 447., 191.], [258., 145., 448., 191.])]);
    assert!(plan.image(&source, Some(&incompatible), 19).is_err());
    Ok(())
}

#[test]
fn birth_uv_extents_keep_random_choices_and_all_source_texels() -> Result<()> {
    for shape in [
        ParticleShape::Quad,
        ParticleShape::Disc {
            segments: 16,
            fade_edge: false,
        },
    ] {
        let bank = sprite([1, 1, 2, 2], shape)?;
        let fixed = |v| Some(ValueRange::fixed(v).into());
        let mut birth = ParticleBirth {
            random_draws: 1,
            uv: [
                fixed(8.),
                fixed(1.),
                Some(draw(2., 4., 2., 0, true).into()),
                fixed(2.),
            ],
            ..Default::default()
        };
        let plan = plan_with_births(bank, [birth.clone()])?;
        let source = indexed_pixels(24, 7, 9);
        let table = panels([(8., 16., 2.), (8., 16., 4.)]);
        let image = plan.image(&source, Some(&table), 2)?;
        // A different remap for overlapping sizes cannot share one image.
        let incompatible = Table {
            rows: vec![table.rows[1].clone()],
        };
        assert!(plan.image(&source, Some(&incompatible), 2).is_err());
        let original = birth.clone();
        plan.rewrite_birth(&mut birth)?;
        observe!(birth.random_draws => original.random_draws, birth.uv[2..] => original.uv[2..]);
        for width in [2, 4] {
            let target = plan.rectangle([8, 1, width, 2])?;
            assert_eq!(&target[2..], &[width, 2]);
            check_texels(&image, &source, target, |x, y| [16 + x, 1 + y]);
        }
    }
    Ok(())
}

#[test]
fn overlapping_source_frames_get_distinct_pixels_and_filter_borders() -> Result<()> {
    let mut bank = bank([1, 1, 2, 2])?;
    bank.actors[0].template_mut()?.uv_animation = loop_frames([[1, 1, 2, 2], [2, 1, 2, 2]]);
    let plan = plan(bank)?;
    let source = indexed_pixels(16, 7, 9);
    let table = panels([(1., 5., 2.), (2., 9., 2.)]);
    let image = plan.image(&source, Some(&table), 2)?;
    for (rect, shift) in [([1, 1, 2, 2], 4), ([2, 1, 2, 2], 7)] {
        let [x, y, ..] = plan.rectangle(rect)?;
        check_texels(&image, &source, [x - 1, y - 1, 4, 4], |u, v| {
            [rect[0] - 1 + u + shift, v]
        });
    }
    // Both translations retain their new color. Only the first lacks a
    // mask entirely, so it inherits the source coverage including the border.
    let mut source = source;
    for (i, pixel) in source.rgba.chunks_exact_mut(4).enumerate() {
        pixel[3] = if i % 16 < 4 { i as u8 } else { 0 };
    }
    source.rgba[(16 + 9) * 4 + 3] = 1;
    let image = plan.image(&source, Some(&table), 2)?;
    for y in 0..4 {
        for x in 0..8 {
            let offset = (y * 8 + x) * 4;
            let mapped = (y * 16 + x + 4) * 4;
            assert_eq!(image.rgba[offset], source.rgba[mapped]);
            let mask = if x < 4 { mapped - 16 } else { mapped };
            assert_eq!(image.rgba[offset + 3], source.rgba[mask + 3]);
        }
    }
    Ok(())
}

#[test]
fn adjacent_remapped_panels_keep_their_own_texels_at_shared_seams() -> Result<()> {
    let plan = plan(ring([1, 1, 4, 2], 2, UvLayout::HalfWidthCycle)?)?;
    let source = indexed_pixels(16, 0, 0);
    let table = panels([(1., 5., 2.), (3., 9., 2.)]);
    let image = plan.image(&source, Some(&table), 2)?;
    let [x, y, ..] = plan.rectangle([1, 1, 4, 2])?;
    check_texels(&image, &source, [x, y, 4, 2], |u, v| {
        [[5, 6, 9, 10][u as usize], v + 1]
    });
    plan.image(&source, Some(&table), 0)?;
    Ok(())
}

#[test]
fn full_width_ring_frames_fit_without_optional_filter_padding() -> Result<()> {
    let mut bank = ring([192, 448, 64, 64], 16, UvLayout::Cycle)?;
    let template = bank.actors[0].template_mut()?;
    template.state.geometry_count = 255;
    template.uv_animation = loop_frames([192, 208, 224, 240].map(|x| [x, 448, 32, 64]));
    let plan = plan(bank)?;
    assert_eq!(plan.size[0], 4096);
    let source = pixels(1216, 512, |_, _| [255; 4]);
    plan.image(&source, None, 0)?;
    Ok(())
}
