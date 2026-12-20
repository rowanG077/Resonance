use super::*;
use crate::observe;
use crate::{
    Required,
    battle_scene::document as scenes,
    diagnostics::Diagnostics,
    library::{
        Library,
        tests::{Fixture, installed_root},
    },
};
use anyhow::Result;
use serde_json::json;

#[test]
fn visual_authoring_named_blends_atlases_and_image_mods_preserve_prepared_choices() -> Result<()> {
    let mut declaration: declaration::Declaration =
        serde_json::from_str(include_str!("../../tests/fixtures/material-particle.json"))?;
    use ParticleBlend::*;
    for (mode, name) in [
        (Alpha, "alpha"),
        (Additive, "additive"),
        (Subtractive, "subtractive"),
    ] {
        if let declaration::Declaration::Particle { visual, .. } = &mut declaration {
            visual.blend = mode;
        }
        let mut stored = serde_json::to_value(&declaration)?;
        stored["visual"]["blend"] = name.into();
        let prepared: declaration::Declaration = serde_json::from_value(stored.clone())?;
        assert_eq!(prepared.particle_visual()?.blend, mode);
        stored["visual"]["blend"] = (mode as u8).into();
        crate::check::unreadable::<declaration::Declaration>(&stored);
    }
    let files = Fixture::new();
    let bank_path = "battle/enemies/example/effects.jsonc";
    let sheet = "_packed/atlas.ktx2";
    let replacement = "media/example/sprites/glint.ktx2";
    let bank = json!({"templates":{"stun-bird":declaration},"artwork":{"textures":{"scene":[{
        "images":[{"image":"example/sprites#glint","size":[2,1]},
                  {"image":"example/sprites#spark","size":[2,1]}],
        "palette_sets":[[0,null],0,1]
    }]}}});
    crate::check::install! { files;
        "base" {
            bank_path => value(&bank);
            "sprites.collection.jsonc" => json {
                "example/sprites#glint": {"source":sheet, "region":[0,0,2,1]},
                "example/sprites#spark": {"source":sheet, "region":[2,0,2,1]}
            };
            sheet => bytes(resonance_formats::ktx2::encode_rgba8(4, 1, &[255; 16])?);
        }
        "atlas resize" {
            replacement => bytes(resonance_formats::ktx2::encode_rgba8(4, 2, &[255; 32])?);
        }
    }
    let diagnostics = Diagnostics::new(true);
    let capture = |snapshot: &mut _| document::capture(snapshot, bank_path);
    let mut retained = files.open(&[])?.prepare(diagnostics.clone(), &|| false);
    let before = capture(&mut retained)?;
    let mut snapshot = files
        .open(&["atlas resize"])?
        .prepare(diagnostics.clone(), &|| false);
    let after = capture(&mut snapshot)?;
    let texture = |bank: &SourceBank| bank.art.as_ref().unwrap().textures[&6][0].clone();
    let a = texture(&before);
    let b = texture(&after);
    observe!(a.images[0].size => [2, 1], b.images[0].size => [2, 1]);
    assert_ne!(a.images[0].path, a.images[1].path);
    assert_eq!(a.images[0].source, a.images[1].source);
    assert_eq!(a.images[0].region, Some([0, 0, 2, 1]));
    assert_eq!(b.images[0].region, None);
    assert_eq!(a.images[0].path, b.images[0].path);
    assert_ne!(b.images[0].source, b.images[1].source);
    observe!(a.images[1] => b.images[1], b.images[1].region => Some([2, 0, 2, 1]));
    let files = crate::prepared::Files::from_snapshot(snapshot)?.without_library();
    observe!(
        resonance_formats::texture::dimensions(&files.read(&b.images[0].path)?)? => [4, 2],
        b.palette_image(0, 1).is_err(),
        b.palette_image(1, 255)? => 0,
    );
    let replayed = document::read(bank_path, &diagnostics, &files)?;
    observe!(texture(&replayed) => b, texture(&capture(&mut retained)?).images[0].size => [2, 1]);
    let event: EffectOperation =
        serde_json::from_value(json!({"kind":"spawn","particle":0,"blend":"alpha"}))?;
    assert!(matches!(
        event,
        EffectOperation::Spawn {
            blend: Some(ParticleBlend::Alpha),
            ..
        }
    ));
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; reads current battle metadata without media conversion"]
fn installed_banks_and_scenes_roundtrip_current_metadata() -> Result<()> {
    let library = Library::open(&installed_root()?, &[])?;
    let mut snapshot = library.snapshot();
    let banks = library
        .document_paths()
        .filter(|path| path.starts_with("battle/") && path.ends_with("/effects.jsonc"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let owned = |path: &str| {
        banks
            .iter()
            .any(|bank| path.starts_with(&format!("{}/", bank.trim_end_matches(".jsonc"))))
    };
    let mut paths = library
        .files_under("battle")?
        .filter(|path| path.ends_with("/scene.jsonc") && !owned(path))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    paths.extend(banks);
    for required in [document::COMMON, document::TECHNIQUES] {
        paths
            .iter()
            .any(|path| path == required)
            .require_with(|| format!("missing bank {required}"))?;
    }
    let mut banks = 0;
    let mut scenes = 0;
    let mut templates = 0;
    let mut events = 0;
    for path in paths {
        if path.ends_with("/effects.jsonc") {
            let definition: document::Definition =
                snapshot.json(&path, crate::preparation::JSON_LIMIT)?;
            let stored = crate::check::wire(&definition)?;
            let roundtrip: document::Definition = serde_json::from_value(stored.clone())?;
            (definition.programs == roundtrip.programs && definition.actors == roundtrip.actors)
                .require_with(|| format!("bank roundtrip changed: {path}"))?;
            let republished = crate::check::wire(&roundtrip)?;
            (stored == republished)
                .require_with(|| format!("bank republication changed: {path}"))?;
            if path == document::COMMON {
                definition
                    .template_names
                    .iter()
                    .any(|name| name == document::STUN_BIRD)
                    .require("direct stun bird missing")?;
            }
            banks += 1;
            templates += definition.actors.len();
            events += definition.programs.iter().map(Vec::len).sum::<usize>();
        } else {
            let scene: scenes::Definition = snapshot.json(&path, crate::preparation::JSON_LIMIT)?;
            let roundtrip: scenes::Definition =
                serde_json::from_value(serde_json::to_value(&scene)?)?;
            (serde_json::to_value(scene)? == serde_json::to_value(roundtrip)?)
                .require_with(|| format!("scene roundtrip changed: {path}"))?;
            scenes += 1;
        }
    }
    (scenes > 0).require("library has no stored scenes")?;
    eprintln!(
        "{banks} banks, {templates} templates, {events} expanded events and {scenes} scenes roundtrip current metadata"
    );
    Ok(())
}
