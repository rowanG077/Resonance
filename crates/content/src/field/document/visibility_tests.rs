use super::*;
use crate::library::{
    Snapshot,
    tests::{Fixture, expect_failure},
};
use serde_json::json;
const ACTORS: &str = "fields/fixture/actors.jsonc";

fn mesh(names: [&str; 3]) -> Result<Vec<u8>> {
    // Reversed GLB node order demonstrates that these are gameplay joint IDs,
    // not accidental positions in the editor's node array.
    crate::check::geometry(json!([
        {"name":names[2],"extras":{"resonance_bone":2}},
        {"name":names[1],"extras":{"resonance_bone":1}},
        {"name":names[0],"extras":{"resonance_bone":0},"children":[0,1]}
    ]))
}
fn assemble(snapshot: &mut Snapshot) -> Result<Vec<ActorAssets>> {
    let actors: Actors = snapshot.json(ACTORS, 4096)?;
    let namespace = snapshot.library().clone();
    Ok(actors.assemble(&namespace, snapshot, None)?.0)
}
fn selections(actors: &[ActorAssets]) -> Vec<Vec<u16>> {
    actors.iter().map(|a| a.hidden_nodes.clone()).collect()
}

#[test]
fn field_visibility_uses_named_defaults_overrides_and_current_glb_joints() -> Result<()> {
    let files = Fixture::new();
    let mods = files.packages(["joint edit"])?;
    for name in ["hero", "alternate", "shown", "coat"] {
        files.base(
            &format!("models/field/{name}/model.jsonc"),
            json!({
                "parts":[{"mesh":"body.glb"}],"hidden_geometry":["hat"]
            }),
        );
    }
    files.write("base/body.glb", mesh(["root", "hat", "coat"])?);
    let actors = json!({"models":["models/field/hero","models/field/alternate",
        {"model":"models/field/shown","hidden_geometry":[]},
        {"model":"models/field/coat","hidden_geometry":["coat"]}
    ]});
    files.base(ACTORS, &actors);
    let mut retained = files.snapshot(&[])?;
    let original = [vec![1], vec![1], vec![], vec![2]];
    let reordered = [vec![2], vec![2], vec![], vec![1]];
    assert_eq!(selections(&assemble(&mut retained)?), original);

    files.write("joint edit/body.glb", mesh(["root", "coat", "hat"])?);
    files.publish("joint edit", ACTORS, &actors);
    let modified = files.open(&["joint edit"])?;
    assert_eq!(selections(&assemble(&mut modified.snapshot())?), reordered);
    assert_eq!(selections(&assemble(&mut retained)?), original);

    files.write("joint edit/body.glb", mesh(["root", "cloak", "hat"])?);
    expect_failure(
        assemble(&mut modified.snapshot()),
        &["unknown hidden geometry joint coat"],
    );
    let mut renamed = actors;
    renamed["models"][3]["hidden_geometry"] = json!(["cloak"]);
    files.publish("joint edit", ACTORS, &renamed);
    assert_eq!(
        selections(&assemble(&mut files.open_packages(&mods)?.snapshot())?),
        reordered
    );
    Ok(())
}

#[test]
fn visibility_rejects_unknown_and_ambiguous_names_without_retaining_numeric_format() -> Result<()> {
    let mut model: Model =
        serde_json::from_value(json!({"parts":[{"mesh":"body.glb"}],"hidden_geometry":["hat"]}))?;
    model.parts[0].prepare_bones(&mesh(["root", "coat", "hat"])?)?;
    assert_eq!(model.hidden_nodes(&model.hidden_geometry)?, [2]);
    assert!(model.hidden_nodes(&["missing".into()]).is_err());
    model.parts[0].prepare_bones(&mesh(["root", "hat", "hat"])?)?;
    crate::observe!("hidden joints on an ambiguous skeleton";
        model.hidden_nodes(&model.hidden_geometry).unwrap_err().to_string().contains("ambiguous");
        model.hidden_nodes(&[]).unwrap().is_empty();
    );
    crate::check::reject_changes::<Model>(
        &json!({"parts":[{"mesh":"body.glb"}]}),
        [
            ("/hidden_nodes", json!([2])),
            ("/hidden_geometry", json!([2])),
        ],
    );
    crate::check::reject_changes::<Actor>(
        &json!({"resource":1,"model":"model.json"}),
        [("/hidden_nodes", json!([]))],
    );
    Ok(())
}
