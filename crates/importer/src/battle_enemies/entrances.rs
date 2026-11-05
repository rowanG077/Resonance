//! Steam battle-entry camera, movement and feedback recipes.
use super::*;
use serde_json::json;
use symphonia_constants::BattleCue;

// The native battle-entry camera dispatch. AI policy selectors with a null
// entry use the ordinary encounter opening rather than custom choreography.
pub(super) fn callback(image: &pe::Image, selector: u8) -> Result<u32> {
    let table = pe::word(image.slice(0x45cdf3, 7)?, 3)?;
    pe::word(image.slice(table, 28 * 4)?, usize::from(selector) * 4)
}

// Gnome's opening cues are indexed by ticks since the first cue.
fn gnome_ticks(image: &pe::Image) -> Result<[u32; 5]> {
    let first = u32::from(image.byte(0x402cd9)?.wrapping_neg());
    let last = pe::word(image.slice(0x402cdb, 5)?, 1)?;
    let table = pe::word(image.slice(0x402ce6, 7)?, 3)?;
    let cases = image.slice(table, last as usize + 1)?;
    let mut ticks = [0; 5];
    for (case, tick) in ticks.iter_mut().enumerate() {
        *tick = first
            + cases
                .iter()
                .position(|&n| usize::from(n) == case)
                .context("missing Gnome opening cue")? as u32;
    }
    Ok(ticks)
}

fn launches(package: &[u8], metadata: &[u8]) -> Result<Vec<(u16, f32)>> {
    let commands = section(package, 14)?;
    let mut cursor = usize::from(pe::half(metadata, 0xf6)?) * 2;
    let mut launches = Vec::new();
    loop {
        let tick = pe::half(commands, cursor)?;
        if tick == u16::MAX {
            return Ok(launches);
        }
        ensure!(
            pe::half(commands, cursor + 2)? == 1,
            "unsupported Steam entrance launch command"
        );
        let velocity = pe::half(commands, cursor + 4)? as i16;
        launches.push((tick, f32::from(velocity) / 10.));
        cursor += 6;
    }
}

pub(super) fn read(
    image: &pe::Image,
    callback: u32,
    package: &[u8],
    metadata: &[u8],
    durations: Durations<'_>,
    profile: &Profile,
) -> Result<Option<Opening>> {
    if callback == 0 {
        return Ok(None);
    }
    let voice = || -> Result<TimedVoice> {
        let id = pe::word(metadata, 0xfc)?;
        Ok(TimedVoice {
            sound: battle_voices::sound(id)?,
            ticks: durations.ticks(id)?,
        })
    };
    // The shared opening plays the enemy package's own voice.
    if callback == 0x4062e0 {
        return Ok(Some(Opening::Voice(voice()?)));
    }
    // Timings come from the compare/load immediates in each callback.
    let byte = |at| image.byte(at);
    let single = |at| image.float(at);
    let double = |at| image.double_as_float(at);
    // The animation call pushes the blend time immediately before the clip slot.
    let pose = |slot: u32, rate| -> Result<serde_json::Value> {
        Ok(json!({"pose":{
            "clip":format!("slot-{}", byte(slot)?), "rate":single(rate)?,
            "repeat":false, "blend":byte(slot - 2)?
        }}))
    };
    // These callbacks precompute the fixed angles in Steam's radians.
    let degrees = |at| -> Result<f32> { Ok(double(at)? / double(0x882fe8)?) };
    let height_radius = double(match callback {
        0x4016f0 | 0x402900 => 0x882eb0,
        0x402fb0 => 0x8830c8,
        _ => 0x8833f8,
    })?;
    let camera = |radius: f32, height: f32, yaw: f32, elevation: f32| {
        json!({
            "radius":radius,"height_radius":height_radius,"focus_height":height,"focus_height_step":0.,
            "yaw":yaw,"yaw_step":0.,"elevation":elevation,"elevation_step":0.,"minimum_elevation":elevation
        })
    };
    let mut entrance =
        json!({"ticks":0,"gravity":0.,"flash":null,"launches":[],"cues":[],"camera":null});
    match callback {
        // Sword Dancer
        0x4016f0 => {
            entrance["ticks"] = json!(image.word(0x401811)?);
            entrance["show_party"] = json!(true);
            entrance["show_hud"] = json!(true);
            entrance["cues"] = json!([
                [2,{"animation_rate":0.0}], [63,{"animation_rate":0.5}],
                [image.word(0x401634)?,{"feedback":{"duration":image.word(0x401642)?,"limit":byte(0x401653)?,"alpha":byte(0x40165a)?}}]
            ]);
            let mut cam = camera(double(0x8830e8)?, single(0x8830f0)?, 0., double(0x883100)?);
            cam["yaw_step"] = json!(double(0x8830f8)?);
            cam["maximum_yaw"] = json!(single(0x8830f4)?);
            cam["elevation_step"] = json!(-double(0x883108)?);
            cam["minimum_elevation"] = json!(single(0x72f838)?);
            entrance["camera"] = cam;
        }
        // Celsius
        0x402900 => {
            let tint = byte(0x4026e6)?;
            let flash = image.word(0x4026ea)?;
            let reveal = image.word(0x4026d4)?;
            let feedback = image.word(0x402720)?;
            entrance["ticks"] = json!(image.word(0x402a10)?);
            entrance["show_party"] = json!(true);
            entrance["show_hud"] = json!(true);
            entrance["hide_combat_indicators"] = json!(true);
            entrance["reveal_at"] = json!(reveal);
            entrance["flash"] = json!({"tick":flash,"color":[255,255,255],"step":byte(0x402708)?,"hold":byte(0x4026ff)?});
            entrance["cues"] = json!([
                [1,{"height":100.}],[tint,{"stage_tint":{"color":[28,28,28],"duration":image.word(0x402799)?,"step":byte(0x4027ab)?}}],
                [tint,{"effect":1}],[flash,{"shake":{"duration":image.word(0x40270f)?,"amplitude":single(0x882db0)? as u8}}],
                [flash,{"feedback":{"duration":feedback,"limit":byte(0x402736)?,"alpha":feedback}}],
                [reveal,pose(0x402842, 0x72f3b8)?],
                [reveal,{"vertical":single(0x883fc4)?}],[image.word(0x40286f)?,{"voice":{"stream":BattleStream::CelsiusOpening.raw()}}],
                [image.word(0x402876)?,pose(0x402899, 0x883068)?]
            ]);
            let mut cam = camera(
                double(0x8830d0)?,
                single(0x7d9220)?,
                double(0x882a68)?,
                double(0x8830e0)?,
            );
            cam["yaw_step"] = json!(double(0x882b40)?);
            cam["elevation_step"] = json!(-double(0x882b40)?);
            cam["minimum_elevation"] = json!(single(0x8830dc)?);
            entrance["camera"] = cam;
        }
        // Gnome
        0x402fb0 => {
            let [effect, land, speak, taunt, idle] = gnome_ticks(image)?;
            entrance["ticks"] = json!(image.word(0x4030b8)?);
            entrance["gravity"] = json!(-1.);
            entrance["show_party"] = json!(true);
            entrance["show_hud"] = json!(true);
            entrance["hide_combat_indicators"] = json!(true);
            entrance["launches"] = json!(launches(package, metadata)?);
            entrance["cues"] = json!([
                [1,{"height":single(0x882e64)?}],[1,pose(0x402c80, 0x72f3b8)?],
                [1,{"expression":4}],[effect,{"effect":1}],
                [land,pose(0x402d84, 0x882e3c)?],
                [land,{"shake":{"duration":image.word(0x402da6)?,"amplitude":single(0x882b20)? as u8}}],
                [land,{"sound":{"cue":BattleCue::GnomeOpening.raw()}}],
                [land,{"expression":1}],[land,{"vertical":single(0x8832f0)?}],[speak,{"voice":{"stream":BattleStream::GnomeOpening.raw()}}],
                [taunt,{"pose":{"clip":"taunt","rate":single(0x882e3c)?,"repeat":false,"blend":byte(0x402e67)?}}],
                [taunt,{"expression":0}],
                [idle,{"pose":{"clip":"idle","rate":single(0x72f3b8)?,"repeat":true,"blend":byte(0x402eb7)?}}]
            ]);
            let mut cam = camera(
                double(0x8830d0)?,
                single(0x7d9220)?,
                double(0x882a68)?,
                double(0x8829a8)?,
            );
            cam["yaw_step"] = json!(double(0x882b40)?);
            cam["elevation_step"] = json!(-double(0x882b40)?);
            cam["minimum_elevation"] = json!(single(0x8830d8)?);
            entrance["camera"] = cam;
        }
        // Final Mithos
        0x4065a0 => {
            let end = image.word(0x406680)?;
            entrance["ticks"] = json!(end);
            entrance["cues"] = json!([[end, "dissolve"]]);
            let mut cam = camera(
                double(0x883358)?,
                profile.center_offset[1] * profile.model_scale - double(0x8829a8)?,
                degrees(0x883408)?,
                degrees(0x883400)?,
            );
            cam["focus_height_step"] = json!(double(0x882b50)?);
            entrance["camera"] = cam;
        }
        // Final Yggdrasill
        0x404b30 => {
            let first_cut = image.word(0x404bec)?;
            let second_cut = image.word(0x404b87)?;
            let pitch = degrees(0x883428)?;
            let opening = camera(
                single(0x883cf8)?,
                single(0x8835c0)?,
                single(0x882c98)? - 360.,
                pitch,
            );
            entrance["ticks"] = json!(image.word(0x404e41)?);
            entrance["camera"] = opening.clone();
            entrance["cues"] = json!([
                [25,{"voice":{"stream":BattleStream::YggdrasillOpening.raw()}}],
                [40,{"pose":{"clip":"taunt","rate":0.2,"repeat":false,"blend":10}}],
                [first_cut,"dissolve"],[320,{"party_voice":{"stream":BattleStream::LloydYggdrasillReply.raw()}}],[320,"party_active_expression"],
                [530,{"voice":{"stream":BattleStream::YggdrasillOpeningFollowup.raw()}}],[second_cut,"dissolve"],
                [650,{"feedback":{"duration":50,"limit":16,"alpha":160}}]
            ]);
            entrance["staging"] = json!({"character":PartyCharacterId::Lloyd.raw(),
                "party_positions":[[-300.,0.,0.],[-450.,0.,200.],[-450.,0.,100.],[-600.,0.,-200.]],
                "enemy_position":[300.,0.,0.],"hide_party_at":second_cut,
                "shots":[
                    [0,{"party":true,"camera":opening,"lateral":20.,"lateral_step":-0.25}],
                    [first_cut+1,{"party":false,"camera":camera(single(0x883cfc)?,single(0x8ad124)?,single(0x883220)?,pitch),"lateral":19.75,"lateral_step":-0.25}],
                    [second_cut+1,{"party":false,"camera":camera(single(0x8e5064)?,single(0x8ad124)?,single(0x882edc)?,pitch),"lateral":0.,"lateral_step":0.}]
                ]
            });
        }
        // Kratos duel and Zelos
        0x403900 | 0x4053c0 => {
            let duel = callback == 0x403900;
            let end = image.word(if duel { 0x403b0c } else { 0x405723 })?;
            let first_cut = image.word(if duel { 0x40392a } else { 0x4054a8 })?;
            let second_cut = image.word(0x40540e)?;
            let pitch = degrees(if duel { 0x883410 } else { 0x883428 })?;
            let radius = if duel {
                double(0x883418)?
            } else {
                single(0x883cf8)?
            };
            entrance["ticks"] = json!(end);
            entrance["letterbox"] = json!(if duel { 64 } else { 0 });
            let opening = camera(
                radius,
                single(if duel { 0x8ad124 } else { 0x8835c0 })?,
                single(0x882c98)? - 360.,
                pitch,
            );
            entrance["camera"] = opening.clone();
            entrance["cues"] = if duel {
                json!([
                    [5,{"pose":{"clip":"slot-23","rate":0.65,"repeat":false,"blend":10}}],
                    [30,{"voice":{"stream":BattleStream::KratosDuelOpening.raw()}}],[first_cut,"dissolve"],[165,{"voice":{"stream":BattleStream::KratosDuelFollowup.raw()}}],
                    [165,{"party_pose":{"clip":"slot-100","rate":0.5,"repeat":false,"blend":10}}],
                    [165,"party_active_expression"],[210,{"sound":{"cue":BattleCue::KratosDuelOpening.raw()}}],[end,"dissolve"]
                ])
            } else {
                json!([
                    [2,{"pose":{"clip":"idle","rate":0.4,"repeat":true,"blend":8}}],
                    [25,{"voice":{"stream":BattleStream::ZelosOpening.raw()}}],[first_cut,"dissolve"],[220,{"party_voice":{"stream":BattleStream::LloydZelosReply.raw()}}],
                    [220,"party_active_expression"],[second_cut,{"voice":{"stream":BattleStream::ZelosOpeningFollowup.raw()}}],[second_cut,"active_expression"],
                    [second_cut,"dissolve"],[450,{"pose":{"clip":"taunt","rate":0.3,"repeat":false,"blend":8}}],
                    [end,"dissolve"]
                ])
            };
            let mut shots =
                vec![json!([0,{"party":true,"camera":opening,"lateral":20.,"lateral_step":-0.25}])];
            shots.push(json!([first_cut+1,{"party":false,
                "camera":camera(if duel {radius} else {single(0x882e64)?},single(0x8ad124)?,single(0x883220)?,pitch),
                "lateral":19.75,"lateral_step":-0.25}]));
            if !duel {
                shots.push(
                    json!([second_cut+1,{"party":false,"camera":camera(single(0x8833f0)?,single(0x8ad124)?,single(0x882edc)?,pitch),
                    "lateral":0.,"lateral_step":0.,"vertical":-49.75,"vertical_step":0.25}]),
                );
                shots.push(json!([image.word(0x405435)?,{"party":false,"camera":camera(single(0x8833f0)?,single(0x8ad124)?,single(0x882edc)?,pitch),"lateral":0.,"lateral_step":0.}]));
            }
            entrance["staging"] = json!({"character":PartyCharacterId::Lloyd.raw(),
                "party_positions":if duel {vec![[-300.,0.,0.]]} else {vec![[-300.,0.,0.],[-450.,0.,200.],[-450.,0.,100.],[-600.,0.,-200.]]},
                "enemy_position":[300.,0.,0.],"enemy_heading":(!duel).then_some(-90.),"hide_party_at":(!duel).then_some(second_cut),
                "fallback":(!duel).then(voice).transpose()?,"shots":shots
            });
        }
        _ => return Ok(None),
    }
    Ok(Some(Opening::Entrance(serde_json::from_value(entrance)?)))
}
