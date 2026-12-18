//! Authored scene controls plus the few native REL tables they refer to.
use crate::{dol, rel::Rel};
use anyhow::{Result, ensure};
use resonance_content::{TextureAnimation, overworld::*};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Catalogue {
    end_audio: Vec<CinematicAudio<i16>>,
    scenes: BTreeMap<u16, Recipe>,
}

/// Sounds used by overworld presentation outside the visible scene timelines.
pub(crate) fn retained_sounds() -> Result<Vec<u32>> {
    #[derive(Deserialize)]
    struct Retained {
        retained_sounds: Vec<u32>,
    }
    Ok(
        serde_json::from_str::<Retained>(include_str!("world-cinematic-rules.json"))?
            .retained_sounds,
    )
}

#[derive(Deserialize)]
struct Recipe {
    world: World,
    fade: CinematicFade,
    #[serde(default)]
    initial_audio: Vec<CinematicAudio<i16>>,
    #[serde(default)]
    audio: Vec<CinematicAudioEvent<i16>>,
    sound_table: Option<SoundTable>,
    #[serde(default)]
    actors: BTreeMap<u8, ActorRecipe>,
    dialogue: Option<DialogueRecipe>,
}

#[derive(Deserialize)]
struct SoundTable {
    offset: usize,
    count: usize,
}

#[derive(Deserialize)]
struct DialogueRecipe {
    table_offset: usize,
    lines: Vec<DialogueStyle>,
}

#[derive(Deserialize)]
struct DialogueStyle {
    duration: u16,
    speaker: u8,
}

#[derive(Deserialize)]
struct ActorRecipe {
    #[serde(default)]
    render: CinematicActor,
    opacity_table: Option<usize>,
    #[serde(default)]
    uv: Vec<UvRecipe>,
}

#[derive(Deserialize)]
struct UvRecipe {
    texture: usize,
    clock: CinematicClock,
    #[serde(default)]
    delay_ticks: u32,
    motion: UvMotion,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum UvMotion {
    Scroll {
        axis: usize,
        period: u32,
        step: Option<u32>,
    },
    Linear {
        axis: usize,
        hold: u32,
        pieces: Vec<LinearPiece>,
    },
}

#[derive(Deserialize)]
struct LinearPiece {
    start: u32,
    rate: Scalar,
    offset: Scalar,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Scalar {
    Value(f32),
    Native {
        offset: usize,
        #[serde(default)]
        reciprocal: bool,
    },
}

fn float(bytes: &[u8], at: usize) -> Result<f32> {
    Ok(f32::from_bits(dol::u32(bytes, at)?))
}

impl Scalar {
    fn read(self, rel: &Rel) -> Result<f32> {
        let value = match self {
            Self::Value(value) => value,
            Self::Native { offset, reciprocal } => {
                let value = float(rel.slice(5, offset, 4)?, 0)?;
                if reciprocal { 1. / value } else { value }
            }
        };
        ensure!(value.is_finite(), "nonfinite cinematic parameter");
        Ok(value)
    }
}

fn uv_track(recipe: UvRecipe, rel: &Rel) -> Result<CinematicUv> {
    let axis = match &recipe.motion {
        UvMotion::Scroll { axis, .. } | UvMotion::Linear { axis, .. } => *axis,
    };
    ensure!(axis < 2, "invalid cinematic UV axis");
    let offset = |value| {
        let mut pair = [0.; 2];
        pair[axis] = value;
        pair
    };
    let interpolation = resonance_content::TextureInterpolation::Scroll;
    let (offsets, loop_start) = match recipe.motion {
        UvMotion::Scroll { period, step, .. } => {
            let step = step.unwrap_or(1);
            ensure!(
                (1..=36000).contains(&period) && step != 0 && period.is_multiple_of(step),
                "invalid cinematic scroll period"
            );
            (
                (0..period)
                    .map(|tick| offset((tick / step * step) as f32 / period as f32))
                    .collect(),
                0,
            )
        }
        UvMotion::Linear { hold, pieces, .. } => {
            ensure!(
                hold < 36000
                    && pieces.first().is_some_and(|p| p.start == 0)
                    && pieces.windows(2).all(|p| p[0].start < p[1].start),
                "invalid cinematic linear UV pieces"
            );
            let pieces = pieces
                .into_iter()
                .map(|piece| Ok((piece.start, piece.rate.read(rel)?, piece.offset.read(rel)?)))
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                pieces.iter().all(|piece| piece.0 <= hold),
                "cinematic linear UV piece exceeds duration"
            );
            let offsets = (0..=hold)
                .map(|tick| {
                    let &(start, rate, base) =
                        &pieces[pieces.partition_point(|piece| piece.0 <= tick) - 1];
                    offset(rate.mul_add((tick - start) as f32, base))
                })
                .collect();
            (offsets, hold as usize)
        }
    };
    let animation = TextureAnimation {
        texture: recipe.texture,
        interpolation,
        delay_ticks: recipe.delay_ticks,
        offsets,
        loop_start,
    };
    animation.validate()?;
    Ok(CinematicUv {
        clock: recipe.clock,
        animation,
    })
}

/// The ranch explosions share one controller. Its two native tables hold
/// three burst windows and four pulse windows per scene, in actor-slot order.
fn ranch_actors(rel: &Rel, id: u16) -> Result<BTreeMap<u8, CinematicActor>> {
    let mut actors = BTreeMap::new();
    for (first, count, table) in [(1, 3, 0x27c), (4, 4, 0x2c4)] {
        let offset = table + usize::from(id - 522) * count * 8;
        for (index, row) in rel
            .slice(5, offset, count * 8)?
            .as_chunks::<8>()
            .0
            .iter()
            .enumerate()
        {
            let (begin, end) = (dol::u32(row, 0)?, dol::u32(row, 4)?);
            let ticks = if first == 1 { 47 } else { 95 };
            ensure!(
                end < 36000 && end.checked_sub(begin) == Some(ticks - 1),
                "cinematic atlas window mismatch"
            );
            let mut offsets = vec![[0.; 2]; begin as usize];
            offsets.extend((0..ticks).map(|elapsed| {
                let frame = if first == 1 {
                    (((elapsed + 1) / 6 + 1) as f32) / 8.
                } else {
                    let pulse = match elapsed / 2 {
                        0..3 => 1,
                        3..9 => 2,
                        9..16 => 3,
                        16..24 => 4,
                        24..29 => 3,
                        29..34 => 2,
                        34..43 => 1,
                        _ => 0,
                    };
                    pulse as f32 / 4.
                };
                [0., frame]
            }));
            let loop_start = offsets.len();
            offsets.push([0.; 2]);
            actors.insert(
                first + index as u8,
                CinematicActor {
                    depth_write: Some(false),
                    depth_test: Some(true),
                    blend: Some(CinematicBlend::Additive),
                    uv: vec![CinematicUv {
                        clock: CinematicClock::Scene,
                        animation: TextureAnimation {
                            texture: 0,
                            interpolation: resonance_content::TextureInterpolation::Step,
                            delay_ticks: 0,
                            offsets,
                            loop_start,
                        },
                    }],
                    ..Default::default()
                },
            );
        }
    }
    Ok(actors)
}

pub(crate) struct SceneRule {
    pub world: World,
    pub presentation: CinematicPresentation<i16>,
    pub dialogue: Vec<CinematicDialogue<u32, u8>>,
}

pub(crate) fn read(rel: &Rel) -> Result<BTreeMap<u16, SceneRule>> {
    let catalogue: Catalogue = serde_json::from_str(include_str!("world-cinematic-rules.json"))?;
    ensure!(
        catalogue.scenes.keys().copied().eq(513..=526),
        "incomplete cinematic rules"
    );
    catalogue
        .scenes
        .into_iter()
        .map(|(id, recipe)| {
            let dialogue = recipe
                .dialogue
                .map(|source| {
                    source
                        .lines
                        .into_iter()
                        .enumerate()
                        .map(|(index, style)| {
                            let at = source.table_offset + index * 12;
                            let row = rel.slice(6, at, 12)?;
                            let (section, offset) = rel.pointer(6, at + 8)?;
                            Ok(CinematicDialogue {
                                tick: dol::u32(row, 0)?,
                                voice: dol::u32(row, 4)?,
                                text: rel.text(section, offset)?,
                                duration: style.duration,
                                speaker: style.speaker,
                            })
                        })
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?
                .unwrap_or_default();
            let mut audio = recipe.audio;
            if let Some(table) = recipe.sound_table {
                ensure!(table.count <= 256, "oversized cinematic sound table");
                for index in 0..table.count {
                    let row = rel.slice(5, table.offset + index * 4, 4)?;
                    audio.push(CinematicAudioEvent {
                        tick: u32::try_from(i16::from_be_bytes(row[..2].try_into()?))?,
                        before_dialogue: false,
                        action: CinematicAudio::Sound {
                            sound: i16::from_be_bytes(row[2..4].try_into()?),
                            pan: 64,
                            volume: 127,
                            slot: None,
                            repeat: false,
                        },
                    });
                }
            }
            audio.sort_by_key(|event| (event.tick, !event.before_dialogue));
            let actors = if (522..=524).contains(&id) {
                ranch_actors(rel, id)?
            } else {
                recipe
                    .actors
                    .into_iter()
                    .map(|(actor, mut source)| {
                        if let Some(at) = source.opacity_table {
                            let row = rel.slice(5, at, 4)?;
                            source.render.opacity = Some(CinematicOpacity {
                                begin: u32::from(dol::u16(row, 0)?),
                                end: u32::from(dol::u16(row, 2)?),
                            });
                        }
                        source.render.uv = source
                            .uv
                            .into_iter()
                            .map(|uv| uv_track(uv, rel))
                            .collect::<Result<_>>()?;
                        Ok((actor, source.render))
                    })
                    .collect::<Result<_>>()?
            };
            Ok((
                id,
                SceneRule {
                    world: recipe.world,
                    presentation: CinematicPresentation {
                        fade: recipe.fade,
                        initial_audio: recipe.initial_audio,
                        audio,
                        end_audio: catalogue.end_audio.clone(),
                        actors,
                    },
                    dialogue,
                },
            ))
        })
        .collect()
}
