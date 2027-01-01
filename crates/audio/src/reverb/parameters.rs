//! Named authoring values for the two effect buses. DSP keeps arrays.

#[symphonia_script::asset(strict, array, Copy, PartialEq)]
pub struct Parameters {
    pub coloration: f32,
    pub mix: f32,
    pub decay_seconds: f32,
    pub damping: f32,
    pub predelay_seconds: f32,
}
impl Parameters {
    pub fn validate(self) -> anyhow::Result<Self> {
        anyhow::ensure!(super::valid(self.into()), "invalid reverb parameter");
        Ok(self)
    }
}

#[symphonia_script::asset(strict, array, Copy, PartialEq)]
pub struct Buses<T> {
    pub auxiliary_a: T,
    pub auxiliary_b: T,
}

/// Named environments for authored cues and places. Convert only at the DSP boundary.
pub type Presets = Buses<Parameters>;
impl From<[[f32; 5]; 2]> for Presets {
    fn from(pair: [[f32; 5]; 2]) -> Self {
        pair.map(Parameters::from).into()
    }
}
impl From<Presets> for [[f32; 5]; 2] {
    fn from(pair: Presets) -> Self {
        <[Parameters; 2]>::from(pair).map(Into::into)
    }
}
