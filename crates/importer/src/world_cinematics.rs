//! Names, presentation rules and camera tracks for the fourteen world cutscenes.
use crate::dol;
use anyhow::{Result, ensure};
use resonance_content::{
    CameraKey,
    camera_motion::CameraMotion,
    field_audio::document::{EFFECTS, SPEECH},
    overworld::{
        CinematicDialogue, CinematicPresentation, World,
        document::{
            ModelKey, Presentation,
            cinematics::{Completion, Key},
        },
    },
    resources::NativeBindings,
    sound,
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
pub struct Names {
    pub name: String,
    pub actors: BTreeMap<u8, String>,
}

pub struct SceneRule {
    pub presentation: CinematicPresentation<i16>,
    pub dialogue: Vec<CinematicDialogue<u32, u8>>,
}

/// World and camera selection plus the actions run when the scene ends.
pub struct SceneControls {
    pub world: World,
    pub sky: bool,
    pub camera_shake: Option<u32>,
    pub completion: Completion,
}

/// Shared names and audio bindings for world cutscenes.
pub struct Catalogue {
    pub bindings: NativeBindings<Presentation>,
    sound_bindings: NativeBindings<sound::Definition>,
    voice_bindings: NativeBindings<sound::Definition>,
}

impl Catalogue {
    pub fn read(library: &Path) -> Result<(BTreeMap<u16, Names>, Self)> {
        let names: BTreeMap<u16, Names> =
            serde_json::from_str(include_str!("world-cinematic-names.json"))?;
        ensure!(
            names.keys().copied().eq(513..=526),
            "incomplete cinematic names"
        );
        let sound_bindings: NativeBindings<sound::Definition> =
            crate::authoring::read_json(library, EFFECTS)?;
        let voice_bindings: NativeBindings<sound::Definition> =
            crate::authoring::read_json(library, SPEECH)?;
        let bindings = NativeBindings::<Presentation>::new(
            names
                .iter()
                .map(|(&id, scene)| {
                    Ok((
                        u32::from(id),
                        Key::new(format!("world/cinematics/{}", scene.name))?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?,
        )?;
        Ok((
            names,
            Self {
                bindings,
                sound_bindings,
                voice_bindings,
            },
        ))
    }

    pub fn presentation(
        &self,
        controls: SceneControls,
        rule: &SceneRule,
        camera_path: String,
        actors: BTreeMap<u8, ModelKey>,
    ) -> Result<Presentation> {
        Ok(Presentation {
            world: controls.world,
            return_state: None,
            presentation: rule.presentation.clone().try_map(|id| {
                Ok::<_, anyhow::Error>(self.sound_bindings.target(u32::try_from(id)?)?.clone())
            })?,
            camera: camera_path,
            actors,
            dialogue: rule
                .dialogue
                .iter()
                .map(|line| {
                    Ok(CinematicDialogue {
                        tick: line.tick,
                        duration: line.duration,
                        speaker: crate::characters::source_key(u32::from(line.speaker))?,
                        text: line.text.clone(),
                        voice: self.voice_bindings.target(line.voice)?.clone(),
                    })
                })
                .collect::<Result<_>>()?,
            sky: controls.sky,
            camera_shake: controls.camera_shake,
            completion: controls.completion,
        })
    }
}

pub fn camera(source: &[u8]) -> Result<Vec<u8>> {
    ensure!(source.starts_with(b"CAMM"), "missing cinematic CAMM camera");
    let count = dol::u32(source, 8)? as usize;
    let target = dol::u32(source, 4)? as usize + 12;
    ensure!(
        (2..=10_000).contains(&count),
        "invalid cinematic camera key count"
    );
    let mut keys = Vec::with_capacity(count);
    for index in 0..count {
        let position = 12 + index * 36;
        let aim = target + index * 20;
        let time = f32::from_bits(dol::u32(source, position)?);
        ensure!(
            time == f32::from_bits(dol::u32(source, aim)?),
            "camera position and target times differ"
        );
        let point = |at| -> Result<[f32; 3]> {
            Ok([
                f32::from_bits(dol::u32(source, at)?),
                f32::from_bits(dol::u32(source, at + 4)?),
                f32::from_bits(dol::u32(source, at + 8)?),
            ])
        };
        keys.push(CameraKey {
            time,
            position: point(position + 4)?,
            target: point(aim + 4)?,
            orientation: [
                f32::from_bits(dol::u32(source, position + 16)?),
                f32::from_bits(dol::u32(source, position + 20)?),
                f32::from_bits(dol::u32(source, position + 24)?),
                f32::from_bits(dol::u32(source, position + 28)?),
            ],
        });
    }
    CameraMotion::from_keys(&keys)?.encode()
}
