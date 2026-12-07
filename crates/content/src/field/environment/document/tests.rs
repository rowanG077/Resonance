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
    crate::observe!("environment defaults and serialization";
        matches!(environment.particles[0].emission, AmbientEmission::Snow { size: 12., .. });
        matches!(environment.particles[1].emission, AmbientEmission::Snow { size: 24., .. });
        environment.wind.as_ref().unwrap().gate.active(false, &BTreeMap::new(), |_| false);
        serde_json::to_value(EnvironmentDocument::from_environment(&environment, &shared)?)? => source;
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
        crate::check::unreadable::<EnvironmentDefaults>(&invalid);
    }
}

#[test]
fn atmosphere_uses_shared_mod_values_resolved_when_the_library_opens() -> Result<()> {
    use crate::{
        field::{
            document::Scene,
            settings::{PATH, Settings},
        },
        library::tests::Fixture,
    };
    let f = Fixture::new();
    let mods = f.packages(["weather"])?;
    let mut settings = crate::field::settings::test_fixture();
    settings.environment = defaults();
    for layer in ["base", "weather"] {
        f.publish(layer, PATH, &settings);
    }
    // Documents resolve at startup, so the edit opens the library again.
    let scene = "fields/town/scene.jsonc";
    let write = |wind| {
        f.base(
            scene,
            json!({"parts":[],"settings":PATH,"environment":{"wind":wind}}),
        )
    };
    let open = || f.open_packages(&mods);
    let wind = |shared: &EnvironmentDefaults| -> Result<_> {
        let local = open()?.document::<Scene>(scene)?.environment.clone();
        Ok(local.resolve(shared)?.wind.unwrap())
    };
    for local in [json!({}), json!({"count":null})] {
        write(local);
        assert_eq!(wind(&settings.environment)?.count, 32);
    }
    let read = || -> Result<_> {
        Ok(open()?
            .snapshot()
            .document::<Settings>(PATH)?
            .environment
            .clone())
    };
    let before = read()?;
    settings.environment.snow.as_mut().unwrap().size = Some(18.);
    f.publish("weather", PATH, settings);
    let current = read()?;
    for (shared, size) in [(&before, 12.), (&current, 18.)] {
        let document: EnvironmentDocument =
            serde_json::from_value(json!({"particles":[{"kind":"snow"}]}))?;
        assert!(
            matches!(document.resolve(shared)?.particles[0].emission,AmbientEmission::Snow{size:actual,..} if actual==size)
        );
    }
    let patch = |edit: &str| f.change("weather", "fields/town/scene.patch.sym", "FieldScene", edit);
    let edit = "value.environment.wind = Some(FieldScene::WindOverrides { count: Some(12) });";
    patch(edit);
    let edited = wind(&current)?;
    assert_eq!(edited.count, 12);
    assert_eq!(edited.first, [-0.8, 0., -0.8]);
    write(json!({"count":5}));
    patch(&edit.replace("Some(12)", "None"));
    assert_eq!(wind(&current)?.count, 32);
    for invalid in [
        edit.replace("count:", "amplitdue:"),
        edit.replace("Some(12)", "Some(\"wrong\")"),
        edit.replace("Some(12)", "Some(0)"),
    ] {
        patch(&invalid);
        assert!(open().is_err());
    }
    Ok(())
}
