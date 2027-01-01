//! Battle controls reference an ordinary named font and owned artwork.
use super::*;

pub const PATH: &str = "ui/battle/battle.jsonc";
pub const FONT: &str = "fonts/battle/font.jsonc";

pub fn read(
    read: &mut impl FnMut(&str) -> Result<Arc<[u8]>>,
    diagnostics: &Diagnostics,
) -> Result<Art> {
    let bytes = read(PATH)?;
    (bytes.len() <= JSON_LIMIT).require("battle UI exceeds size limit")?;
    let definition =
        Art::<String>::decode_fields(&bytes, diagnostics).with_context(|| PATH.to_owned())?;
    let mut art: Art = definition.try_map(|path| {
        crate::library::validate_path(&path)?;
        let bytes = read(&path)?;
        (bytes.len() <= JSON_LIMIT).require("battle font exceeds size limit")?;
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
    ((image.width, image.height) == (40, 32)).require("invalid notice portrait")?;
    crate::ui_art::prepare_image(image, |path| snapshot.read(path, ASSET_LIMIT))?;
    let [x, y, width, _] = HudRegions::notice_face(index);
    Ok(HudImage {
        texture: image.clone(),
        offset: [((40 - width) / 2) as i16 - x as i16, -(y as i16)],
    })
}

pub fn capture(snapshot: &mut Snapshot) -> Result<Art> {
    let policy = snapshot.diagnostics.clone();
    let result = read(&mut |path| snapshot.read(path, ASSET_LIMIT), &policy);
    // Optional portraits must never swallow cancellation.
    snapshot.check()?;
    let art = result?;
    snapshot.read(&art.font.texture, ASSET_LIMIT)?;
    snapshot.check()?;
    Ok(art)
}
