//! Steam texture descriptors bind an archive resource to a checked DDS surface.
use crate::prelude::*;
use resonance_formats::texture::{MAX_DIMENSION, dds};
pub(crate) use resonance_formats::texture::{Pixels, lossless};

/// The currently supported single-image TOTEXB_D profile. Image dimensions are
/// checked against DDS instead of trusting either resource independently.
pub struct Descriptor {
    pub size: [u32; 2],
    pub payload: String,
}

impl Descriptor {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let dependencies = crate::package::dependencies(bytes)?;
        (word(bytes, 12)? == 200 && matches!(crate::pe::half(bytes, 16)?, 0x100 | 0x300))
            .require("unsupported Steam texture descriptor")?;
        (crate::pe::half(bytes, 22)? == 1 && word(bytes, 24)? == 0 && dependencies.len() == 1)
            .require("unsupported Steam texture image directory")?;
        let width = u32::from(crate::pe::half(bytes, 18)?);
        native!(height = u32::from(crate::pe::half(bytes, 20)?) =>
            (1..=MAX_DIMENSION).contains(&width) && (1..=MAX_DIMENSION).contains(&height),
            "invalid Steam texture descriptor dimensions");
        let payload = dependencies.into_iter().next().unwrap();
        // Field art also uses profile 0x100 with the same DDS dependency
        // layout. Keep the payload's authored levels, including a single
        // level, rather than assuming a full chain from the profile word.
        extension(&payload, "totexp_p").require("texture needs DDS payload")?;
        Ok(Self {
            size: [width, height],
            payload,
        })
    }

    pub fn decode(&self, source: &Source) -> Result<Vec<Pixels>> {
        Ok(dds::steam(&source.require(&self.payload)?, self.size)?.collect())
    }
}

/// UI and atlas crops only need the first image. The DDS reader still validates
/// every source range and the full decoded budget before returning any pixels.
pub fn base(source: &Source, name: &str) -> Result<Pixels> {
    let descriptor =
        Descriptor::read(&source.require(name)?).with_context(|| format!("Steam image {name}"))?;
    dds::steam(&source.require(&descriptor.payload)?, descriptor.size)?
        .next()
        .context("missing Steam base image")
}

#[cfg(test)]
mod tests;
