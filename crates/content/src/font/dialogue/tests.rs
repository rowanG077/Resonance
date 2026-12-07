use super::*;
use crate::{
    check::{decoded, images, reject_changes, texture, wire},
    library::tests::expect_failure,
};
use serde_json::{Value, json};

fn document() -> Value {
    let image = |path: &str| json!({"image":path,"size":[32,16]});
    json!({
        "font":"fonts/dialogue/font.jsonc",
        "textures":(["symbols","shading","a","b","c","d","e","lines","white"].map(|role|image(&format!("ui/{role}.ktx2")))),
        "cursor":image("ui/cursor.ktx2"),
        "selection":{"mode":1,"color":[112,144,24,128],
            "row_offsets":[0,5,9,12,14,12,9,5,0], "bob_amplitude":4.0,"bob_step":0.125}
    })
}

#[test]
fn dialogue_roles_styles_and_coordinate_sizes_roundtrip() -> Result<()> {
    let mut source = document();
    for mode in 0u8..3 {
        source["selection"]["mode"] = mode.into();
        let art: DialogueArt = serde_json::from_value(source.clone())?;
        assert_eq!(art.selection.mode, mode);
        assert_eq!(art.textures[0].path, "ui/symbols.ktx2");
        assert_eq!(art.textures[1].path, "ui/shading.ktx2");
        assert_eq!(art.textures[6].path, "ui/e.ktx2");
        assert_eq!(art.textures[7].path, "ui/lines.ktx2");
        assert_eq!(art.textures[8].path, "ui/white.ktx2");
        assert_eq!(wire(&art)?, source);
    }
    source["layout"] = json!({
        "scale": [0.875, 0.8], "speaker_width": 0.7, "head_clearance": 2.0
    });
    let art: DialogueArt = decoded(source.clone())?;
    assert_eq!(wire(&art)?, source);
    reject_changes::<DialogueArt>(
        &source,
        [
            ("/layout/scale/0", json!(0)),
            ("/selection/mode", json!(3)),
            (
                "/textures/0",
                json!({"path":"ui/symbols.ktx2","width":32,"height":32}),
            ),
            ("/cursor", json!("../cursor.ktx2")),
            ("/version", json!(2)),
            ("/textures", json!([])),
        ],
    );
    Ok(())
}

#[test]
fn required_dialogue_images_preserve_document_coordinates_without_decoding_pixels() -> Result<()> {
    let art: DialogueArt = serde_json::from_value(document())?;
    let normal = texture(32, 16)?;
    let replacement = texture(64, 32)?;
    let original = wire(&art)?;
    // Layout uses only the header. The image loader owns payload decoding.
    art.prepare_images(|_| Ok(&normal[..80]))?;
    assert!(
        art.textures
            .iter()
            .all(|image| [image.width, image.height] == [32, 16])
    );
    art.prepare_images(images(
        &normal[..80],
        "ui/symbols.ktx2",
        Ok(&replacement[..80]),
    ))?;
    crate::observe!("dialogue textures and cursor";
        [art.textures[0].width, art.textures[0].height] => [32, 16];
        [art.cursor.width, art.cursor.height] => [32, 16];
        wire(&art)? => original, "replacing an image needs no JSON dimension edit";
    );
    let missing = images(&normal[..80], "ui/cursor.ktx2", Err("missing"));
    expect_failure(art.prepare_images(missing), &["ui/cursor.ktx2"]);
    assert!(art.prepare_images(|_| Ok(&normal[..40])).is_err());
    Ok(())
}
