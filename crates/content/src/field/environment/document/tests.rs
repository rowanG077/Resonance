use super::*;
use serde_json::json;

fn defaults() -> EnvironmentDefaults {
    serde_json::from_value(json!({
        "snow": {
            "sprite":{"texture":"effects/field/textures/snow.ktx2","uv":[0,0,1,1]},
            "count":32,"horizontal_offsets":[-10,11],"spawn_height":80,
            "fall_speed_per_tick":[3,18],"size":12,
            "color":[240,240,255,112],"fog_color":[0,0,31,16],"fog_range":[100,10000]
        },
        "wind":{"first":[-0.8,0,-0.8],"step":[-0.03,0,-0.03],"count":32,
                "when":{"setting_nonzero":7}}
    }))
    .unwrap()
}

#[test]
fn atmosphere_defaults_require_opt_in_and_keep_local_overrides() -> Result<()> {
    let shared = defaults();
    assert!(EnvironmentDocument::default().resolve(&shared)?.is_empty());
    let source = json!({"particles":[{"kind":"snow"},{"kind":"snow","size":24.0}],
                      "wind":{"when":"always"}});
    let environment =
        serde_json::from_value::<EnvironmentDocument>(source.clone())?.resolve(&shared)?;
    assert!(matches!(
        environment.particles[0].emission,
        AmbientEmission::Snow { size: 12., .. }
    ));
    assert!(matches!(
        environment.particles[1].emission,
        AmbientEmission::Snow { size: 24., .. }
    ));
    assert!(
        environment
            .wind
            .as_ref()
            .unwrap()
            .gate
            .active(false, &BTreeMap::new(), |_| false)
    );
    assert_eq!(
        serde_json::to_value(EnvironmentDocument::from_environment(
            &environment,
            &shared
        )?)?,
        source
    );
    Ok(())
}

#[test]
fn atmosphere_rejects_unknown_properties_and_replaces_whole_nested_values() {
    for source in [
        json!({"particles":[{"kind":"snow","szie":4}]}),
        json!({"particles":[{"kind":"unknown"}]}),
        json!({"particles":[{"kind":"snow","sprite":{"texture":"new.ktx2"}}]}),
        json!({"particles":[{"kind":"snow","horizontal_offsets":[10,-10]}]}),
        json!({"wind":{"count":0}}),
        json!({"wind":{"amplitdue":3}}),
        json!({"particles":[{"kind":42}]}),
        json!({"particles":[{"kind":"snow","sprite":{"texture":"assets/snow.ktx2","uv":[0,0,1,1],"frmaes":[]}}]}),
        json!({"wind":{"when":{"setting_nonzero":8}}}),
    ] {
        assert!(
            serde_json::from_value::<EnvironmentDocument>(source.clone())
                .map_err(anyhow::Error::from)
                .and_then(|document| document.resolve(&defaults()))
                .is_err(),
            "{source}"
        );
    }
    let wind: EnvironmentDocument = serde_json::from_value(json!({"wind":{}})).unwrap();
    assert!(wind.resolve(&EnvironmentDefaults::default()).is_err());
    for invalid in [
        json!({"unknown": {}}),
        json!({"wind": {"counnt": 3}}),
        json!({"drifting": {"spawn_step": "fast"}}),
    ] {
        assert!(serde_json::from_value::<EnvironmentDefaults>(invalid).is_err());
    }
}

#[test]
fn atmosphere_uses_shared_mod_values_resolved_when_the_library_opens() -> Result<()> {
    use crate::library::{Descriptor, GAME, Library, VERSION};
    use std::fs;
    let base = tempfile::tempdir()?;
    let modification = tempfile::tempdir()?;
    crate::library::init_mod(modification.path())?;
    fs::write(
        base.path().join(crate::library::DESCRIPTOR),
        serde_json::to_vec(&Descriptor {
            version: VERSION,
            game: GAME.into(),
        })?,
    )?;
    fs::create_dir(base.path().join("fields"))?;
    fs::create_dir(modification.path().join("fields"))?;
    let mut settings = crate::field::settings::test_fixture();
    settings.environment = defaults();
    fs::write(
        base.path().join(crate::field::settings::PATH),
        serde_json::to_vec(&settings)?,
    )?;
    fs::copy(
        base.path().join(crate::field::settings::PATH),
        modification.path().join(crate::field::settings::PATH),
    )?;
    // Documents resolve at startup, so the edit opens the library again.
    let open = || Library::open_paths(base.path(), &[modification.path().to_owned()]);
    let scene = "fields/town/scene.jsonc";
    fs::create_dir_all(base.path().join("fields/town"))?;
    for wind in [json!({}), json!({"count":null})] {
        fs::write(
            base.path().join(scene),
            serde_json::to_vec(&json!({
                "parts": [], "settings": crate::field::settings::PATH, "environment": {"wind": wind}
            }))?,
        )?;
        let library = open()?;
        let local = &library
            .document::<crate::field::document::Scene>(scene)?
            .environment;
        assert_eq!(
            local
                .clone()
                .resolve(&settings.environment)?
                .wind
                .unwrap()
                .count,
            32
        );
    }
    let before = open()?
        .snapshot()
        .document::<crate::field::settings::Settings>(crate::field::settings::PATH)?
        .environment
        .clone();
    let mut changed = settings;
    changed.environment.snow.as_mut().unwrap().size = Some(18.);
    fs::write(
        modification.path().join(crate::field::settings::PATH),
        serde_json::to_vec(&changed)?,
    )?;
    let current = open()?
        .snapshot()
        .document::<crate::field::settings::Settings>(crate::field::settings::PATH)?
        .environment
        .clone();
    for (shared, size) in [(&before, 12.), (&current, 18.)] {
        let document: EnvironmentDocument =
            serde_json::from_value(json!({"particles":[{"kind":"snow"}]}))?;
        assert!(
            matches!(document.resolve(shared)?.particles[0].emission,AmbientEmission::Snow{size:actual,..} if actual==size)
        );
    }
    let patch = modification.path().join("fields/town/scene.patch.sym");
    fs::create_dir_all(patch.parent().unwrap())?;
    let edit = r#"script assets;
        use assets::FieldScene;
        pub fn patch(original: FieldScene) -> FieldScene {
            let mut scene = original;
            scene.environment.wind = Some(FieldScene::WindOverrides { count: Some(12) });
            return scene;
        }"#;
    fs::write(&patch, edit)?;
    let library = open()?;
    let local = &library
        .document::<crate::field::document::Scene>(scene)?
        .environment;
    let wind = local.clone().resolve(&current)?.wind.unwrap();
    assert_eq!(wind.count, 12);
    assert_eq!(wind.first, [-0.8, 0., -0.8]);
    fs::write(
        base.path().join(scene),
        serde_json::to_vec(&json!({
            "parts": [], "settings": crate::field::settings::PATH,
            "environment": {"wind": {"count": 5}}
        }))?,
    )?;
    fs::write(&patch, edit.replace("Some(12)", "None"))?;
    let library = open()?;
    let local = &library
        .document::<crate::field::document::Scene>(scene)?
        .environment;
    assert_eq!(local.clone().resolve(&current)?.wind.unwrap().count, 32);
    for invalid in [
        edit.replace("count:", "amplitdue:"),
        edit.replace("Some(12)", "Some(\"wrong\")"),
        edit.replace("Some(12)", "Some(0)"),
    ] {
        fs::write(&patch, invalid)?;
        assert!(open().is_err());
    }
    Ok(())
}
