use super::*;
use serde_json::json;

fn buttons(rect: [u32; 4]) -> Vec<[u32; 4]> {
    let mut cells = vec![[0; 4]; Sprite::Buttons.cell_count()];
    cells[6] = rect;
    cells
}

#[test]
fn named_menu_sprites_follow_shared_catalogue_edits_and_palette_defaults() -> Result<()> {
    let source = json!({"rects":{"buttons":buttons([7,8,24,24])},
        "number_colors":{"red":[[1,2,3,255],[4,5,6,255]],"shadow":[0,0,0,128]},
        "names":{"characters/01-colette":"Chosen"}});
    let mut palette = vec![[255; 4]; 11];
    palette[1] = [1, 2, 3, 4];
    let document: SpriteDocument = serde_json::from_value(source)?;
    let mut art = document
        .clone()
        .prepare(&palette, &Diagnostics::new(true))?;
    let f = crate::library::tests::Fixture::new();
    let icon = |name: &str, rect: [u32; 4]| {
        json!({
            "image":format!("ui/{name}.ktx2"),"size":[64,64],"rect":rect
        })
    };
    let item = |rect| json!({"category":"gel","icon":icon("items",rect)});
    crate::check::install! { f, "base";
        "items/00-wooden-sword/item.jsonc" => value(item([1,2,32,32]));
        "items/01-apple-gel/item.jsonc" => value(item([3,4,32,32]));
        "cooking/recipes/sandwich/recipe.jsonc" => value(crate::cooking::tests::recipe(
            json!({"item":"items/01-apple-gel"}), icon("recipes",[5,6,32,32])
        ));
        "characters/00-lloyd/character.jsonc" => json {"name":"lloyd"};
        "characters/01-colette/character.jsonc" => json {"name":"colette"};
    }
    let textures = art.prepare_catalogues(&f.open(&[])?)?;
    crate::observe!("named sprite selection";
        art.group(Sprite::ItemImages)? => [[0; 4], [1, 2, 32, 32], [3, 4, 32, 32]];
        textures[&(Sprite::ItemImages, 1)].path => "ui/items.ktx2";
        art.group(Sprite::Recipes)? => [[5, 6, 32, 32]];
        art.group(Sprite::Buttons)?[6] => [7, 8, 24, 24];
        art.number_colors[1] => [[1, 2, 3, 4]; 2];
        art.number_colors[2] => [[1, 2, 3, 255], [4, 5, 6, 255]];
        art.names[1] => "Chosen";
    );
    let retained = art.clone();
    std::fs::rename(
        f.path("base/items/00-wooden-sword"),
        f.path("base/items/02-wooden-sword"),
    )?;
    f.base(
        "characters/00-lloyd/character.jsonc",
        json!({"name":"Hero"}),
    );
    art.prepare_catalogues(&f.open(&[])?)?;
    crate::observe!("retained and edited sprite groups";
        art.group(Sprite::ItemImages)? => [[0; 4], [3, 4, 32, 32], [1, 2, 32, 32]];
        art.names[0] => "Hero";
        retained.names[0] => "lloyd";
        retained.group(Sprite::ItemImages)?[1] => [1, 2, 32, 32];
    );
    let encoded = serde_json::to_value(&document)?;
    assert!(encoded["number_colors"].get("blue").is_none());
    assert_eq!(encoded["number_colors"]["shadow"], json!([0, 0, 0, 128]));
    assert_eq!(encoded["names"], json!({"characters/01-colette":"Chosen"}));
    Ok(())
}

#[test]
fn invalid_sprite_groups_are_local_and_incomplete_rows_are_rejected() -> Result<()> {
    let source = json!({"rects":{"buttons":buttons([0,0,8,8]),"recipes":false}});
    let diagnostics = Diagnostics::new(false);
    let decode = |source, diagnostics: &Diagnostics| {
        MenuSprites::decode(source, &[[255; 4]; 11], diagnostics)
    };
    let art = decode(source.clone(), &diagnostics)?;
    assert_eq!(diagnostics.entries().len(), 1);
    assert_eq!(art.group(Sprite::Buttons)?[6], [0, 0, 8, 8]);
    assert!(art.group(Sprite::Recipes).is_err());
    let strict = Diagnostics::new(true);
    for broken in [
        source,
        json!({"rects":{"buttons":[[0,0,8,8]]}}),
        json!({"rects":{"buttons":{"invented":[0,0,8,8]}}}),
    ] {
        assert!(
            decode(broken.clone(), &strict).is_err(),
            "accepted {broken}"
        );
    }
    let names = json!({"names":{"characters/invented":"name"}});
    let fixture = crate::library::tests::Fixture::new();
    assert!(
        decode(names, &strict)?
            .prepare_catalogues(&fixture.open(&[])?)
            .is_err()
    );
    Ok(())
}
