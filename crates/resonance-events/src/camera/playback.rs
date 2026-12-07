use resonance_content::camera_motion::CameraMotion;
use symphonia_constants::CameraTrackCommand;

scene_state! {
#[derive(Debug, Clone)]
pub struct CameraTrack {
    pub resource: u32 = resource,
    pub start_tick: u32 = tick,
    pub(crate) frame: f32,
    pub(crate) sampled_frames: [f32; 2],
    pub(crate) rate: f32 = 0.5,
    pub(crate) playing: bool = true,
    pub(crate) repeat: u8,
    pub(crate) completed: bool,
    pub(crate) target_actor: i32,
    pub(crate) target_offset: [f32; 3],
}
pub fn new(resource: u32, tick: u32) -> Self;
}

impl CameraTrack {
    pub fn finished(&self) -> bool {
        self.completed
    }

    pub fn frame(&self) -> f32 {
        self.frame
    }

    pub(crate) fn seek(&mut self, frame: f32) {
        self.frame = frame;
    }

    /// Scale the offset in double precision and round to f32 only after
    /// clamping the frame to the track duration.
    pub(crate) fn map_position(&mut self, position: i32, start: i32, end: i32, duration: f32) {
        let duration = f64::from(duration);
        let step = duration / (f64::from(end) - f64::from(start));
        let frame = (f64::from(position) - f64::from(start)) * step;
        self.seek(if frame.is_nan() {
            f32::NAN
        } else {
            frame.clamp(0., duration) as f32
        });
    }

    /// Advance once after publishing the sampled camera pose. Each update
    /// uses single precision and wraps at most once in either direction.
    pub(crate) fn advance(&mut self, duration: f32) {
        if !self.playing {
            return;
        }
        self.frame += self.rate;
        if self.frame < 0. {
            self.frame += duration;
        }
        if self.frame > duration {
            self.completed = true;
            if self.repeat == 0 {
                self.playing = false;
                self.frame = duration;
            } else {
                self.frame -= duration;
            }
        }
    }

    pub(crate) fn configure(&mut self, operation: i32, value: i32, duration: f32) -> i32 {
        use CameraTrackCommand::*;
        match CameraTrackCommand::try_from(operation) {
            Ok(Resume) => self.playing = true,
            Ok(Pause | Rewind) => {
                self.playing = false;
                if operation == Rewind.raw() {
                    self.seek(0.);
                }
            }
            Ok(SeekFrame) => self.seek(value as f32),
            Ok(SetRatePercent) => self.rate = value as f32 / 200.,
            Ok(SetRepeat) => self.repeat = value as u8,
            // Gekko fctiwz returns MIN for an unordered mapped frame.
            Ok(ReadFrame) if self.frame.is_nan() => return i32::MIN,
            Ok(ReadFrame) => return self.frame as i32,
            Ok(ReadDuration) => return duration as i32,
            Ok(ReadFrameStep) => return self.rate as i32,
            Ok(ReadRepeat) => return i32::from(self.repeat),
            Ok(ReadCompleted) => return i32::from(self.completed),
            Ok(SetTargetActor) => {
                self.target_actor = value;
                return value;
            }
            Ok(SetTargetOffsetX | SetTargetOffsetY | SetTargetOffsetZ) => {
                let offset = &mut self.target_offset[(operation - SetTargetOffsetX.raw()) as usize];
                *offset = value as f32;
                return *offset as i32;
            }
            Err(_) => {}
        }
        0
    }
    pub fn sample(&self, motion: &CameraMotion) -> anyhow::Result<resonance_content::CameraKey> {
        motion.sample(self.frame)
    }

    pub(crate) fn visit(
        &mut self,
        motion: &CameraMotion,
    ) -> anyhow::Result<resonance_content::CameraKey> {
        let key = self.sample(motion)?;
        self.sampled_frames = [self.sampled_frames[1], self.frame];
        Ok(key)
    }

    /// The title presents the preceding camera visit, including real seeks
    /// and rate changes, rather than reconstructing it from elapsed time.
    pub fn sample_previous(
        &self,
        motion: &CameraMotion,
    ) -> anyhow::Result<resonance_content::CameraKey> {
        motion.sample(self.sampled_frames[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_advancement_keeps_single_precision_wrap_and_completion_semantics() {
        for (frame, duration, rate, repeat, playing, updates, bits, completed, active) in [
            (0., 100., 0.005, 0, true, 10000, 0x42480183, false, true),
            (20., 20., 0.5, 0, true, 1, 0x41a00000, true, false),
            (20., 20., 0.5, 2, true, 1, 0x3f000000, true, true),
            (0., 20., -50., 0, true, 1, 0xc1f00000, false, true),
            (0., 20., 50., 1, true, 1, 0x41f00000, true, true),
            (90., 20., 0.5, 0, false, 1, 0x42b40000, false, false),
        ] {
            let mut track = CameraTrack {
                frame,
                rate,
                repeat,
                playing,
                ..CameraTrack::new(22, 0)
            };
            for _ in 0..updates {
                track.advance(duration);
            }
            assert_eq!(track.frame().to_bits(), bits);
            assert_eq!((track.finished(), track.playing), (completed, active));
        }
        let mut track = CameraTrack::new(22, 0);
        track.configure(1, 0, 20.);
        track.configure(3, 90, 20.);
        assert_eq!(track.frame(), 90., "paused seeks remain raw");
        track.configure(5, 257, 20.);
        assert_eq!(track.configure(9, 0, 20.), 1);
        assert_eq!(track.configure(99, 0, 20.), 0);
        track.map_position(5, 5, 5, 20.);
        resonance_content::observe!(track.frame().is_nan(), track.configure(6, 0, 20.) => i32::MIN);
    }

    #[test]
    fn title_history_uses_actual_camera_visits_across_native_seeks() {
        let motion = CameraMotion::from_keys(&[
            resonance_content::CameraKey::looking_at(0., [0.; 3], [0., 10., 0.]),
            resonance_content::CameraKey::looking_at(20., [40., 0., 0.], [0., 10., 0.]),
        ])
        .unwrap();
        let mut track = CameraTrack::new(22, 0);
        for expected in [0., 0.5, 1.] {
            assert_eq!(track.visit(&motion).unwrap().time, expected);
            track.advance(20.);
        }
        assert_eq!(track.sample_previous(&motion).unwrap().time, 0.5);
        track.configure(3, 15, 20.);
        track.configure(4, -100, 20.);
        assert_eq!(track.visit(&motion).unwrap().time, 15.);
        track.advance(20.);
        assert_eq!(track.sample_previous(&motion).unwrap().time, 1.);
        assert_eq!(track.visit(&motion).unwrap().time, 14.5);
        assert_eq!(track.sample_previous(&motion).unwrap().time, 15.);
    }
}
