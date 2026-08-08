//! Native title artwork on the 640 × 480 UI canvas.
use crate::{output, package::Package, source::Source, ui_images};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    font::UiTexture,
    startup::{
        self, Artwork, Choice,
        boot::{Logo, Sequence},
    },
};
use resonance_importer::authoring::{read_json, source_key};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::{FieldId, MusicId};

const TITLE: [&str; 16] = [
    "continue-alternate",
    "continue-alternate-selected",
    "logo",
    "copyright",
    "new-game-highlighted",
    "new-game",
    "continue-highlighted",
    "continue",
    "customize-highlighted",
    "customize",
    "exit-game-highlighted",
    "exit-game",
    "sound-test-highlighted",
    "sound-test",
    "tower-background",
    "lloyd-in-a-field",
];

fn title_images(
    source: &Source,
    output: &Path,
    localized: bool,
) -> Result<BTreeMap<&'static str, UiTexture>> {
    let bytes = source.require("TITLE.PAC")?;
    let package = Package::parse(&bytes)?;
    ensure!(
        package.len() == TITLE.len(),
        "unexpected title image directory"
    );
    let mut images = BTreeMap::new();
    for (index, name) in TITLE.into_iter().enumerate() {
        let image = package.reference(index)?.context("missing title image")?;
        if localized && !source.has_localized(image) {
            continue;
        }
        let path = format!("ui/title/{name}.ktx2");
        let texture = ui_images::cook(source, output, image, &path, localized || index != 15)?;
        images.insert(name, texture);
    }
    Ok(images)
}

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let mut title: startup::Definition = read_json(english, startup::PATH)?;
    let images = title_images(source, stage, true)?;
    for art in &mut title.artwork {
        for slot in std::iter::once(&mut art.image).chain(&mut art.selected_image) {
            if let Some(texture) = images.values().find(|image| image.path == slot.path) {
                *slot = texture.clone();
            }
        }
    }
    title.validate()?;
    output::json(&stage.join(startup::PATH), &title)
}

pub(crate) fn cook(source: &Source, output: &Path) -> Result<()> {
    let images = title_images(source, output, false)?;
    let mut logos = Vec::new();
    for (name, path, timing) in [
        ("BOOT_PIC000.TOTEXB_D", "controller-notice", None),
        (
            "BOOT_PIC001.TOTEXB_D",
            "bandai-namco",
            Some((240, Some(120))),
        ),
        ("BOOT_PIC002.TOTEXB_D", "namco", Some((180, None))),
        ("CRIWARE_LOGO.TOTEXB_D", "criware", Some((120, None))),
    ] {
        let image = ui_images::cook(source, output, name, &format!("ui/boot/{path}.ktx2"), true)?;
        if let Some((fade_out_at, skip_after)) = timing {
            logos.push(Logo {
                image: image.path,
                size: [image.width, image.height],
                fade_out_at,
                skip_after,
                fade_ticks: 64,
                background: [255; 3],
            });
        }
    }
    let boot = Sequence(logos);
    boot.duration()?;
    output::json(&output.join(startup::BOOT), &boot)?;
    let artwork = |name: &str, choice: Option<Choice>, top| Artwork {
        image: images[name].clone(),
        selected_image: choice.map(|_| images[format!("{name}-highlighted").as_str()].clone()),
        choice,
        top,
    };
    let title = startup::Definition {
        day_field: source_key(FieldId::TitleDay)?,
        night_field: source_key(FieldId::TitleNight)?,
        artwork: vec![
            artwork("logo", None, 24.),
            artwork("copyright", None, 417.),
            artwork("new-game", Some(Choice::NewGame), 295.),
            artwork("continue", Some(Choice::Continue), 324.),
            artwork("customize", Some(Choice::Customize), 353.),
        ],
        music: source_key(MusicId::TalesOfSymphonia)?,
        cues: "audio/menu.jsonc".into(),
        // The title starts with selector 13 and alternates with zero on replays.
        alternate_opening: Some(13),
    };
    title.validate()?;
    output::json(&output.join(startup::PATH), &title)
}
