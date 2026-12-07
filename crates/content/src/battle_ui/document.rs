//! Battle controls reference an ordinary named font and owned artwork.
use super::*;
use crate::{
    diagnostics::Diagnostics,
    library::Snapshot,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use anyhow::Context;
use std::sync::Arc;

pub const PATH: &str = "ui/battle/battle.jsonc";
pub const FONT: &str = "fonts/battle/font.jsonc";

pub fn read(
    read: &mut impl FnMut(&str) -> Result<Arc<[u8]>>,
    diagnostics: &Diagnostics,
) -> Result<Art> {
    let bytes = read(PATH)?;
    ensure!(bytes.len() <= JSON_LIMIT, "battle UI exceeds size limit");
    let definition =
        Art::<String>::decode_fields(&bytes, diagnostics).with_context(|| PATH.to_owned())?;
    let mut art: Art = definition.try_map(|path| {
        crate::library::validate_path(&path)?;
        let bytes = read(&path)?;
        ensure!(bytes.len() <= JSON_LIMIT, "battle font exceeds size limit");
        serde_json::from_slice(&bytes).with_context(|| path)
    })?;
    let mut seen = std::collections::BTreeSet::new();
    for image in art.required_images() {
        if seen.insert(&image.path) {
            crate::ui_art::prepare_image(image, &mut *read)?;
        }
    }
    for portrait in &mut art.portraits {
        if let Some(image) = portrait
            && diagnostics
                .attempt(
                    "battle portrait image",
                    (|| {
                        crate::ui_art::prepare_image(image, &mut *read)?;
                        validate_portrait(image)
                    })(),
                )?
                .is_none()
        {
            *portrait = None;
        }
    }
    art.validate_layout().with_context(|| PATH.to_owned())?;
    Ok(art)
}

/// A form overrides the wearer in the encounter's private HUD only.
pub fn capture_portrait(snapshot: &mut Snapshot, image: &UiTexture) -> Result<()> {
    validate_portrait(image)?;
    crate::ui_art::prepare_image(image, |path| snapshot.read(path, ASSET_LIMIT))
}

pub fn capture_notice_portrait(
    snapshot: &mut Snapshot,
    image: &UiTexture,
    index: usize,
) -> Result<HudImage> {
    requirements!("invalid notice portrait" => (image.width, image.height) == (40, 32));
    crate::ui_art::prepare_image(image, |path| snapshot.read(path, ASSET_LIMIT))?;
    let [x, y, width, _] = HudRegions::notice_face(index);
    Ok(HudImage {
        texture: image.clone(),
        offset: [((40 - width) / 2) as i16 - x as i16, -(y as i16)],
    })
}

pub fn capture(
    snapshot: &mut Snapshot,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Art> {
    let result = read(
        &mut |path| {
            ensure!(!cancelled(), "battle UI preparation cancelled");
            snapshot.read(path, ASSET_LIMIT)
        },
        diagnostics,
    );
    // Optional portraits must never swallow cancellation.
    ensure!(!cancelled(), "battle UI preparation cancelled");
    let art = result?;
    snapshot.read(&art.font.texture, ASSET_LIMIT)?;
    ensure!(!cancelled(), "battle UI preparation cancelled");
    Ok(art)
}
