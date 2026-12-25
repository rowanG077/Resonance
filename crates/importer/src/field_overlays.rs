use resonance_content::{effect::OverlayArt, physical_scene::TextureImage};

/// An overlay's coordinate space stays independent of its stored image size.
pub fn image(path: impl Into<String>, size: [u32; 2]) -> TextureImage {
    TextureImage {
        sampler: OverlayArt::default_sampler(),
        images: vec![path.into()],
        size: Some(size),
    }
}
