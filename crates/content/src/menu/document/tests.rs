use super::*;
use crate::{
    Required,
    check::{images as atlas, texture, wire},
    library::tests::Fixture,
};
use serde_json::{Value, json};

fn image(path: &str) -> Value {
    json!({"image":path,"size":[32,16]})
}

fn font(texture: &str, width: u32, height: u32) -> Value {
    json!({
        "texture":texture,"width":width,"height":height,
        "line_height":4,
        "glyphs":[{"characters":"A","rect":[0,0,4,4],"advance":3}]
    })
}

fn document() -> Value {
    let mut buttons = [[0; 4]; crate::input_prompts::FIELD_GLYPHS];
    buttons[0] = [0, 0, 8, 8];
    json!({
        "fill":vec![0;4],"popup_fill":vec![0;4],"shade":vec![[0;4];2],
        "palette":super::super::sprites::COLORS.iter().map(|name|(*name,[0;4])).collect::<BTreeMap<_,_>>(),
        "patterns":vec![image("ui/pattern.ktx2");5],
        "images": {"icons": image("ui/icons.ktx2")}, "labels": {},
        "windows": {"ornate": {"fill": image("ui/fill.ktx2"), "cursor_motion": [4.,0.13], "outset":3}},
        "sprites": {"rects": {"buttons": buttons}}
    })
}

crate::scenarios! {
    setup { let mut source = document(); }

    named_roles_use_document_dimensions_and_isolate_broken_optional_art {
        source["sprites"]["rects"]["recipes"] = "broken".into();
        source["windows"]["gold"] = json!({"fill": false});
        source["patterns"][1] = false.into();
        let diagnostics = Diagnostics::new(false);
        let mut art = MenuArt::decode(&serde_json::to_vec(&source)?, &diagnostics)?;
        assert_eq!(diagnostics.entries().len(), 3);
        let image = texture(32, 16)?;
        // Only the KTX2 header is needed; no pixel decoding or external lookup.
        art.prepare_images(|_| Ok(&image[..80]));
        art.validate_structure()?;
        art.validate_window(1, 5)?;
        art.validate_window(1, 0)?;
        assert!(art.validate_window(1, 1).is_err());
        assert_eq!(art.sprite(Sprite::Buttons, 0)?, [0, 0, 8, 8]);
        assert!(art.validate_window(2, 0).is_err());
        assert!(art.sprite(Sprite::Recipes, 0).is_err());
        assert_eq!(art.texture(MenuArt::ATLAS_TEXTURE)?.size[1], 16);
        // Increasing physical resolution preserves the JSON coordinate system.
        let hd = texture(128, 64)?;
        art.prepare_images(atlas(&image, "ui/icons.ktx2", Ok(&hd)));
        assert_eq!(art.sprite(Sprite::Buttons, 0)?, [0, 0, 8, 8]);
        art.validate_window(1, 5)?;
        art.prepare_images(atlas(&image, "ui/icons.ktx2", Err("missing icon atlas")));
        assert!(art.sprite(Sprite::Buttons, 0).is_err());
        art.validate_window(1, 5)?;
    } => [
        MenuArt::decode(&serde_json::to_vec(&source)?, &Diagnostics::new(true)).is_err(),
    ];

    style_overrides_and_frames_round_trip_with_coordinate_sizes {
        source["windows"]["plain"] = json!({
            "fill": {"image":"ui/fill.ktx2", "size":[32,16], "repeat":true, "opaque":true},
            "frame": EDGES.map(|_|image("ui/edge.ktx2")),
            "patterns": [image("a.ktx2"),image("b.ktx2"),image("c.ktx2"),image("d.ktx2"),image("e.ktx2")],
            "heading": image("ui/heading.ktx2"), "cursor": image("ui/cursor.ktx2"), "cursor_motion": [2.,0.2], "outset":4
        });
        let document: Definition = serde_json::from_value(source.clone())?;
        let art = MenuArt::try_from(document.clone())?;
        let encoded = wire(&document)?;
        assert_eq!(encoded["windows"]["plain"], source["windows"]["plain"]);
        assert_eq!(encoded["images"], source["images"]);
        assert_eq!(encoded["patterns"], source["patterns"]);
        assert!(encoded.get("textures").is_none() && encoded.get("version").is_none());
        assert!(encoded["windows"]["ornate"].get("patterns").is_none());
        let decoded: MenuArt = serde_json::from_value(encoded.clone())?;
        crate::observe!("menu document round trip";
            wire(&decoded.windows)? => wire(&art.windows)?;
            wire(&serde_json::from_value::<Definition>(encoded.clone())?)? => encoded;
        );
        source["version"] = 19.into();
    } => [
        MenuArt::decode(&serde_json::to_vec(&source)?, &Diagnostics::new(true)).is_err(),
    ];
}

#[test]
fn independent_item_images_prepare_once_and_do_not_replace_the_shared_atlas() -> Result<()> {
    let source = document();
    let mut art = MenuArt::decode(&serde_json::to_vec(&source)?, &Diagnostics::new(true))?;
    let fixture = Fixture::new();
    crate::check::install! { fixture, "base";
        "items/gel/item.jsonc" => json {"category":"gel","icon":{
                "image":"mod/gel.ktx2","size":[64,32],"rect":[0,0,64,32]
            }};
        "items/berry/item.jsonc" => json {"category":"gel","icon":{
                "image":"ui/icons.ktx2","size":[32,16],"rect":[0,0,8,8]
            }};
        "items/mint/item.jsonc" => json {"category":"gel","icon":"items/gel"};
        "items/plain/item.jsonc" => json {"category":"gel"};
        "characters/00-lloyd/character.jsonc" => json {"name":"Lloyd"};
        "cooking/recipes/plain/recipe.jsonc" => value(crate::cooking::tests::recipe(
            json!({"item":"items/plain"}), Value::Null
        ));
    }
    let library = fixture.open(&[])?;
    let image = texture(32, 16)?;
    let read = |_: &str| -> Result<&[u8]> { Ok(&image) };
    art.prepare_resources(read, &library)?;
    let items = library.catalogue::<crate::items::Entry>()?;
    let handle = |key| -> Result<usize> {
        let index = items.resolve(&crate::items::Key::new(key)?)?;
        Ok(usize::from(crate::menu_data::ui_handle(index)?))
    };
    let gel = handle("items/gel")?;
    let berry = handle("items/berry")?;
    crate::observe!("available item and recipe sprites";
        art.sprite_with_texture(Sprite::ItemImages, handle("items/plain")?)? => None;
        art.sprite_with_texture(Sprite::Recipes, 0)? => None;
    );
    let (rect, texture) = art.sprite_with_texture(Sprite::ItemImages, gel)?.unwrap();
    assert_eq!(
        art.sprite_with_texture(Sprite::ItemImages, handle("items/mint")?)?,
        Some((rect, texture))
    );
    assert_eq!(rect, [0, 0, 64, 32]);
    assert_ne!(texture, MenuArt::ATLAS_TEXTURE);
    assert_eq!(art.texture(texture)?.path, "mod/gel.ktx2");
    assert_eq!(
        art.sprite_with_texture(Sprite::ItemImages, berry)?,
        Some(([0, 0, 8, 8], MenuArt::ATLAS_TEXTURE))
    );
    let count = art.textures.len();
    art.prepare_resources(read, &library)?;
    assert_eq!(art.textures.len(), count);
    assert_eq!(art.texture(MenuArt::ATLAS_TEXTURE)?.path, "ui/icons.ktx2");
    assert_eq!(art.sprite(Sprite::ItemImages, berry)?, [0, 0, 8, 8]);
    Ok(())
}

crate::scenarios! {
    setup { let fixture = Fixture::new(); }

    menu_font_is_optional_and_binds_only_valid_artwork {
        let mut art: MenuArt = serde_json::from_value(document())?;
        let image = texture(4, 4)?;
        let read = |_: &str| -> Result<&[u8]> { Ok(&image) };
        art.prepare_resources(read, &fixture.open(&[])?)?;
        assert!(art.font.is_none());
        crate::check::install! { fixture, "mod";
            MenuArt::FONT_PATH => value(font("fonts/menu/atlas.ktx2", 4, 4));
            "fonts/menu/atlas.ktx2" => bytes(&image);
        }
        let library = fixture.open(&["mod"])?;
        let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
        crate::menu_screen::capture_images(&mut snapshot)?;
        assert!(snapshot.contains_key("fonts/menu/atlas.ktx2"));
        art.prepare_resources(read, &library)?;
        let (slot, atlas) = art.font.as_ref().unwrap();
        assert_eq!(art.texture(*slot)?.path, atlas.texture);
        assert!(atlas.covers('A') && !atlas.covers('界'));
        art.prepare_resources(|_| Ok(b"bad"), &library)?;
    } => [art.font.is_none()];

    screen_images_reuse_compatible_atlases_and_preserve_sprite_slots {
        crate::check::install! { fixture;
            "base" {
                "items/gel/item.jsonc" => json {"category":"gel","icon":{"image":"mod/gel.ktx2","size":[32,16],"rect":[0,0,8,8]}};
            }
            "mod" {
                "menus/example/screen.jsonc" => json {
                    "module": "example::journal",
                    "images": {
                        "badge": {"image":"mod/art.ktx2","size":[16,8],"rect":[0,0,8,8]},
                        "stamp": {"image":"mod/art.ktx2","size":[16,8],"rect":[8,0,8,8]},
                        "banner": {"image":"mod/art.ktx2","size":[8192,64],"rect":[5000,0,64,64]},
                        "gel": {"image":"mod/gel.ktx2","size":[32,16],"rect":[8,0,8,8]},
                        "icon": {"image":"ui/icons.ktx2","size":[32,16],"rect":[0,0,8,8]}
                    }
                };
            }
        }
        let image = texture(32, 16)?;
        let read = |_: &str| -> Result<&[u8]> { Ok(&image) };
        let mut art: MenuArt = serde_json::from_value(document())?;
        let mut stock = art.clone();
        stock.prepare_resources(read, &fixture.open(&[])?)?;
        let library = fixture.open(&["mod"])?;
        let screens = library.catalogue::<crate::menu_screen::Screen>()?;
        let images = &screens.values().next().unwrap().images;
        art.prepare_resources(read, &library)?;
        crate::observe!("stock texture slots";
            stock.sprites.texture_slots => art.sprites.texture_slots;
            art.textures.len() => stock.textures.len() + 2;
            art.image_texture(&images["icon"])? => MenuArt::ATLAS_TEXTURE;
            art.image_texture(&images["gel"])? => stock.sprites.texture_slots[&(Sprite::ItemImages, 1)];
        );
        let badge = art.image_texture(&images["badge"])?;
        assert_eq!(badge, art.image_texture(&images["stamp"])?);
        assert_ne!(badge, art.image_texture(&images["banner"])?);
        let mut invalid = images["badge"].clone();
        invalid.rect = [u32::MAX, 0, 8, 8];
        assert!(art.image_texture(&invalid).is_err());
        art.prepare_resources(atlas(&image, "mod/art.ktx2", Ok(b"bad")), &library)?;
    } => [
        art.textures.len() => stock.textures.len() + 2,
        art.image_texture(&images["badge"]).is_err(),
        art.image_texture(&images["icon"])? => MenuArt::ATLAS_TEXTURE,
    ];

    broken_doll_sheets_are_optional_except_in_strict_mode {
        let key = crate::items::Key::new("items/doll")?;
        let skills = ["ex-skills/test"; 4];
        let item: crate::items::Entry = serde_json::from_value(json!({
            "category": "doll", "stack_limit": 1,
            "icon": "items/shared",
            "properties": {"battle_form": {
                "portrait": {"image":"ui/face.ktx2","size":[64,256]},
                "model":"battle/party/test", "profile":"battle/profiles/test",
                "artes":["battle/artes/guard"], "guard":"battle/artes/guard",
                "normal_combo_limit":3, "shortcuts":[null,null,null,null],
                "ex_skills":{"name":"Test","initial":skills,
                    "board":{"levels":[skills,skills,skills,skills],"compounds":{}}}
            }}
        }))?;
        // The fallback belongs to the item catalogue even when the face wins.
        crate::check::install! { fixture, "base";
            "items/shared/item.jsonc" => json {"category":"gel","icon":{
                "image":"ui/item.ktx2","size":[32,16],"rect":[0,0,8,8]
            }};
            MenuArt::FONT_PATH => value(font("ui/item.ktx2", 32, 16));
        }
        let sheet = resonance_formats::ktx2::encode_rgba8(32, 16, &[255; 32 * 16 * 4])?;
        let library = fixture.open(&[])?;
        let mut items = library.catalogue::<crate::items::Entry>()?.clone();
        items.insert(key.clone(), item);
        let strict = Diagnostics::new(true);
        let mut source = document();
        source["images"]["lloyd_portrait"] = image("ui/item.ktx2");
        source["images"]["kratos_portrait"] = image("ui/face.ktx2");
        let prepare = |diagnostics: &Diagnostics, available: &str| -> Result<MenuArt> {
            let mut menu = MenuArt::decode(&serde_json::to_vec(&source)?, &strict)?;
            menu.prepare_resources(|_| Ok(&sheet), &library)?;
            menu.prepare_doll_portraits(&items, diagnostics, |path| {
                (path == available).require_with(|| format!("bad image {path}"))
            })?;
            Ok(menu)
        };
        assert!(prepare(&strict, "").is_err());
        let menu = prepare(&Diagnostics::default(), "")?;
        assert!(menu.sprites.doll_portraits.is_empty());
        assert!(!menu.textures.values().any(|t| t.path == "ui/face.ktx2"));
        assert!(menu.sprite_with_texture(Sprite::ItemImages, 1).is_err());
        let menu = prepare(&Diagnostics::default(), "ui/item.ktx2")?;
        let (rect, slot) = menu.sprites.doll_portraits[&key];
        crate::observe!("item sprite coordinates and binding";
            rect => [0, 0, 8, 8];
            menu.font.as_ref().map(|(index, _)| *index) => Some(slot);
            slot => MenuArt::PORTRAIT_TEXTURES.start;
            menu.sprite_with_texture(Sprite::ItemImages, 1)? => Some((rect, slot));
        );
        // A repaired face must work even when its unused fallback is still broken.
        let menu = prepare(&strict, "ui/face.ktx2")?;
        let (rect, slot) = menu.sprites.doll_portraits[&key];
    } => [
        rect => [0, 0, 64, 64],
        menu.texture(slot)?.path => "ui/face.ktx2",
        menu.font.is_none(),
        !menu.textures.values().any(|t| t.path == "ui/item.ktx2"),
    ];
}

#[test]
fn menu_patch_edits_typed_images_and_preserves_inherited_draw_slots() -> Result<()> {
    let f = Fixture::new();
    f.base("ui/menu.jsonc", document());
    f.change(
        "mod",
        "ui/menu.patch.sym",
        "MenuArt",
        r#"
        value.patterns[1].image = "ui/new-pattern.ktx2";
        value.images["icons"].size[0] = 64;
        value.sprites.number_colors["normal"] = MenuArt::Gradient::Solid([5, 8, 13, 255]);
    "#,
    );
    let library = f.open(&["mod"])?;
    let art = library.document::<MenuArt>("ui/menu.jsonc")?;
    assert_eq!(art.texture(46)?.path, "ui/new-pattern.ktx2");
    assert_eq!(art.texture(45)?.path, "ui/pattern.ktx2");
    assert_eq!(art.texture(MenuArt::ATLAS_TEXTURE)?.size[0], 64);
    assert_eq!(art.sprites.number_colors[12], [[5, 8, 13, 255]; 2]);
    assert_eq!(art.sprite(Sprite::Buttons, 0)?, [0, 0, 8, 8]);
    Ok(())
}
