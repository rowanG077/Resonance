use crate::CameraTrack;
use resonance_content::camera_motion::CameraMotion;
use symphonia_constants::CameraTrackCommand;

impl CameraTrack {
    pub fn new(resource: u32, tick: u32) -> Self {
        Self {
            resource,
            start_tick: tick,
            frame: 0.,
            sampled_frames: [0.; 2],
            rate: 0.5,
            playing: true,
            repeat: 0,
            completed: false,
            target_actor: 0,
            target_offset: [0.; 3],
        }
    }

    pub fn finished(&self) -> bool {
        self.completed
    }

    pub fn frame(&self) -> f32 {
        self.frame
    }

    pub(crate) fn seek(&mut self, frame: f32) {
        self.frame = frame;
    }

    /// Native80048E40 divides duration by the range, then scales the offset
    /// in double precision and rounds only the final, bounded frame to f32.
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

    /// Native8005E268 advances once after publishing the sampled camera pose.
    /// Keep each single-precision operation and the original one-wrap branches.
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

    pub(crate) fn configure(
        &mut self,
        operation: i32,
        value: i32,
        duration: f32,
    ) -> Result<i32, String> {
        Ok(match CameraTrackCommand::try_from(operation) {
            Ok(CameraTrackCommand::Resume) => {
                self.playing = true;
                0
            }
            Ok(CameraTrackCommand::Pause | CameraTrackCommand::Rewind) => {
                self.playing = false;
                if operation == CameraTrackCommand::Rewind.raw() {
                    self.seek(0.);
                }
                0
            }
            Ok(CameraTrackCommand::SeekFrame) => {
                self.seek(value as f32);
                0
            }
            Ok(CameraTrackCommand::SetRatePercent) => {
                self.rate = value as f32 / 200.;
                0
            }
            Ok(CameraTrackCommand::SetRepeat) => {
                self.repeat = value as u8;
                0
            }
            // Gekko fctiwz returns MIN for an unordered mapped frame.
            Ok(CameraTrackCommand::ReadFrame) => {
                if self.frame.is_nan() {
                    i32::MIN
                } else {
                    self.frame as i32
                }
            }
            Ok(CameraTrackCommand::ReadDuration) => duration as i32,
            Ok(CameraTrackCommand::ReadFrameStep) => self.rate as i32,
            Ok(CameraTrackCommand::ReadRepeat) => i32::from(self.repeat),
            Ok(CameraTrackCommand::ReadCompleted) => i32::from(self.completed),
            Ok(CameraTrackCommand::SetTargetActor) => {
                self.target_actor = value;
                value
            }
            Ok(
                CameraTrackCommand::SetTargetOffsetX
                | CameraTrackCommand::SetTargetOffsetY
                | CameraTrackCommand::SetTargetOffsetZ,
            ) => {
                self.target_offset
                    [(operation - i32::from(CameraTrackCommand::SetTargetOffsetX)) as usize] =
                    value as f32;
                self.target_offset
                    [(operation - i32::from(CameraTrackCommand::SetTargetOffsetX)) as usize]
                    as i32
            }
            _ => 0,
        })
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
        // Original DOL8005E628..8005E6A8 instruction snapshots from readable-scripts.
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
        track.configure(1, 0, 20.).unwrap();
        track.configure(3, 90, 20.).unwrap();
        assert_eq!(track.frame(), 90., "paused seeks remain raw");
        track.configure(5, 257, 20.).unwrap();
        assert_eq!(track.configure(9, 0, 20.).unwrap(), 1);
        assert_eq!(track.configure(99, 0, 20.).unwrap(), 0);
        track.map_position(5, 5, 5, 20.);
        assert!(track.frame().is_nan());
        assert_eq!(track.configure(6, 0, 20.).unwrap(), i32::MIN);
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
        track.configure(3, 15, 20.).unwrap();
        track.configure(4, -100, 20.).unwrap();
        assert_eq!(track.visit(&motion).unwrap().time, 15.);
        track.advance(20.);
        assert_eq!(track.sample_previous(&motion).unwrap().time, 1.);
        assert_eq!(track.visit(&motion).unwrap().time, 14.5);
        assert_eq!(track.sample_previous(&motion).unwrap().time, 15.);
    }
}
