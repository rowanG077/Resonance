//! KTX2 files carry their dimensions, color space and mip levels together.
use anyhow::Result;
use bevy::{
    asset::{
        AssetLoader, ErasedAssetLoader, LoadContext,
        io::{AssetReader, AssetReaderError, ErasedAssetReader, PathStream, Reader, VecReader},
    },
    image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoaderSettings, ImageType},
    prelude::*,
};
use resonance_content::Required;
use std::{path::Path, sync::LazyLock};
#[cfg(test)]
mod tests;

pub(super) struct TexturePlugin;
impl Plugin for TexturePlugin {
    fn build(&self, app: &mut App) {
        app.preregister_asset_loader::<Loader>(&[]);
    }

    fn finish(&self, app: &mut App) {
        let formats = app
            .world()
            .get_resource::<CompressedImageFormatSupport>()
            .map_or(CompressedImageFormats::NONE, |supported| supported.0);
        app.register_asset_loader(Loader(formats));
    }
}

/// The library and model-preview sources select this loader for their KTX2s.
/// Embedded renderer lookup tables use Bevy's own image loader.
#[derive(TypePath)]
pub(super) struct Loader(pub CompressedImageFormats);
impl AssetLoader for Loader {
    type Asset = Image;
    type Settings = ImageLoaderSettings;
    type Error = anyhow::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &Self::Settings,
        context: &mut LoadContext<'_>,
    ) -> Result<Image> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        decode(
            &context.path().path().to_string_lossy(),
            settings,
            self.0,
            bytes,
        )
    }
}

pub(super) struct Textures {
    pub reader: Box<dyn ErasedAssetReader>,
}
impl AssetReader for Textures {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.reader.read(path).await
    }
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        if is_texture(&path.to_string_lossy()) {
            static META: LazyLock<Vec<u8>> = LazyLock::new(|| {
                Loader(CompressedImageFormats::NONE)
                    .default_meta()
                    .serialize()
            });
            return Ok(Box::new(VecReader::new(META.clone())) as Box<dyn Reader>);
        }
        self.reader.read_meta(path).await
    }
    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        self.reader.read_directory(path).await
    }
    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        self.reader.is_directory(path).await
    }
}

#[cfg(test)]
pub(super) fn decoded_files(app: &mut App, root: impl AsRef<Path>) {
    use bevy::asset::io::{AssetSource, AssetSourceBuilder, AssetSourceId};
    let root = root.as_ref().to_string_lossy().into_owned();
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(move || {
            Box::new(Textures {
                reader: AssetSource::get_default_reader(root.clone())(),
            })
        }),
    );
}

/// Keep independent handles when two members currently share one image.
/// A literal path prevents Bevy from treating '#' as a subasset label.
pub(super) fn model_path(name: &str) -> bevy::asset::AssetPath<'static> {
    std::path::PathBuf::from(name).into()
}

// Named images can be whole textures or sheets. Renderers handle page UVs.
fn is_texture(path: &str) -> bool {
    path.ends_with(".ktx2") || path.contains('#')
}

pub(super) fn decode(
    path: &str,
    settings: &ImageLoaderSettings,
    formats: CompressedImageFormats,
    bytes: Vec<u8>,
) -> Result<Image> {
    use resonance_formats::{gpu, ktx2::Format};
    is_texture(path).require_with(|| format!("textures must use KTX2: {path}"))?;
    let format = gpu::upload_format(&bytes, formats.contains(CompressedImageFormats::BC))?;
    let srgb = matches!(format, Format::BC7_SRGB_BLOCK | Format::R8G8B8A8_SRGB);
    let bytes = if matches!(format, Format::R8G8B8A8_UNORM | Format::R8G8B8A8_SRGB)
        && gpu::is_native_compressed(&bytes)?
    {
        gpu::rgba8(&bytes)?
    } else {
        bytes
    };
    Ok(Image::from_buffer(
        &bytes,
        ImageType::Extension("ktx2"),
        formats,
        srgb,
        settings.sampler.clone(),
        settings.asset_usage,
    )?)
}
