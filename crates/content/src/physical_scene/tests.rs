use super::*;
use crate::check;
use serde_json::json;

use crate::check::mesh;

#[test]
fn one_material_edit_updates_its_meshes_and_named_joints_follow_glb_edits() -> Result<()> {
    let coat = |mesh| {
        json!({
            "mesh":mesh, "draw_order":mesh, "node":"coat", "recipe":[{"multiply_texture":0}],"textures":[{"image":0}]
        })
    };
    let mut value = json!({
        "mesh":"meshes/coat.glb",
        "textures":[{"images":["textures/coat.ktx2"]}, {"images":["textures/trim.ktx2"],"sampler":{"wrap":["clamp","repeat"]}}],
        "draws":[
            coat(0), coat(2),
            {"mesh":1, "draw_order":7},
            {"draw_order":4, "node":"root", "recipe":"inherit"}
        ]
    });
    let mut initial: Scene = check::compare(value.clone())?;
    initial.validate_metadata()?;
    initial.prepare_bones(&*mesh(&["root", "coat"])?)?;
    initial.validate()?;
    let order: Vec<_> = initial
        .draws
        .iter()
        .map(|draw| (draw.mesh, draw.draw_order))
        .collect();
    crate::observe!("mesh and draw priorities";
        order => [(None, 4), (Some(0), 0), (Some(1), 7), (Some(2), 2)];
        initial.draws[0].recipe => MaterialRecipe::Inherit;
        initial.draws[2].recipe.operations().is_empty();
        initial.draws[2].recipe != MaterialRecipe::Inherit;
    );
    for row in &mut value["draws"].as_array_mut().unwrap()[..2] {
        row["recipe"] = json!([{"replace_texture":0}]);
        row["textures"][0]["image"] = 1.into();
    }
    let mut edited: Scene = serde_json::from_value(value)?;
    edited.prepare_bones(&*mesh(&["coat", "root"])?)?;
    edited.validate()?;
    for index in [1, 3] {
        crate::observe!("mesh node and texture selection";
            initial.draws[index].model_node => Some(1);
            edited.draws[index].model_node => Some(0);
            edited.draws[index].recipe.operations() => [MaterialOperation::ReplaceTexture(0)];
            edited.draws[index].textures[0].image => 1;
        );
    }
    let serialized = serde_json::to_value(&edited)?;
    crate::observe!("editable draw properties";
        serialized["draws"].as_array().unwrap().len() => 4;
        !serialized.to_string().contains("model_node");
        serialized["textures"][0] => json!({"images":["textures/coat.ktx2"]});
        serialized["textures"][1]["sampler"].is_object();
    );
    let mut roundtrip: Scene = serde_json::from_value(serialized)?;
    roundtrip.prepare_bones(&*mesh(&["coat", "root"])?)?;
    crate::check::same_value(&roundtrip.draws, &edited.draws)?;
    let mut missing = edited.clone();
    assert!(missing.prepare_bones(&*mesh(&["root", "other"])?).is_err());
    missing.prepare_bones(&*mesh(&["coat", "coat", "root"])?)?;
    assert!(missing.validate().is_err());
    Ok(())
}

#[test]
fn grouped_materials_reject_ambiguous_assignments_and_keep_inheritance_explicit() -> Result<()> {
    for draws in [
        json!([{"mesh":0,"draw_order":0},{"mesh":0,"draw_order":0}]),
        json!([{"mesh":0,"draw_order":0},{"mesh":0,"draw_order":1}]),
        json!([{"mesh":0,"draw_order":[4]}]),
        json!([{"mesh":[],"draw_order":0}]),
        json!([{"mesh":null}]),
        json!([{"mesh":0,"draw_order":0,"recipe":"guess"}]),
        json!([{"mesh":0,"draw_order":0,"recipe":{"stage_count":0,"operations":[]}}]),
    ] {
        crate::check::unreadable::<Scene>(&json!({"mesh":"mesh.glb","draws":draws}));
    }
    let scene: Scene =
        serde_json::from_value(json!({"mesh":"mesh.glb","draws":[{"mesh":0,"draw_order":0}]}))?;
    assert!(scene.textures.is_empty());
    assert_ne!(scene.draws[0].recipe, MaterialRecipe::Inherit);
    let recipe: MaterialRecipe = serde_json::from_value(json!([
        {"decal_texture":0},"multiply_vertex_color",{"default_view_texture":2}
    ]))?;
    crate::observe!("material texture references";
        recipe.textures().collect::<Vec<_>>() => [0, 2];
        check::exact::<MaterialRecipe>(json!("inherit"))? => MaterialRecipe::Inherit;
        check::exact::<MaterialRecipe>(json!([]))? => MaterialRecipe::default();
        check::exact::<MaterialRecipe>(json!(recipe))? => recipe;
    );
    for wire in [json!({"operations":[]}), json!({"replace_texture":0})] {
        check::rejects::<MaterialRecipe>(wire);
    }
    Ok(())
}

#[test]
fn image_banks_share_sampling_and_keep_real_variants_and_empty_slots() -> Result<()> {
    let value = json!([
        {"sampler":{},"images":["a.ktx2"]}, null,
        {"sampler":{},"images":["b.ktx2","b-night.ktx2"]},
        {"images":["clamped.ktx2"]}
    ]);
    let bank: TextureCatalogue = check::exact(value)?;
    bank.validate()?;
    crate::observe!("per-texture sampler wraps";
        bank.textures[0].as_ref().unwrap().sampler.wrap => [crate::TextureWrap::Repeat; 2];
        bank.textures[1].is_none();
        bank.textures[2].as_ref().unwrap().images.len() => 2;
        bank.textures[3].as_ref().unwrap().sampler.wrap => [crate::TextureWrap::Clamp; 2];
    );
    let common = json!([
        {"sampler":{},"images":["a.ktx2"]},
        {"sampler":{},"images":["b.ktx2"]}
    ]);
    check::exact::<TextureCatalogue>(common)?;
    crate::check::unreadable::<TextureCatalogue>(&json!({"entries":["a.ktx2"]}));
    let image = resonance_formats::ktx2::encode_rgba8(2, 1, &[255; 8])?;
    let direct = TextureCatalogue::load("title.ktx2", |_| Ok(&image))?;
    assert_eq!(direct.textures[0].as_ref().unwrap().images, ["title.ktx2"]);
    for wire in [
        json!("caller"),
        json!([]),
        json!([{"images":["a.ktx2"]}, null]),
        json!([{"sampler":{"wrap":["repeat","repeat"]},"images":["a.ktx2"]},null]),
    ] {
        check::compare::<TextureSource>(wire)?;
    }
    check::rejects::<TextureSource>(json!({"local":["a.ktx2"]}));
    Ok(())
}
