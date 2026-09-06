//! Convert the world controller's actor setup and per-frame UV updates to tracks.
use super::*;
use resonance_content::{
    TextureAnimation, TextureInterpolation,
    overworld::{
        CinematicActor as Actor, CinematicBlend as Blend, CinematicClock as Clock,
        CinematicUv as Uv,
    },
};

// 0x4b81fc checks +38 for the no-write pass and +3c for its blend mode.
// Steam does not read the extra depth-test flag at +39.
fn effect(blend: Blend) -> Actor {
    Actor {
        depth_write: Some(false),
        depth_test: Some(true),
        blend: Some(blend),
        ..Default::default()
    }
}

// Mode 1 wraps the display counter at the product of period and scale.
// Mode 2 instead advances an atlas index in the scene update handler.
fn scroll(axis: usize, period: f32, step: u32, clock: Clock) -> Result<Uv> {
    let ticks = period as u32;
    ensure!(
        (1..=36000).contains(&ticks) && step > 0,
        "invalid cinematic scroll period"
    );
    let offsets = (0..ticks)
        .map(|tick| {
            let mut pair = [0.; 2];
            pair[axis] = (tick / step * step) as f32 / period;
            pair
        })
        .collect();
    Ok(Uv {
        clock,
        animation: TextureAnimation {
            texture: 0,
            interpolation: TextureInterpolation::Scroll,
            delay_ticks: 0,
            offsets,
            loop_start: 0,
        },
    })
}

fn atlas(texture: usize, offsets: Vec<[f32; 2]>) -> Uv {
    Uv {
        clock: Clock::Scene,
        animation: TextureAnimation {
            texture,
            interpolation: TextureInterpolation::Step,
            delay_ticks: 0,
            loop_start: offsets.len() - 1,
            offsets,
        },
    }
}

// Modes 3 and 4 (0x4bafcd..0x4bb101) update the two portal layers once
// after drawing. Both hold their final frame instead of wrapping.
fn portal(image: &pe::Image) -> Result<Vec<Uv>> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let scalar = |at| image.double_as_float(word(at)?);
    let layer = |texture: u32, hold: u8, pieces: &[(u8, f32, f32)]| {
        let offsets = (0..=hold)
            .map(|tick| {
                let &(start, base, rate) = &pieces[pieces.partition_point(|p| p.0 <= tick) - 1];
                [0., rate.mul_add(f32::from(tick - start), base)]
            })
            .collect();
        Uv {
            clock: Clock::Scene,
            animation: TextureAnimation {
                texture: texture as usize,
                interpolation: TextureInterpolation::Scroll,
                delay_ticks: 1,
                loop_start: usize::from(hold),
                offsets,
            },
        }
    };
    let rate = scalar(0x4badaa)?;
    Ok(vec![
        layer(
            word(0x4af8bf)?,
            image.byte(0x4bb078)?,
            &[
                (0, 0., rate),
                (image.byte(0x4bafea)?, scalar(0x4bb00e)?, scalar(0x4badb9)?),
                (image.byte(0x4baffb)?, scalar(0x4bb027)?, rate),
            ],
        ),
        layer(
            word(0x4af9d6)?,
            image.byte(0x4bb0f9)?,
            &[(0, 0., image.float(word(0x4afa14)?)?.recip())],
        ),
    ])
}

fn ranch(image: &pe::Image, id: u16, windows: &[(u32, u32)]) -> Result<BTreeMap<u8, Actor>> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let index = (u32::from(id) - word(0x4afef3)?.wrapping_neg()) as usize;
    let bursts = word(0x4b0032)? as usize;
    let count = usize::from(image.byte(0x4afd0d)?);
    let pulses = count - bursts;
    let burst_rows = image.float(word(0x4afce8)?)?;
    let pulse_rows = image.float(word(0x4afcf0)?)?;
    // The smoke controller is unrolled four times. Each branch selects
    // an atlas row by comparing half the elapsed ticks with a threshold.
    let mut pulse = vec![(image.byte(0x4b02b6)?, image.byte(0x4b02ec)?)];
    for at in (0x4b02bb..=0x4b02e8).step_by(9) {
        pulse.push((image.byte(at)?, image.byte(at + 4)?));
    }
    let mut actors = BTreeMap::new();
    for i in 0..count {
        let window = if i < bursts {
            index * bursts + i
        } else {
            // The pulse bank follows all three scenes' burst windows.
            3 * bursts + index * pulses + (i - bursts)
        };
        let (begin, end) = windows[window];
        ensure!(
            begin <= end && end < 36000,
            "invalid cinematic atlas window"
        );
        let mut offsets = vec![[0.; 2]; begin as usize];
        for elapsed in 0..=end - begin {
            let row = if i < bursts {
                // 0x4b0052 divides the one-based frame number by six.
                ((elapsed + 1) / 6 + 1) as f32 / burst_rows
            } else {
                let frame = pulse
                    .iter()
                    .find(|&&(limit, _)| elapsed / 2 < u32::from(limit));
                frame.map_or(0., |&(_, row)| f32::from(row) / pulse_rows)
            };
            offsets.push([0., row]);
        }
        offsets.push([0.; 2]);
        let mut actor = effect(Blend::Additive);
        actor.uv.push(atlas(0, offsets));
        actors.insert(i as u8 + 1, actor);
    }
    Ok(actors)
}

pub(super) fn read(
    image: &pe::Image,
    id: u16,
    windows: &[(u32, u32)],
) -> Result<BTreeMap<u8, Actor>> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let scalar = |at| image.float(word(at)?);
    let mut actors = BTreeMap::new();
    let setup = setup(image, id)?;
    // At 0x4b777f and 0x4b77e3 these scenes draw actor 1 with the sky
    // instead of submitting it through the ordinary world actor pass.
    if [word(0x4b7786)?, word(0x4b77e4)?].contains(&u32::from(id)) {
        actors.insert(
            1,
            Actor {
                background: true,
                ..Default::default()
            },
        );
    }
    match setup {
        0x4af8d3 => {
            let ticks = image.byte(0x4b0321)?;
            let step = 1u32 << image.byte(0x4b0336)?;
            let mut ship = Actor::default();
            ship.uv
                .push(scroll(1, f32::from(ticks), step, Clock::Scene)?);
            actors.insert(1, ship);
        }
        0x4af93f | 0x4af9a9 => {
            // After the ordinary UV loop, 0x4bb130 writes a fixed U offset
            // into the first model's transform for both Thoda crossings.
            let mut tub = Actor::default();
            tub.uv.push(atlas(
                word(0x4bb131)? as usize,
                vec![[scalar(0x4bb152)?, 0.]],
            ));
            actors.insert(1, tub);
        }
        0x4af9b5 | 0x4afa2b => {
            // Both branches load the riders then exhaust. Only the portal
            // branch fades them out individually.
            let riders = word(0x4afa33)?.wrapping_neg() as u8;
            let count = word(0x4afa40)? as u8;
            let mut exhaust = effect(Blend::Additive);
            exhaust
                .uv
                .push(scroll(1, scalar(0x4afa94)?, 1, Clock::Presentation)?);
            for slot in 1..=count {
                actors.insert(
                    slot,
                    if slot <= riders {
                        Actor::default()
                    } else {
                        exhaust.clone()
                    },
                );
            }
            if setup == 0x4af9b5 {
                for (actor, window) in actors.values_mut().zip(opacity(image)?) {
                    actor.opacity = Some(window);
                    actor.blend.get_or_insert(Blend::Alpha);
                }
                let mut gate = effect(Blend::Additive);
                gate.uv = portal(image)?;
                actors.insert(word(0x4af9bc)? as u8, gate);
            }
        }
        0x4afb0c => {
            // 0x4b0953 clears both visibility flags on the same tick.
            let end = word(0x4b0947)?;
            let dragon = Actor {
                opacity: Some(world::CinematicOpacity {
                    begin: end - 1,
                    end,
                }),
                ..Default::default()
            };
            actors.insert(1, dragon.clone());
            actors.insert(2, dragon);
        }
        0x4afb45 => {
            actors.insert(1, Actor::default());
            actors.insert(2, effect(Blend::Additive));
        }
        0x4afb97 => {
            let mut cloud = effect(Blend::Alpha);
            cloud.uv.push(scroll(
                0,
                scalar(0x4afbec)? * scalar(0x4afc13)?,
                1,
                Clock::Presentation,
            )?);
            actors.insert(2, cloud);
            actors.insert(3, effect(Blend::Alpha));
            actors.insert(4, effect(Blend::Additive));
        }
        0x4afc6a => return ranch(image, id, windows),
        0x4afd19 => {
            let mut particles = effect(Blend::Additive);
            particles.uv.push(scroll(
                1,
                scalar(0x4afd3e)? * scalar(0x4afd55)?,
                1,
                Clock::Presentation,
            )?);
            actors.insert(1, particles);
            actors.insert(2, effect(Blend::Alpha));
        }
        0x4afd95 => {
            actors.insert(2, effect(Blend::Alpha));
        }
        _ => anyhow::bail!("unknown world cinematic setup {setup:#x}"),
    }
    Ok(actors)
}
