//! An omitted shadow uses the ordinary footprint; null disables it.

#[symphonia_script::asset(overrides, strict, Copy, PartialEq)]
pub struct Shadow {
    pub scale: f32,
    pub color: [u8; 4],
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            scale: 1.,
            color: [16, 16, 16, 176],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle_profile::Profile;

    #[test]
    fn omitted_shadow_null_and_custom_color_remain_distinct() -> anyhow::Result<()> {
        let mut document =
            serde_json::to_value(crate::battle_enemy::rules::tests::fixture()?.profile)?;
        assert!(
            serde_json::from_value::<Profile>(document.clone())?
                .shadow
                .is_none()
        );
        document.as_object_mut().unwrap().remove("shadow");
        let ordinary: Profile = serde_json::from_value(document.clone())?;
        assert_eq!(ordinary.shadow, Some(Shadow::default()));
        assert!(serde_json::to_value(ordinary)?.get("shadow").is_none());
        document["shadow"] = serde_json::json!({"color":[64,0,64,160],"scale":1.5});
        let edited: Profile = serde_json::from_value(document)?;
        assert_eq!(
            edited.shadow,
            Some(Shadow {
                color: [64, 0, 64, 160],
                scale: 1.5
            })
        );
        Ok(())
    }
}
