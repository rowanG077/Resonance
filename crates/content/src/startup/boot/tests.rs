use super::*;
use crate::{
    library::Snapshot,
    startup::{
        self,
        tests::{namespace, title},
    },
};
use serde_json::json;
use std::fs;

#[test]
fn startup_defaults_and_invalid_intervals_are_explicit() -> Result<()> {
    let value = json!([{"image":"logo.ktx2","size":[7,5],"fade_out_at":180}]);
    let sequence: Sequence = serde_json::from_value(value.clone())?;
    assert_eq!(sequence.duration()?, 244);
    assert_eq!(serde_json::to_value(&sequence)?, value);
    assert_eq!(Sequence::default().duration()?, 0);
    for changed in [
        json!([{"image":"../escape.ktx2","size":[7,5],"fade_out_at":180}]),
        json!([{"image":"logo.ktx2","size":[7,5],"fade_out_at":180,"fade_ticks":0}]),
        json!([{"image":"logo.ktx2","size":[7,5],"fade_out_at":64}]),
        json!([{"image":"logo.ktx2","size":[7,5],"fade_out_at":180,"skip_after":64}]),
        json!([{"image":"logo.ktx2","size":[7,5],"fade_out_at":180,"skip_after":181}]),
        json!([{"image":"logo.ktx2","size":[7,5],"fade_out_at":4294967295u32}]),
    ] {
        assert!(
            serde_json::from_value::<Sequence>(changed)?
                .duration()
                .is_err()
        );
    }
    crate::check::unreadable::<Sequence>(&json!({"version":1,"textures":[]}));
    crate::check::unreadable::<Sequence>(&json!([
        {"image":"logo.ktx2","size":[7,5],"fade_out_at":180,"width":640}]));
    Ok(())
}

#[test]
fn startup_capture_follows_mod_order_and_can_remove_all_logos() -> Result<()> {
    let f = namespace();
    let definition: startup::Definition = serde_json::from_value(title(json!([])))?;
    crate::check::install! { f, "base";
        startup::PATH => value(definition);
        startup::BOOT => json [
            {"image":"first.ktx2","size":[7,5],"fade_out_at":180},
            {"image":"second.ktx2","size":[7,5],"fade_out_at":120}
        ];
        "first.ktx2" => bytes(b"first");
        "second.ktx2" => bytes(b"second");
    }
    let capture = |snapshot: &mut Snapshot| -> Result<_> {
        Ok(startup::capture(snapshot, true, &|| false)?.1.unwrap())
    };
    let library = f.open(&[])?;
    let mut retained = library.snapshot();
    assert_eq!(capture(&mut retained)?.duration()?, 428);

    f.publish(
        "logos",
        startup::BOOT,
        json!([{
            "image":"second.ktx2","size":[7,5],"fade_out_at":20,
            "fade_ticks":4,"skip_after":10,"background":[255,255,255]
        }]),
    );
    let modified = f.open(&["logos"])?;
    let changed = capture(&mut modified.snapshot())?;
    assert_eq!(changed.duration()?, 24);
    assert_eq!(changed.0[0].image, "second.ktx2");
    assert_eq!(changed.0[0].background, [255; 3]);
    fs::remove_file(f.path("base/first.ktx2"))?;
    retained.verify("first.ktx2", 1024, "first")?;
    assert!(startup::capture(&mut library.snapshot(), true, &|| false).is_err());
    f.publish("logos", startup::BOOT, json!([]));
    assert_eq!(capture(&mut modified.snapshot())?.duration()?, 24);
    assert_eq!(capture(&mut f.snapshot(&["logos"])?)?.duration()?, 0);
    fs::remove_file(f.path("base").join(startup::BOOT))?;
    let (_, skipped) = startup::capture(&mut library.snapshot(), false, &|| false)?;
    assert!(skipped.is_none());
    Ok(())
}
