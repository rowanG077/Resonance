//! Cooked cue programs mixed through shared effects.
#[cfg(test)]
use crate::package::Loaded;
use crate::{
    effect::{Prepared, Stream},
    reverb,
    sequence::{LiveControls, shared::Synthesizer},
};
use anyhow::{Result, ensure};
#[cfg(test)]
use std::sync::Arc;

pub struct Studio {
    voices: Vec<Stream>,
    synthesizer: Synthesizer,
    effects: reverb::Studio,
    control: LiveControls,
}

impl Studio {
    pub fn new(parameters: [[f32; 5]; 2]) -> Result<Self> {
        Ok(Self {
            voices: Vec::new(),
            synthesizer: Synthesizer::default(),
            control: LiveControls {
                pan: Some(64),
                ..Default::default()
            },
            effects: reverb::Studio::new(parameters)?,
        })
    }

    pub fn play(&mut self, cue: impl Into<Prepared>) -> Result<()> {
        let mut stream = Stream::in_synthesizer(cue, &self.synthesizer)?;
        stream.set_shared_controls([self.control; crate::CONTROLS_PER_BLOCK])?;
        self.voices.push(stream);
        Ok(())
    }

    pub fn set_group_volume(&mut self, volume: f32) -> Result<()> {
        ensure!(
            crate::volume::normalized(volume),
            "invalid cue group volume"
        );
        self.control.volume = volume;
        for voice in &mut self.voices {
            voice.set_shared_controls([self.control; crate::CONTROLS_PER_BLOCK])?;
        }
        Ok(())
    }

    /// A failed program is retired before reporting its error. Returning Ok from
    /// the callback keeps the remaining voices and shared effect tail audible.
    pub fn next_frame(
        &mut self,
        mut on_error: impl FnMut(anyhow::Error) -> Result<()>,
    ) -> Result<[i16; 2]> {
        // A recording queued mid-block is admitted at the next boundary.
        // Changes to the group fader are submitted by set_group_volume.
        if self
            .synthesizer
            .frame()
            .is_multiple_of(crate::BLOCK_FRAMES as u64)
        {
            for voice in self.voices.iter_mut().filter(|voice| !voice.started()) {
                voice.set_shared_controls([self.control; crate::CONTROLS_PER_BLOCK])?;
            }
        }
        let error = self.synthesizer.advance().err();
        let mut buses = [[0i32; 2]; 3];

        self.voices.retain_mut(|voice| voice.mix(&mut buses));
        crate::sequence::add_frame(&mut buses, self.synthesizer.unread_frame());
        if let Some(error) = error {
            on_error(error.context("cue program rendering failed"))?;
        }
        Ok(crate::sequence::pcm16(self.effects.process(buses)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CONTROL_FRAMES, RELEASE_FRAMES, SOURCE_RATE,
        data::{Command, Interpolation, Note},
        fixtures::*,
    };

    fn signal_cue(
        mode: Interpolation,
        key: u8,
        pcm: Vec<i16>,
        automation: Vec<Command>,
    ) -> Arc<Loaded> {
        let mut case = Scenario::default();
        let mut commands = vec![
            interpolation(mode, 0),
            Command::VolumeControl { value: 16383 },
            START_SAMPLE,
        ];
        commands.extend(automation);
        commands.push(Command::End);
        case.program(1, commands);
        let note = Note {
            key,
            ..FULL_VELOCITY
        };
        case = case.sound(1, 99, note.polyphony(crate::sequence::VOICE_BUDGET as u8));
        case.linear_gain(127.);
        // Normalized two-tap delay exercises polyphase filtering without an imported bank.
        case.coefficients(0, 256);
        case.signal(pcm, false);
        case.sample().rate = (SOURCE_RATE / 2) as u16;
        case.load()
    }

    fn direct(pcm: Vec<i16>, commands: impl Into<Vec<Command>>) -> Arc<Loaded> {
        signal_cue(Interpolation::Direct, 60, pcm, commands.into())
    }

    fn playing(cues: impl IntoIterator<Item = Arc<Loaded>>) -> Studio {
        let mut studio = Studio::new(DRY).unwrap();
        for cue in cues {
            studio.play(cue).unwrap();
        }
        studio
    }

    fn render_signal(cues: impl IntoIterator<Item = Arc<Loaded>>) -> Vec<[i16; 2]> {
        let mut studio = playing(cues);
        let output = (0..SOURCE_RATE)
            .map(|_| studio.next_frame(Err).unwrap())
            .collect();
        assert!(
            studio.voices.is_empty(),
            "finite analytic cue did not complete"
        );
        output
    }

    #[test]
    fn cue_resampling_preserves_tone_frequency_and_amplitude_across_octaves() {
        const PERIOD: usize = 64;
        const AMPLITUDE: f64 = 8192.;
        let pcm: Vec<_> = (0..4096)
            .map(|frame| {
                (AMPLITUDE * (std::f64::consts::TAU * frame as f64 / PERIOD as f64).sin()).round()
                    as i16
            })
            .collect();
        // Linear interpolation's sine curvature bound, plus integer PCM/gain rounding.
        let error_bound = AMPLITUDE * (std::f64::consts::TAU / PERIOD as f64).powi(2) / 8. + 4.;
        for mode in [Interpolation::Linear, Interpolation::Polyphase] {
            for (key, output_period) in [(48, 256), (60, 128), (72, 64)] {
                let output = render_signal([signal_cue(mode, key, pcm.clone(), vec![])]);
                let filter_span = 4 * output_period / PERIOD;
                let source_end = pcm.len() * output_period / PERIOD;
                let stable = &output[filter_span..source_end - filter_span];
                for window in stable.chunks_exact(1024) {
                    let (mut energy, mut sine, mut cosine) = (0., 0., 0.);
                    for (frame, sample) in window.iter().enumerate() {
                        assert_eq!(sample[0], sample[1]);
                        let sample = f64::from(sample[0]);
                        let phase = std::f64::consts::TAU * frame as f64 / output_period as f64;
                        energy += sample * sample;
                        sine += sample * phase.sin();
                        cosine += sample * phase.cos();
                    }
                    let frames = window.len() as f64;
                    let rms = (energy / frames).sqrt();
                    assert!(
                        (rms - AMPLITUDE / 2_f64.sqrt()).abs() <= error_bound,
                        "key {key}: RMS {rms}"
                    );
                    let fundamental = 2. * (sine * sine + cosine * cosine) / frames;
                    let residual = ((energy - fundamental).max(0.) / frames).sqrt();
                    assert!(
                        residual <= error_bound,
                        "key {key}: wrong frequency or distorted PCM ({residual})"
                    );
                }
                assert!(!audible(
                    &output[source_end + filter_span + RELEASE_FRAMES as usize..]
                ));
            }
        }
    }

    #[test]
    fn finite_cues_render_the_last_sample_through_both_filters() {
        let mut pcm = vec![0; 64];
        *pcm.last_mut().unwrap() = 16000;
        for mode in [Interpolation::Linear, Interpolation::Polyphase] {
            let output = render_signal([signal_cue(mode, 60, pcm.clone(), vec![])]);
            assert!(!audible(&output[..128]));
            assert!(
                output[128..136].iter().any(|sample| sample[0] > 1000),
                "last sample was discarded with filter history"
            );
            assert!(!audible(&output[136 + RELEASE_FRAMES as usize..]));
        }
    }

    #[test]
    fn cue_volume_fades_resume_after_intervening_level_changes() {
        let restore = level(127);
        let commands = vec![
            wait_ms(50),
            Step::FadeVolume(0, 0, None, 100, false).build(),
            wait_ms(52),
            restore,
            wait_ms(48),
            restore,
            wait_ms(3),
            restore,
        ];
        let output = render_signal([direct(vec![8192; 160 * CONTROL_FRAMES], commands)]);
        let full = output[49 * CONTROL_FRAMES];
        assert!(full.iter().all(|&sample| sample > 100));
        // The 102 ms wake splits the five-ms update into two and three ms.
        // At 150 ms the fade consumes the setter while clearing its last
        // fractional remainder. The setter at 153 ms then stays audible.
        for (ticks, gain) in [
            (50..55, 0.95),
            (100..102, 0.45),
            (102..105, 0.43),
            (105..110, 0.4),
            (150..153, 0.),
            (153..160, 1.),
        ] {
            let frames = ticks.start * CONTROL_FRAMES..ticks.end * CONTROL_FRAMES;
            for stereo in &output[frames] {
                for (&sample, reference) in stereo.iter().zip(full) {
                    let expected = f64::from(reference) * gain;
                    assert!(
                        (f64::from(sample) - expected).abs() <= 2.,
                        "at {ticks:?} ms: expected {expected}, got {sample}"
                    );
                }
            }
        }
    }

    #[test]
    fn failed_program_is_reported_once_while_healthy_cues_continue() {
        let broken = direct(vec![0; 16], vec![jump(1, 3)]);
        let healthy = direct(vec![123; 16], vec![]);
        let expected = render_signal([healthy.clone()]);
        assert!(audible(&expected));
        for paranoid in [false, true] {
            let mut studio = playing([broken.clone(), healthy.clone()]);
            let mut errors = 0;
            let first = studio.next_frame(|error| {
                errors += 1;
                assert!(format!("{error:#}").contains("instruction budget"));
                if paranoid { Err(error) } else { Ok(()) }
            });
            assert_eq!(errors, 1);
            assert_eq!(first.is_err(), paranoid);
            let mut output: Vec<_> = first.into_iter().collect();
            let skipped = usize::from(paranoid);
            while !studio.voices.is_empty() && skipped + output.len() < expected.len() {
                output.push(studio.next_frame(Err).unwrap());
            }
            assert!(studio.voices.is_empty(), "healthy cue did not complete");
            assert_eq!(output, expected[skipped..skipped + output.len()]);
        }
    }

    #[test]
    fn cue_programs_share_global_controls() {
        use crate::data::{ControlTarget, Operand, Variable};
        let writer = direct(vec![0; 16], [set(Variable::Global(0), -8192)]);
        let source = Operand::Variable(Variable::Global(0));
        let volume = Step::SelectControl(ControlTarget::Volume, source, 65536).build();
        let reader = direct(vec![8192; 64], [volume]);
        let isolated = render_signal([reader.clone()]);
        assert!(audible(&isolated));
        let mixed = render_signal([writer, reader]);
        assert_eq!(mixed, vec![[0; 2]; isolated.len()]);
    }

    #[test]
    fn overlapping_cues_share_the_sound_effect_voice_budget() {
        let cue = direct(vec![128; 64], vec![]);
        let expected = render_signal([cue.clone()]);
        let budget = crate::sequence::SOUND_EFFECT_VOICE_BUDGET;
        let overlap = render_signal(std::iter::repeat_n(cue, budget + 1));
        assert_eq!(overlap.len(), expected.len());
        for (frame, mixed) in expected.into_iter().zip(overlap) {
            assert_eq!(mixed, frame.map(|sample| sample * budget as i16));
        }
    }

    #[test]
    fn audible_program_failure_keeps_its_release_and_the_healthy_cue() {
        let healthy = direct(vec![1000; 4096], vec![]);
        let expected = render_signal([healthy.clone()]);
        let broken = direct(vec![4000; 4096], vec![wait_ms(10), jump(1, 4)]);
        let mut studio = playing([broken, healthy]);
        let mut errors = Vec::new();
        let output: Vec<_> = (0..expected.len())
            .map(|frame| {
                studio
                    .next_frame(|error| {
                        assert!(format!("{error:#}").contains("instruction budget"));
                        errors.push(frame);
                        Ok(())
                    })
                    .unwrap()
            })
            .collect();
        assert_eq!(errors.len(), 1);
        let failed_at = errors[0];
        assert!(failed_at > 0 && output[failed_at - 1][0] > expected[failed_at - 1][0]);
        assert!(
            output[failed_at][0] > expected[failed_at][0],
            "audible failure lost its release"
        );
        let released_at = failed_at + RELEASE_FRAMES as usize;
        assert_eq!(output[released_at..], expected[released_at..]);
        assert!(studio.voices.is_empty());
    }

    #[test]
    fn simultaneous_auxiliary_returns_quantize_after_voice_summing() {
        let pcm = vec![4; 16];
        let completion_limit = (pcm.len() * 2 + RELEASE_FRAMES as usize).div_ceil(160) * 160 + 160;
        let cue = direct(pcm, vec![Command::Auxiliary { bus: 1, value: 127 }]);
        let parameters = [[1.0, 0.5, 1.0, 0.8, 0.01]; 2];
        let mut single = Studio::new(parameters).unwrap();
        let mut overlap = Studio::new(parameters).unwrap();
        single.play(cue.clone()).unwrap();
        overlap.play(cue.clone()).unwrap();
        overlap.play(cue).unwrap();
        let mut rounded_after_summing = false;
        for _ in 0..completion_limit {
            let one = single.next_frame(Err).unwrap();
            let two = overlap.next_frame(Err).unwrap();
            rounded_after_summing |= (0..2).any(|channel| two[channel] > one[channel] * 2);
            if single.voices.is_empty() && overlap.voices.is_empty() {
                break;
            }
        }
        assert!(
            rounded_after_summing,
            "auxiliary returns were rounded per voice"
        );
        assert!(single.voices.is_empty() && overlap.voices.is_empty());
    }
}
