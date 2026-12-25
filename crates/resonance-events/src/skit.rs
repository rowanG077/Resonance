//! A skit owns its portraits and media clock while the field is suspended.
use anyhow::{Context, Result};
use resonance_content::skit::{
    PortraitAsset, PortraitFrame, PortraitRecipe, PortraitTile, SkitCatalog,
};
use std::collections::BTreeMap;

#[derive(Default, Clone)]
pub struct Scene {
    pub definition: Option<resonance_content::skit::document::Key>,
    /// The caller's story clock stays suspended while the skit clock advances.
    pub story_tick: u32,
    pub portraits: BTreeMap<u8, Portrait>,
    /// Native LoadPortrait slots, allocated in call order for this skit.
    pub loaded_portraits: Vec<u32>,
    pub subtitle: String,
    pub subtitle_started: u32,
    pub panel_started: Option<u32>,
    pub media: Option<Media>,
}
#[derive(Debug, Clone)]
pub struct Request {
    pub key: resonance_content::skit::document::Key,
    pub skippable: bool,
    pub preview: bool,
    pub operation: crate::Operation,
}
impl crate::GameWorld {
    /// One scene-scoped operation identifies even requests without a VM waiter.
    pub fn queue_skit(
        &mut self,
        key: resonance_content::skit::document::Key,
        skippable: bool,
        preview: bool,
        operation: Option<crate::Operation>,
    ) -> Result<crate::Operation, String> {
        if self.skit.is_some()
            || self
                .skit_request
                .as_ref()
                .is_some_and(|request| request.operation.is_pending())
        {
            return Err("nested skit request".into());
        }
        let operation = match operation {
            Some(operation) => operation,
            None => self.operations.begin()?,
        };
        if !operation.is_pending() {
            return Err("skit request was cancelled".into());
        }
        self.skit_request = Some(Request {
            key,
            skippable,
            preview,
            operation: operation.clone(),
        });
        Ok(operation)
    }
}
#[derive(Debug, Clone)]
pub struct Media {
    pub original: Option<u32>,
    pub started: u32,
    pub frames: u32,
    pub sample_rate: u32,
    voice_pending: bool,
    pub sound: resonance_content::sound::Key,
}
impl Media {
    // Header preparation and output-buffer priming take ten resident updates.
    const PREPARE_UPDATES: u32 = 10;
    const AHX_BLOCK_SAMPLES: u64 = 1152;
    // Completion includes the final complete block and the mono output buffer.
    const PCM_FIFO_SAMPLES: u64 = 4096;

    pub(crate) fn new(
        original: Option<u32>,
        started: u32,
        sound: resonance_content::sound::Key,
        media: &resonance_content::skit::SkitMedia,
        sample_rate: u32,
    ) -> Self {
        Self {
            original,
            started,
            frames: media.frames,
            sample_rate,
            voice_pending: media.voice.is_some(),
            sound,
        }
    }
    pub fn ready(&self, tick: u32) -> bool {
        tick.saturating_sub(self.started) >= Self::PREPARE_UPDATES
    }

    fn samples(&self, tick: u32) -> u64 {
        // 60 gameplay updates per second; rendering never advances media.
        // Playback begins after the ready acknowledgement, independently of the
        // request/loaded ID used by a parallel subtitle task.
        let elapsed = tick
            .saturating_sub(self.started)
            .saturating_sub(Self::PREPARE_UPDATES + 1);
        u64::from(elapsed) * u64::from(self.sample_rate) / 60
    }
    pub fn finished(&self, tick: u32) -> bool {
        let end = u64::from(self.frames).div_ceil(Self::AHX_BLOCK_SAMPLES)
            * Self::AHX_BLOCK_SAMPLES
            + Self::PCM_FIFO_SAMPLES;
        // Stop transfer and observe the drained output on separate updates;
        // the script dispatcher still owns its subsequent service-wait resume.
        self.samples(tick.saturating_sub(2)) >= end
    }
    pub fn position(&self, tick: u32) -> u32 {
        (self.samples(tick).min(u64::from(self.frames)) * 100 / u64::from(self.sample_rate)) as u32
    }
    fn step(&mut self, tick: u32) -> Option<crate::AudioCommand> {
        if self.voice_pending && tick.saturating_sub(self.started) > Self::PREPARE_UPDATES {
            self.voice_pending = false;
            return Some(crate::AudioCommand::Named(
                crate::NamedAudioCommand::Voice {
                    sound: self.sound.clone(),
                    sample_rate: Some(self.sample_rate),
                    completion: None,
                },
            ));
        }
        None
    }
}
#[derive(Clone)]
pub struct Portrait {
    pub id: i32,
    pub(crate) authored_handle: Option<i32>,
    pub resource: u32,
    pub position: [f32; 3],
    /// Sampled after travel, before the next script writes to the position.
    pub drawn_position: [f32; 2],
    pub(crate) motion: Option<crate::ActorMotion>,
    pub size: [f32; 2],
    pub angle: f32,
    // The shared actor interface retains X/Y angles; flat portraits only use Z.
    pub(crate) tilt: [f32; 2],
    pub color: [f32; 4],
    pub opacity: f32,
    pub scale: f32,
    pub talking: bool,
    pub timeline: Option<u16>,
    pub tiles: Vec<PortraitTile>,
    pub state: Option<String>,
    pub track: Option<(String, usize, u32)>,
    /// Signed alpha units per tick. The renderer uses normalized opacity.
    pub(crate) fade_step: f32,
    pub(crate) scale_target: f32,
    pub(crate) scale_step: f32,
    pub(crate) cursors: [usize; 3],
    pub(crate) forced: [Option<usize>; 2],
    pub(crate) counters: [i16; 3],
}
impl Portrait {
    pub fn new(id: i32, resource: u32, asset: &PortraitAsset) -> Self {
        Self {
            authored_handle: Some(id),
            state: asset
                .states
                .contains_key(&asset.initial)
                .then(|| asset.initial.clone()),
            ..Self::from_tiles(id, resource, asset)
        }
    }

    pub(crate) fn from_tiles(id: i32, resource: u32, asset: &PortraitAsset) -> Self {
        Self {
            id,
            authored_handle: None,
            resource,
            position: [320., 240., 0.],
            drawn_position: [320., 240.],
            motion: None,
            size: asset.size.map(|v| v as f32),
            angle: 0.,
            tilt: [0.; 2],
            color: [1.; 4],
            opacity: 1.,
            scale: 1.,
            talking: false,
            timeline: None,
            tiles: Self::initial_tiles(asset),
            state: None,
            track: None,
            fade_step: 0.,
            scale_target: 1.,
            scale_step: 0.,
            cursors: [0; 3],
            forced: [None; 2],
            counters: [0; 3],
        }
    }
    pub fn selected_image<'a>(
        &self,
        asset: &'a PortraitAsset,
    ) -> Result<Option<&'a resonance_content::skit::PortraitImage>> {
        self.state
            .as_ref()
            .or_else(|| asset.native_states.get(&self.tiles))
            .map(|name| {
                asset
                    .states
                    .get(name)
                    .with_context(|| format!("portrait state {name} is absent"))
            })
            .transpose()
    }
    pub fn select_state(&mut self, asset: &PortraitAsset, name: &str) -> Result<()> {
        anyhow::ensure!(
            asset.states.contains_key(name),
            "portrait state {name} is absent"
        );
        self.state = Some(name.into());
        self.track = None;
        self.timeline = None;
        Ok(())
    }
    pub fn play_track(&mut self, asset: &PortraitAsset, name: &str) -> Result<()> {
        anyhow::ensure!(
            asset.tracks.contains_key(name),
            "portrait track {name} is absent"
        );
        self.track = Some((name.into(), 0, 0));
        self.timeline = None;
        Ok(())
    }
    pub fn copy_layer(
        &mut self,
        asset: &PortraitAsset,
        name: &str,
        position: [i16; 2],
    ) -> Result<()> {
        let image = *asset
            .layers
            .get(name)
            .with_context(|| format!("portrait layer {name} is absent"))?;
        let mut tiles = self.tiles.clone();
        resonance_content::skit::document::portraits::copy_named_tiles(
            asset.size,
            &asset
                .images
                .iter()
                .map(|image| image.size)
                .collect::<Vec<_>>(),
            &mut tiles,
            &PortraitFrame {
                image: Some(image),
                position,
                ticks: 0,
            },
        )?;
        self.tiles = tiles;
        self.state = None;
        self.track = None;
        self.timeline = None;
        Ok(())
    }
    pub(crate) fn initial_tiles(asset: &PortraitAsset) -> Vec<PortraitTile> {
        resonance_content::skit::document::portraits::initial_tiles(asset.size)
    }

    fn step(&mut self, asset: &PortraitAsset, recipe: Option<&PortraitRecipe>) -> Result<()> {
        if let Some(motion) = &self.motion {
            // Travel takes place in the portrait plane, even when the script
            // supplies a depth coordinate for the duration calculation.
            let dx = motion.target[0] - self.position[0];
            let dy = motion.target[1] - self.position[1];
            let distance = dx.hypot(dy);
            if distance < 1. {
                self.motion = None;
            } else {
                let fraction = (motion.speed / distance).min(1.);
                self.position[0] += dx * fraction;
                self.position[1] += dy * fraction;
            }
        }
        self.drawn_position = [self.position[0], self.position[1]];
        if self.fade_step != 0. {
            let alpha = self.opacity * 255. + self.fade_step;
            let limit = self.color[3] * 255.;
            // At exactly zero the script can still read the negative rate.
            if alpha < 0. || alpha >= limit {
                self.fade_step = 0.;
            }
            self.opacity = alpha.clamp(0., limit) / 255.;
        }
        self.scale += self.scale_step;
        if self.scale_step > 0. && self.scale > self.scale_target
            || self.scale_step < 0. && self.scale < self.scale_target
        {
            self.scale = self.scale_target;
            self.scale_step = 0.;
        }
        if let Some((name, cursor, elapsed)) = self.track.clone() {
            let track = asset
                .tracks
                .get(&name)
                .context("portrait track is absent")?;
            let frame = track
                .frames
                .get(cursor)
                .context("portrait track cursor is invalid")?;
            if elapsed == 0 {
                match &frame.action {
                    Some(resonance_content::skit::document::portraits::Action::State(state)) => {
                        anyhow::ensure!(
                            asset.states.contains_key(state),
                            "portrait state is absent"
                        );
                        self.state = Some(state.clone());
                    }
                    Some(resonance_content::skit::document::portraits::Action::Layer {
                        image,
                        position,
                    }) => {
                        self.copy_layer(asset, image, *position)?;
                    }
                    None => {}
                }
            }
            self.track = if elapsed + 1 < frame.duration_ticks {
                Some((name, cursor, elapsed + 1))
            } else if cursor + 1 < track.frames.len() {
                Some((name, cursor + 1, 0))
            } else if track.repeat {
                Some((name, 0, 0))
            } else {
                None
            };
            return Ok(());
        }
        let Some(recipe) = recipe else {
            return Ok(());
        };
        let mut frames = [None; 3];
        for (channel, output) in frames.iter_mut().enumerate() {
            let track = &recipe.tracks[channel];
            if track.is_empty() {
                continue;
            }
            if let Some(Some(cursor)) = self.forced.get(channel) {
                self.cursors[channel] = *cursor;
            }
            let frame = track
                .get(self.cursors[channel])
                .context("portrait timeline cursor outside track")?;
            *output = Some(frame);
            if channel == 1 && !self.talking {
                self.cursors[channel] = 0;
                continue;
            }
            self.counters[channel] = self.counters[channel].wrapping_add(1);
            if self.counters[channel] > frame.ticks {
                self.counters[channel] = 0;
                self.cursors[channel] = (self.cursors[channel] as u8).wrapping_add(1) as usize;
                if self.cursors[channel] == track.len() {
                    self.cursors[channel] = if recipe.repeat[channel] {
                        0
                    } else {
                        track.len() - 1
                    };
                }
            }
        }
        for channel in PortraitRecipe::COPY_ORDER {
            if let Some(frame) = frames[channel] {
                self.patch(asset, frame)?;
            }
        }
        Ok(())
    }

    fn patch(&mut self, asset: &PortraitAsset, frame: &PortraitFrame) -> Result<()> {
        self.state = None;
        resonance_content::skit::document::portraits::copy_tiles(
            asset.size,
            &asset
                .images
                .iter()
                .map(|image| image.size)
                .collect::<Vec<_>>(),
            &mut self.tiles,
            frame,
        )
    }
}
impl Scene {
    // The VM exposes native file handles as integers. A script can use the
    // actual bits in arithmetic or as a coordinate (as Traitors does).
    const PORTRAIT_HANDLE_BASE: i32 = 0xfffe0000u32 as i32;

    pub(crate) fn set_subtitle(&mut self, text: String, tick: u32) {
        self.subtitle = text;
        self.subtitle_started = tick;
        self.panel_started.get_or_insert(tick);
    }

    pub(crate) fn free_portrait_slot(&self) -> Option<u8> {
        (0..resonance_content::skit::MAX_PORTRAITS as u8)
            .find(|slot| !self.portraits.contains_key(slot))
    }

    pub(crate) fn load_portrait(&mut self, resource: u32) -> Result<i32, String> {
        if self.loaded_portraits.len() >= 64 {
            return Err("skit portrait load slots exhausted".into());
        }
        let handle = Self::PORTRAIT_HANDLE_BASE + self.loaded_portraits.len() as i32;
        self.loaded_portraits.push(resource);
        Ok(handle)
    }

    pub(crate) fn is_portrait_handle(value: i32) -> bool {
        value >> 16 == Self::PORTRAIT_HANDLE_BASE >> 16
    }

    pub(crate) fn loaded_portrait(&self, value: i32) -> Option<u32> {
        self.loaded_portraits.get((value as u8) as usize).copied()
    }

    pub(crate) fn step(
        &mut self,
        catalog: &SkitCatalog,
        tick: u32,
    ) -> anyhow::Result<Option<crate::AudioCommand>> {
        for portrait in self.portraits.values_mut() {
            let asset = catalog
                .portraits
                .get(&portrait.resource)
                .ok_or_else(|| anyhow::anyhow!("uncooked skit portrait {}", portrait.resource))?;
            let recipe = portrait
                .timeline
                .map(|index| {
                    catalog
                        .native_portraits
                        .recipes
                        .get(&index)
                        .context("uncooked portrait timeline")
                })
                .transpose()?;
            portrait.step(asset, recipe)?;
        }
        Ok(self.media.as_mut().and_then(|media| media.step(tick)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::skit::PortraitImage;

    fn fixture() -> (PortraitAsset, Portrait) {
        let asset = PortraitAsset {
            size: [16; 2],
            scale: [1; 2],
            states: Default::default(),
            native_states: Default::default(),
            initial: String::new(),
            tracks: Default::default(),
            layers: Default::default(),
            images: [[16; 2], [8; 2], [8; 2], [8; 2]]
                .into_iter()
                .map(|size| PortraitImage {
                    texture: String::new(),
                    size,
                })
                .collect(),
        };
        let portrait = Portrait {
            position: [0.; 3],
            drawn_position: [0.; 2],
            talking: true,
            timeline: Some(0),
            ..Portrait::from_tiles(0, 0, &asset)
        };
        (asset, portrait)
    }

    fn frame(image: Option<u16>, ticks: i16, position: [i16; 2]) -> PortraitFrame {
        PortraitFrame {
            ticks,
            image,
            position,
        }
    }

    #[test]
    fn portrait_tiles_persist_and_copy_in_order_with_signed_linear_positions() -> Result<()> {
        let (mut asset, mut portrait) = fixture();
        let mut recipe = PortraitRecipe {
            tracks: std::array::from_fn(|channel| {
                vec![
                    frame(Some(channel as u16 + 1), 0, [0; 2]),
                    frame(None, 0, [0; 2]),
                ]
            }),
            repeat: [false; 3],
        };
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(portrait.tiles[0].image, 2); // Mouth overwrites eyes and extra.
        asset.states.insert(
            "known-mouth".into(),
            PortraitImage {
                texture: "portraits/test/states/mouth.ktx2".into(),
                size: asset.size,
            },
        );
        asset.initial = "known-mouth".into();
        let authored = Portrait::new(7, 0, &asset);
        assert_eq!(authored.authored_handle, Some(7));
        assert_eq!(
            authored.selected_image(&asset)?.unwrap().texture,
            "portraits/test/states/mouth.ktx2"
        );
        let native = Portrait::from_tiles(7, 0, &asset);
        assert_eq!(native.authored_handle, None);
        assert!(native.selected_image(&asset)?.is_none());
        asset
            .native_states
            .insert(portrait.tiles.clone(), "known-mouth".into());
        assert_eq!(
            portrait.selected_image(&asset)?.unwrap().texture,
            "portraits/test/states/mouth.ktx2"
        );
        recipe.tracks[2][1].image = Some(3);
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(portrait.tiles[0].image, 3); // Skipped writes do not restore old expressions.
        assert!(portrait.selected_image(&asset)?.is_none()); // Valid unmapped copies retain native representation.
        assert!(portrait.select_state(&asset, "missing").is_err());
        recipe.tracks[2][1].image = None;
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(portrait.tiles[0].image, 3);
        portrait.patch(&asset, &frame(Some(1), 0, [-8, 8]))?;
        assert_eq!(portrait.tiles[1], PortraitTile { image: 1, block: 0 });
        portrait.patch(&asset, &frame(Some(1), 0, [-7, -7]))?;
        assert_eq!(portrait.tiles[0].image, 1);
        assert!(portrait.patch(&asset, &frame(Some(1), 0, [-8, 0])).is_err());
        assert!(portrait.patch(&asset, &frame(Some(1), 0, [0, 16])).is_err());
        asset.layers.insert("base".into(), 0);
        portrait.copy_layer(&asset, "base", [0; 2])?;
        assert_eq!(portrait.tiles, Portrait::initial_tiles(&asset)); // Named base restores source, not self-copy.
        asset.images[1].size = [16, 8];
        asset.layers.insert("eyes".into(), 1);
        for position in [[8, 0], [-8, 8], [0, 16], [0, 1]] {
            assert!(portrait.copy_layer(&asset, "eyes", position).is_err());
            assert_eq!(portrait.tiles, Portrait::initial_tiles(&asset));
        }
        portrait.copy_layer(&asset, "eyes", [0, 8])?;
        assert_eq!(portrait.tiles[3], PortraitTile { image: 1, block: 1 });
        let mut narrow = asset;
        narrow.size = [10, 8];
        narrow.images[0].size = narrow.size;
        portrait.tiles = vec![
            PortraitTile { image: 2, block: 0 },
            PortraitTile { image: 3, block: 0 },
        ];
        portrait.patch(&narrow, &frame(Some(0), 0, [8, 0]))?;
        assert_eq!(portrait.tiles[1], portrait.tiles[0]);
        Ok(())
    }

    #[test]
    fn portrait_timing_uses_signed_counters_byte_cursors_and_control_records() -> Result<()> {
        let (mut asset, mut portrait) = fixture();
        let mut recipe = PortraitRecipe {
            tracks: [
                vec![frame(Some(1), -1, [0; 2]), frame(Some(2), 1, [0; 2])],
                Vec::new(),
                Vec::new(),
            ],
            repeat: [false; 3],
        };
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!((portrait.cursors[0], portrait.tiles[0].image), (1, 1));
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(portrait.counters[0], 1);
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!((portrait.cursors[0], portrait.counters[0]), (1, 0));
        recipe.repeat[0] = true;
        portrait.counters[0] = 1;
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(portrait.cursors[0], 0);
        recipe.tracks[0][0].ticks = i16::MAX;
        portrait.counters[0] = i16::MAX;
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!((portrait.cursors[0], portrait.counters[0]), (0, i16::MIN));
        recipe.tracks[0] = vec![frame(None, 0, [0; 2]); 257];
        portrait.cursors[0] = 255;
        portrait.counters[0] = 0;
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(portrait.cursors[0], 0);
        recipe.tracks[1] = vec![frame(Some(1), 0, [0; 2]), frame(Some(2), 0, [0; 2])];
        portrait.talking = false;
        portrait.forced[1] = Some(1);
        portrait.counters[1] = 7;
        portrait.step(&asset, Some(&recipe))?;
        assert_eq!(
            (
                portrait.tiles[0].image,
                portrait.cursors[1],
                portrait.counters[1]
            ),
            (2, 0, 7)
        );
        use resonance_content::skit::document::portraits::{Action, NamedFrame, NamedTrack};
        for name in ["resting", "blink"] {
            asset.states.insert(
                name.into(),
                PortraitImage {
                    texture: format!("portraits/test/states/{name}.ktx2"),
                    size: asset.size,
                },
            );
        }
        asset.initial = "resting".into();
        asset.tracks.insert(
            "blink".into(),
            NamedTrack {
                repeat: false,
                frames: vec![
                    NamedFrame {
                        duration_ticks: 2,
                        action: Some(Action::State("blink".into())),
                    },
                    NamedFrame {
                        duration_ticks: 1,
                        action: Some(Action::State("resting".into())),
                    },
                ],
            },
        );
        portrait.play_track(&asset, "blink")?;
        for name in ["blink", "blink", "resting", "resting"] {
            portrait.step(&asset, None)?;
            assert_eq!(
                portrait.selected_image(&asset)?.unwrap().texture,
                format!("portraits/test/states/{name}.ktx2")
            );
        }
        assert!(portrait.track.is_none());
        Ok(())
    }
}
