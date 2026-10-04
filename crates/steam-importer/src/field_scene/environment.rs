//! Automatic atmosphere comes from the field's update and draw callbacks.
//! Their particle parameters are operands in TOS.exe, outside the field archives.
use super::controllers::Callback;
use crate::pe::{self, Image};
use anyhow::Result;
use resonance_content::field::{EnvironmentDefaults, EnvironmentDocument};
use resonance_importer::field_settings::path;
use serde_json::{Value, json};

// 4dac8f forms UV endpoints from the packed (x, y, width, height) bytes.
// 5928a0 normalizes each coordinate against the bound texture dimensions.
fn sprite_uv(image: &Image, at: u32, [w, h]: [f32; 2]) -> Result<[f32; 4]> {
    let [x, y, dx, dy] = pe::word(image.slice(at, 4)?, 0)?.to_le_bytes();
    Ok([
        f32::from(x) / w,
        f32::from(y) / h,
        f32::from(x.wrapping_add(dx)) / w,
        f32::from(y.wrapping_add(dy)) / h,
    ])
}

pub(crate) fn defaults(image: &Image, particles: [f32; 2]) -> Result<EnvironmentDefaults> {
    let wind = Callback {
        image,
        address: 0x4eab70,
    };
    let snow = Callback {
        image,
        address: 0x4efde0,
    };
    let draw = Callback {
        image,
        address: 0x595c20,
    };
    let snow_uv = [
        draw.number(0xc7)? / particles[0],
        draw.number(0x10b)? / particles[1],
        draw.number(0x145)? / particles[0],
        draw.number(0x183)? / particles[1],
    ];
    let byte = |at| image.byte(snow.address + at).map(u16::from);
    let word = |at| pe::word(image.slice(snow.address + at, 4)?, 0);
    let minimum = byte(0x19b)?;
    // Restore the GameCube dust crop (255/256), scrolling heat distortion,
    // warm actor lights on scenery and denser, pale blue snow near the camera.
    Ok(serde_json::from_value(json!({
        "drifting":{"sprite":{"texture":path("dust"),"uv":[0.,0.,0.99609375,0.99609375]}},
        "heat_haze":{
            "sprite":{"texture":path("heat-haze"),"uv":[0.,0.,1.,1.]},
            "alpha":192,
            "rotation_degrees":95.,
            "scale":0.8,
            "scroll_per_tick":-0.000625
        },
        "lights":{
            "target":"scenery",
            "ambient":[50,60,70],
            "color":[255,159,159],
            "attenuation":[1.,0.002,0.]
        },
        "fire":{"sprite":{"additive":image.byte(0x4e205a)? == 1,"texture":path("particles"),"uv":sprite_uv(image,0x4e1fd0,particles)?}},
        "snow":{
            "color":[240,240,255,112],
            "count":4096,
            "fall_speed_per_tick":[minimum,minimum + byte(0x18b)?],
            "fog_color":word(0x1fa)?.to_le_bytes(),
            "fog_range":[snow.number(0x20a)?,snow.number(0x1f0)?],
            "horizontal_offsets":[-1023,1024],
            "size":2. * snow.number(0x32a)?,
            "spawn_height":800.,
            "sprite":{"texture":path("particles"),"uv":snow_uv}
        },
        "wind":{
            "count":u16::from(image.byte(wind.address + 0x11)?) + 1,
            "first":[-wind.number(0x26)?,0.,-wind.number(0x5f)?],
            "step":[-1. / wind.number(0x18)?,0.,-1. / wind.number(0x4a)?]
        }
    }))?)
}

fn fire(callback: &Callback<'_>) -> Result<Vec<Value>> {
    // Each call to 4e1f30 pushes an integer size and the address of a local vec3.
    (0x06..0x78)
        .step_by(0x26)
        .map(|start| {
            let size = callback.image.byte(callback.address + start + 13)?;
            let position = [
                callback.number(start)?,
                callback.number(start + 14)?,
                callback.number(start + 24)?,
            ];
            Ok(json!({"kind":"fire","position":position,"size":size}))
        })
        .collect()
}

fn drifting(callback: &Callback<'_>) -> Result<Value> {
    let n = |at| callback.number(at);
    let byte = |at| callback.image.byte(callback.address + at);
    let word = |at| pe::word(callback.image.slice(callback.address + at, 4)?, 0);
    // Offsets locate the frame mask, random X, lifetime and packed RGBA.
    // The X expression is origin - (rand() & mask) * scale, or a signed
    // multiplier alone. Sylvarant Base also picks a random Z by shifting.
    let (period, x, timer, rgba, y, z, size, velocity) = match callback.address {
        0x4e7e90 => (
            0x57,
            0xb5,
            0xc6,
            0xe0,
            n(0xf3)?,
            n(0xea)?,
            [n(0xfc)?, n(0x105)?],
            [n(0x10e)?, n(0x113)?, 0.],
        ),
        0x4e8f20 => (
            0x57,
            0xb5,
            0xc6,
            0xe0,
            n(0xea)?,
            n(0xf3)?,
            [n(0xfc)?, n(0x105)?],
            [0., n(0x10e)?, 0.],
        ),
        0x4e9040 => (
            0x13a,
            0x195,
            0x19f,
            0x1b9,
            n(0x1c3)?,
            n(0x1cc)?,
            [n(0x1d5)?, n(0x1de)?],
            [n(0x1e7)?, n(0x1f0)?, 0.],
        ),
        0x4e9a00 => (
            0xd9,
            0x132,
            0x168,
            0x187,
            n(0x14a)?,
            word(0x15c)? as f32,
            [n(0x181)?, n(0x191)?],
            [0., n(0x19a)?, 0.],
        ),
        _ => unreachable!(),
    };
    let scale = i32::from(byte(x + 5)? as i8);
    let (origin, dx) = if byte(x + 6)? == 0xb9 {
        (word(x + 7)? as i32, -scale)
    } else {
        (0, scale)
    };
    let (nz, dz) = if callback.address == 0x4e9a00 {
        (u16::from(byte(0x157)?) + 1, 1u32 << byte(0x15a)?)
    } else {
        (1, 0)
    };
    // The updater at 4db3d0 includes tick zero in the lifetime.
    Ok(json!({
        "kind":"drifting",
        "interval_ticks":u16::from(byte(period + 2)?) + 1,
        "lifetime_ticks":word(timer + 1)? + 1,
        "color":word(rgba + 3)?.to_le_bytes(),
        "spawn_position":[origin,y,z],
        "spawn_counts":[u16::from(byte(x + 2)?) + 1,1,nz],
        "spawn_step":[dx,0,dz],
        "size":size,
        "velocity_per_tick":velocity
    }))
}

pub(super) fn environment(
    image: &Image,
    field: u32,
    update: u32,
    draw: u32,
) -> Result<EnvironmentDocument> {
    let callback = Callback {
        image,
        address: update,
    };
    let mut effects = match update {
        0x4eab70 | 0x4eabf0 => json!({"wind":{}}),
        0x4e9250 => json!({"particles":fire(&callback)?}),
        0x4e7e90 | 0x4e8f20 | 0x4e9040 | 0x4e9a00 => {
            let mut dust = drifting(&callback)?;
            // Move the ruins' dust forward. In town the dust drifts more
            // slowly and lasts longer. Both use twice the Steam opacity.
            match field {
                218 => {
                    dust["spawn_position"] = json!([-500., -800., 264.]);
                    dust["color"] = json!([63, 51, 31, 32]);
                }
                485 | 486 => {
                    dust["color"] = json!([63, 51, 31, 64]);
                    let (lifetime, drift) = if field == 485 { (241, 0.) } else { (361, 2.) };
                    dust["lifetime_ticks"] = json!(lifetime);
                    dust["velocity_per_tick"] = json!([drift, 8., 0.]);
                }
                _ => {}
            }
            let mut environment = json!({});
            if update == 0x4e9a00 {
                let gate = json!({"setting_nonzero":callback.slot(0x4f)?});
                let n = |at| callback.number(at);
                environment["wind"] = json!({
                    "first":[0.,n(0x82)?,-n(0xc6)?],
                    "step":[0.,1. / n(0x74)?,-1. / n(0xa7)?],
                    "when":gate
                });
                dust["when"] = gate;
            } else if update == 0x4e9040 {
                dust["when"] = json!("rendering_enabled");
            }
            environment["particles"] = Value::Array(vec![dust]);
            environment
        }
        _ if draw == 0x4e9240 => json!({"particles":[{"kind":"snow"}]}),
        _ => json!({}),
    };
    match field {
        // Heat shimmers continuously in Triet and follows wind at Sylvarant Base.
        218 | 220 | 485 | 486 => effects["heat_haze"] = json!({}),
        281 => effects["heat_haze"] = json!({"when":{"setting_nonzero":7}}),
        // Both moving lights go out when the actor selected by setting 7 disappears.
        414 | 478 => {
            let light = |setting: u8, intensity: f32| json!({"actor":{"setting":setting}, "height":200., "intensity":intensity});
            let lights = if field == 414 {
                vec![light(7, 3.)]
            } else {
                vec![light(6, 1.), light(7, 2.)]
            };
            effects["lights"] = json!({"when":{"actor_exists":{"setting":7}}, "lights":lights});
        }
        _ => {}
    }
    Ok(serde_json::from_value(effects)?)
}
