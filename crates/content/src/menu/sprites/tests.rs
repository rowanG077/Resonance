use super::*;
use serde_json::json;

#[test]
fn named_menu_sprites_follow_shared_catalogue_edits_and_palette_defaults() -> Result<()> {
    let source = json!({"rects":{"buttons":{"a_pressed":[7,8,24,24]}},
        "number_colors":{"red":[[1,2,3,255],[4,5,6,255]],"shadow":[0,0,0,128]},
        "names":{"characters/01-colette":"Chosen"}});
    let mut palette = vec![[255; 4]; 11];
    palette[1] = [1, 2, 3, 4];
    let document: SpriteDocument = serde_json::from_value(source)?;
    let mut art = document
        .clone()
        .prepare(&palette, &Diagnostics::new(true))?;
    let f = crate::library::tests::Fixture::new();
    for (key, rect) in [
        ("items/00-wooden-sword", [1, 2, 32, 32]),
        ("items/01-apple-gel", [3, 4, 32, 32]),
    ] {
        f.publish(
            "base",
            &format!("{key}/item.jsonc"),
            json!({"category":"gel","icon":{"image":"ui/items.ktx2","size":[64,64],"rect":rect}}),
        );
    }
    f.publish(
        "base",
        "cooking/recipes/sandwich/recipe.jsonc",
        json!({
            "order":0,"required":[],"effects":[],"cooks":{},
            "icon":{"image":"ui/recipes.ktx2","size":[64,64],"rect":[5,6,32,32]}
        }),
    );
    for (key, name) in [
        ("characters/00-lloyd", "lloyd"),
        ("characters/01-colette", "colette"),
    ] {
        f.publish(
            "base",
            &format!("{key}/character.jsonc"),
            json!({"name":name}),
        );
    }
    let textures = art.prepare_catalogues(&f.open(&[])?)?;
    assert_eq!(
        art.group(Sprite::ItemImages)?,
        [[0; 4], [1, 2, 32, 32], [3, 4, 32, 32]]
    );
    assert_eq!(textures[&(Sprite::ItemImages, 1)].path, "ui/items.ktx2");
    assert_eq!(art.group(Sprite::Recipes)?, [[5, 6, 32, 32]]);
    assert_eq!(art.group(Sprite::Buttons)?[6], [7, 8, 24, 24]);
    assert_eq!(art.number_colors[1], [[1, 2, 3, 4]; 2]);
    assert_eq!(art.number_colors[2], [[1, 2, 3, 255], [4, 5, 6, 255]]);
    assert_eq!(art.names[1], "Chosen");
    let retained = art.clone();
    std::fs::rename(
        f.0.path().join("base/items/00-wooden-sword"),
        f.0.path().join("base/items/02-wooden-sword"),
    )?;
    f.publish(
        "base",
        "characters/00-lloyd/character.jsonc",
        json!({"name":"Hero"}),
    );
    art.prepare_catalogues(&f.open(&[])?)?;
    assert_eq!(
        art.group(Sprite::ItemImages)?,
        [[0; 4], [3, 4, 32, 32], [1, 2, 32, 32]]
    );
    assert_eq!(art.names[0], "Hero");
    assert_eq!(retained.names[0], "lloyd");
    assert_eq!(retained.group(Sprite::ItemImages)?[1], [1, 2, 32, 32]);
    let encoded = serde_json::to_value(&document)?;
    assert!(encoded["number_colors"].get("blue").is_none());
    assert_eq!(encoded["number_colors"]["shadow"], json!([0, 0, 0, 128]));
    assert_eq!(encoded["names"], json!({"characters/01-colette":"Chosen"}));
    Ok(())
}

#[test]
fn invalid_sprite_groups_are_local_and_original_positional_rows_are_rejected() -> Result<()> {
    let source = json!({"rects":{"buttons":{"a_pressed":[0,0,8,8]},"recipes":false}});
    let diagnostics = Diagnostics::new(false);
    let art = MenuSprites::decode(source.clone(), &[[255; 4]; 11], &diagnostics)?;
    assert_eq!(diagnostics.entries().len(), 1);
    assert_eq!(art.group(Sprite::Buttons)?[6], [0, 0, 8, 8]);
    assert!(art.group(Sprite::Recipes).is_err());
    assert!(MenuSprites::decode(source, &[[255; 4]; 11], &Diagnostics::new(true)).is_err());
    for source in [
        json!({"rects":{"buttons":[[0,0,8,8]]}}),
        json!({"rects":{"buttons":{"invented":[0,0,8,8]}}}),
    ] {
        assert!(MenuSprites::decode(source, &[[255; 4]; 11], &Diagnostics::new(true)).is_err());
    }
    let mut unknown = MenuSprites::decode(
        json!({"names":{"characters/invented":"name"}}),
        &[[255; 4]; 11],
        &Diagnostics::new(true),
    )?;
    assert!(
        unknown
            .prepare_catalogues(&crate::library::tests::Fixture::new().open(&[])?)
            .is_err()
    );
    Ok(())
}
