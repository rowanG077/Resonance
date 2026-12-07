//! Ordinary casting gestures with only actor-specific differences in JSON.
use crate::{
    battle_action::{ActionPose, POSE_BLEND, POSE_RATE},
    battle_motion::MotionRole,
};

#[symphonia_script::asset(overrides, strict, Copy, PartialEq)]
pub struct Casting {
    /// Chant duration before technique adjustments and explicit enemy overrides.
    pub base_ticks: i16,
    pub chant_once: bool,
    pub chant_loop_start: f32,
    #[serde(with = "crate::battle_motion::optional_byte")]
    pub recovery_motion: Option<u8>,
    pub opening: ActionPose,
    pub release: ActionPose,
    pub release_loop_start: f32,
}

impl Default for Casting {
    fn default() -> Self {
        let gesture = |role: MotionRole, start| ActionPose {
            clip: role.id(),
            start,
            end: None,
            rate: POSE_RATE,
            blend: POSE_BLEND,
            repeat: false,
        };
        Self {
            base_ticks: 120,
            chant_once: false,
            chant_loop_start: 0.,
            recovery_motion: None,
            opening: gesture(MotionRole::CastOpening, 0.),
            release: gesture(MotionRole::Cast, 1.),
            release_loop_start: 0.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_casting_keeps_release_zero_distinct_from_the_default() -> anyhow::Result<()> {
        let defaults: Casting = serde_json::from_str("{}")?;
        assert_eq!(serde_json::to_string(&defaults)?, "{}");
        let edited: Casting = serde_json::from_str(
            r#"{"release":{"clip":"cast","start":0.0},"opening":{"clip":"cast-opening","repeat":true}}"#,
        )?;
        assert_eq!(edited.release.start, 0.);
        assert_eq!(defaults.release.start, 1.);
        assert_eq!(edited.release.clip, defaults.release.clip);
        assert!(edited.opening.repeat);
        let document = serde_json::to_value(edited)?;
        crate::observe!("casting field names";
            document.as_object().unwrap().len() => 2;
            serde_json::from_value::<Casting>(document)?.release.start => 0.0;
            serde_json::from_str::<Casting>(r#"{"opening_clip":"cast-opening"}"#).is_err();
        );
        Ok(())
    }

    #[test]
    fn custom_casting_keeps_motion_ranges_rates_and_recovery_editable() -> anyhow::Result<()> {
        let text = r#"{"base_ticks":0,"recovery_motion":"slot-39","chant_once":true,"chant_loop_start":6.5,
            "opening":{"clip":"slot-55","start":3.0,"end":19.0,"rate":1.0,"blend":0},
            "release":{"clip":"slot-68","start":2.0,"end":18.0,"rate":2.0,"blend":0,"repeat":true},"release_loop_start":7.0}"#;
        let authored: Casting = serde_json::from_str(text)?;
        let restored: Casting = serde_json::from_slice(&serde_json::to_vec(&authored)?)?;
        assert_eq!(authored, restored);
        let clip = |clip, start, end, rate, repeat| ActionPose {
            clip,
            start,
            end: Some(end),
            rate,
            blend: 0,
            repeat,
        };
        assert_eq!(restored.opening, clip(55, 3., 19., 1., false));
        assert_eq!(restored.release, clip(68, 2., 18., 2., true));
        assert_eq!(restored.base_ticks, 0);
        assert_eq!(restored.recovery_motion, Some(39));
        Ok(())
    }
}
