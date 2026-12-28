use super::*;
use crate::library::{Library, Mod, Snapshot};
use serde_json::json;
use std::fs;

fn mesh(names: [&str; 3]) -> Result<Vec<u8>> {
    // Reversed GLB node order demonstrates that these are gameplay joint IDs,
    // not accidental positions in the editor's node array.
    resonance_asset_writer::gltf::pack_glb(
        &json!({
            "asset":{"version":"2.0"}, "nodes":[
                {"name":names[2],"extras":{"resonance_bone":2}},
                {"name":names[1],"extras":{"resonance_bone":1}},
                {"name":names[0],"extras":{"resonance_bone":0},"children":[0,1]}
            ]
        }),
        &[],
    )
}
fn assemble(snapshot: &mut Snapshot) -> Result<Vec<ActorAssets>> {
    let actors: Actors = snapshot.json("fields/fixture/actors.jsonc", 4096)?;
    let namespace = snapshot.library().clone();
    Ok(actors.assemble(&namespace, snapshot, None)?.0)
}
fn selections(actors: &[ActorAssets]) -> Vec<Vec<u16>> {
    actors.iter().map(|a| a.hidden_nodes.clone()).collect()
}

#[test]
fn field_visibility_uses_named_defaults_overrides_and_current_glb_joints() -> Result<()> {
    let base = tempfile::tempdir()?;
    let modifications = tempfile::tempdir()?;
    crate::library::init_mod(modifications.path())?;
    fs::write(
        base.path().join(crate::library::DESCRIPTOR),
        serde_json::to_vec(&json!({
            "game":crate::library::GAME,"version":crate::library::VERSION
        }))?,
    )?;
    for name in ["hero", "alternate", "shown", "coat"] {
        let owner = base.path().join(format!("models/field/{name}"));
        fs::create_dir_all(&owner)?;
        fs::write(
            owner.join("model.jsonc"),
            serde_json::to_vec(&json!({
                "parts":[{"mesh":"body.glb"}],"hidden_geometry":["hat"]
            }))?,
        )?;
    }
    fs::write(base.path().join("body.glb"), mesh(["root", "hat", "coat"])?)?;
    let actors = json!({"models":["models/field/hero","models/field/alternate",
        {"model":"models/field/shown","hidden_geometry":[]},
        {"model":"models/field/coat","hidden_geometry":["coat"]}
    ]});
    fs::create_dir_all(base.path().join("fields/fixture"))?;
    fs::write(
        base.path().join("fields/fixture/actors.jsonc"),
        serde_json::to_vec(&actors)?,
    )?;
    let library = Library::open(base.path(), &[])?;
    let mut retained = library.snapshot();
    assert_eq!(
        selections(&assemble(&mut retained)?),
        [vec![1], vec![1], vec![], vec![2]]
    );

    fs::write(
        modifications.path().join("body.glb"),
        mesh(["root", "coat", "hat"])?,
    )?;
    fs::create_dir_all(modifications.path().join("fields/fixture"))?;
    fs::copy(
        base.path().join("fields/fixture/actors.jsonc"),
        modifications.path().join("fields/fixture/actors.jsonc"),
    )?;
    let modified = Library::open(
        base.path(),
        &[Mod {
            name: "joint edit".into(),
            root: modifications.path().into(),
        }],
    )?;
    assert_eq!(
        selections(&assemble(&mut modified.snapshot())?),
        [vec![2], vec![2], vec![], vec![1]]
    );
    assert_eq!(
        selections(&assemble(&mut retained)?),
        [vec![1], vec![1], vec![], vec![2]]
    );

    fs::write(
        modifications.path().join("body.glb"),
        mesh(["root", "cloak", "hat"])?,
    )?;
    assert!(
        format!("{:#}", assemble(&mut modified.snapshot()).unwrap_err())
            .contains("unknown hidden geometry joint coat")
    );
    let mut renamed = actors;
    renamed["models"][3]["hidden_geometry"] = json!(["cloak"]);
    fs::write(
        modifications.path().join("fields/fixture/actors.jsonc"),
        serde_json::to_vec(&renamed)?,
    )?;
    let renamed_library = Library::open_paths(base.path(), &[modifications.path().to_owned()])?;
    assert_eq!(
        selections(&assemble(&mut renamed_library.snapshot())?),
        [vec![2], vec![2], vec![], vec![1]]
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
    assert!(
        model
            .hidden_nodes(&model.hidden_geometry)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
    assert!(model.hidden_nodes(&[]).unwrap().is_empty());
    for invalid in [
        json!({"parts":[{"mesh":"body.glb"}],"hidden_nodes":[2]}),
        json!({"parts":[{"mesh":"body.glb"}],"hidden_geometry":[2]}),
    ] {
        assert!(serde_json::from_value::<Model>(invalid).is_err());
    }
    assert!(
        serde_json::from_value::<Actor>(
            json!({"resource":1,"model":"model.json","hidden_nodes":[]})
        )
        .is_err()
    );
    Ok(())
}
