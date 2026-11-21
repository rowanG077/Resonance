//! Ordered, editable startup logos. Timing uses presentation updates.
use anyhow::{Result, ensure};

#[symphonia_script::asset(Default, PartialEq)]
#[serde(transparent)]
pub struct Sequence(pub Vec<Logo>);

#[symphonia_script::asset(sparse(background), omit_none, strict, PartialEq)]
pub struct Logo {
    #[asset_schema(as = "crate::media::links::ImageFile")]
    pub image: String,
    pub size: [u32; 2],
    /// Start fading out at this update, measured from this logo's entry.
    pub fade_out_at: u32,
    #[initial(64)]
    pub fade_ticks: u32,
    pub skip_after: Option<u32>,
    pub background: [u8; 3],
}

impl Sequence {
    /// Validate authoring and return the duration without skips.
    pub fn duration(&self) -> Result<u32> {
        let mut total = 0u32;
        for logo in &self.0 {
            crate::library::validate_path(&logo.image)?;
            ensure!(
                logo.size.iter().all(|v| (1..=4096).contains(v)),
                "invalid startup logo size"
            );
            ensure!(
                logo.fade_ticks > 0 && logo.fade_out_at > logo.fade_ticks,
                "startup fade_out_at must follow a positive fade_ticks interval"
            );
            if let Some(skip) = logo.skip_after {
                ensure!(
                    skip > logo.fade_ticks && skip <= logo.fade_out_at,
                    "startup skip_after must follow fade-in and precede fade-out"
                );
            }
            total = total
                .checked_add(logo.fade_out_at)
                .and_then(|value| value.checked_add(logo.fade_ticks))
                .ok_or_else(|| anyhow::anyhow!("startup sequence duration exceeds its clock"))?;
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests;
