use super::*;

fn json(value: &impl Serialize) -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&serde_json::to_vec(value)?)?)
}

fn image(path: &str) -> serde_json::Value {
    serde_json::json!({"image":path,"size":[32,16]})
}

fn document() -> serde_json::Value {
    serde_json::json!({
        "fill": vec![0;4], "popup_fill": vec![0;4], "shade": vec![[0;4];2], "palette": super::super::sprites::COLORS.iter().map(|name| (*name,[0;4])).collect::<BTreeMap<_,_>>(),
        "patterns": [image("ui/pattern.ktx2"), image("ui/pattern.ktx2"), image("ui/pattern.ktx2"), image("ui/pattern.ktx2"), image("ui/pattern.ktx2")],
        "images": {"icons": image("ui/icons.ktx2")}, "labels": {},
        "windows": {"ornate": {"fill": image("ui/fill.ktx2"), "cursor_motion": [4.,0.13], "outset":3}},
        "sprites": {"rects": {"buttons": {"stick_neutral":[0,0,8,8]}}}
    })
}

#[test]
fn named_roles_use_document_dimensions_and_isolate_broken_optional_art() -> Result<()> {
    let mut source = document();
    source["sprites"]["rects"]["recipes"] = "broken".into();
    source["windows"]["gold"] = serde_json::json!({"fill": false});
    source["patterns"][1] = false.into();
    let diagnostics = Diagnostics::new(false);
    let mut art = MenuArt::decode(&serde_json::to_vec(&source)?, &diagnostics)?;
    assert_eq!(diagnostics.entries().len(), 3);
    let image = resonance_asset_writer::ktx2::encode_levels(32, 16, &[&vec![255; 32 * 16 * 4]])?;
    // Only the KTX2 header is needed; no pixel decoding or external lookup.
    art.prepare_images(|_| Ok(&image[..80]));
    art.validate_structure()?;
    art.validate_window(1, 5)?;
    art.validate_window(1, 0)?;
    assert!(art.validate_window(1, 1).is_err());
    assert_eq!(art.sprite(Sprite::Buttons, 0)?, [0, 0, 8, 8]);
    assert!(art.validate_window(2, 0).is_err());
    assert!(art.sprite(Sprite::Recipes, 0).is_err());
    assert_eq!(art.texture(MenuArt::ATLAS_TEXTURE)?.height, 16);
    // Increasing physical resolution preserves the JSON coordinate system.
    let hd = resonance_asset_writer::ktx2::encode_levels(128, 64, &[&vec![255; 128 * 64 * 4]])?;
    art.prepare_images(|path| {
        Ok(if path == "ui/icons.ktx2" {
            &hd[..]
        } else {
            &image[..]
        })
    });
    assert_eq!(art.sprite(Sprite::Buttons, 0)?, [0, 0, 8, 8]);
    art.validate_window(1, 5)?;
    art.prepare_images(|path| {
        if path == "ui/icons.ktx2" {
            anyhow::bail!("missing icon atlas")
        } else {
            Ok(&image[..])
        }
    });
    assert!(art.sprite(Sprite::Buttons, 0).is_err());
    art.validate_window(1, 5)?;
    assert!(MenuArt::decode(&serde_json::to_vec(&source)?, &Diagnostics::new(true)).is_err());
    Ok(())
}

#[test]
fn style_overrides_and_frames_round_trip_with_coordinate_sizes() -> Result<()> {
    let mut source = document();
    source["windows"]["plain"] = serde_json::json!({
        "fill": {"image":"ui/fill.ktx2", "size":[32,16], "repeat":true, "opaque":true},
        "frame": EDGES.into_iter().map(|name| (name, image("ui/edge.ktx2"))).collect::<BTreeMap<_,_>>(),
        "patterns": [image("a.ktx2"),image("b.ktx2"),image("c.ktx2"),image("d.ktx2"),image("e.ktx2")],
        "heading": image("ui/heading.ktx2"), "cursor": image("ui/cursor.ktx2"), "cursor_motion": [2.,0.2], "outset":4
    });
    let document: Definition = serde_json::from_value(source.clone())?;
    let art = MenuArt::try_from(document.clone())?;
    let encoded = json(&document)?;
    assert_eq!(encoded["windows"]["plain"], source["windows"]["plain"]);
    assert_eq!(encoded["images"], source["images"]);
    assert_eq!(encoded["patterns"], source["patterns"]);
    assert!(encoded.get("textures").is_none() && encoded.get("version").is_none());
    assert!(encoded["windows"]["ornate"].get("patterns").is_none());
    let decoded: MenuArt = serde_json::from_value(encoded.clone())?;
    assert_eq!(json(&decoded.windows)?, json(&art.windows)?);
    assert_eq!(
        json(&serde_json::from_value::<Definition>(encoded.clone())?)?,
        encoded
    );
    source["version"] = 19.into();
    assert!(MenuArt::decode(&serde_json::to_vec(&source)?, &Diagnostics::new(true)).is_err());
    Ok(())
}

#[test]
fn independent_item_images_prepare_once_and_do_not_replace_the_shared_atlas() -> Result<()> {
    let source = document();
    let mut art = MenuArt::decode(&serde_json::to_vec(&source)?, &Diagnostics::new(true))?;
    let fixture = crate::library::tests::Fixture::new();
    for (name, path, size, rect) in [
        ("gel", "mod/gel.ktx2", [64, 32], [0, 0, 64, 32]),
        ("berry", "ui/icons.ktx2", [32, 16], [0, 0, 8, 8]),
    ] {
        fixture.publish(
            "base",
            &format!("items/{name}/item.jsonc"),
            serde_json::json!({"category":"gel","icon":{"image":path,"size":size,"rect":rect}}),
        );
    }
    fixture.publish(
        "base",
        "items/plain/item.jsonc",
        serde_json::json!({"category":"gel"}),
    );
    fixture.publish(
        "base",
        "cooking/recipes/plain/recipe.jsonc",
        serde_json::json!({"order":0,"required":[],"effects":[],"cooks":{}}),
    );
    let library = fixture.open(&[])?;
    let image = resonance_asset_writer::ktx2::encode_levels(32, 16, &[&vec![255; 32 * 16 * 4]])?;
    let read = |_: &str| -> Result<&[u8]> { Ok(&image) };
    art.prepare_resources(read, &library, &Diagnostics::new(true))?;
    let items = library.catalogue::<crate::items::Entry>()?;
    let handle = |key| -> Result<usize> {
        let index = items.resolve(&crate::items::Key::new(key)?)?;
        Ok(usize::from(crate::menu_data::ui_handle(index)?))
    };
    let gel = handle("items/gel")?;
    let berry = handle("items/berry")?;
    assert_eq!(
        art.sprite_with_texture(Sprite::ItemImages, handle("items/plain")?)?,
        None
    );
    assert_eq!(art.sprite_with_texture(Sprite::Recipes, 0)?, None);
    let (rect, texture) = art.sprite_with_texture(Sprite::ItemImages, gel)?.unwrap();
    assert_eq!(rect, [0, 0, 64, 32]);
    assert_ne!(texture, MenuArt::ATLAS_TEXTURE);
    assert_eq!(art.texture(texture)?.path, "mod/gel.ktx2");
    assert_eq!(
        art.sprite_with_texture(Sprite::ItemImages, berry)?,
        Some(([0, 0, 8, 8], MenuArt::ATLAS_TEXTURE))
    );
    let count = art.textures.len();
    art.prepare_resources(read, &library, &Diagnostics::new(true))?;
    assert_eq!(art.textures.len(), count);
    assert_eq!(art.texture(MenuArt::ATLAS_TEXTURE)?.path, "ui/icons.ktx2");
    assert_eq!(art.sprite(Sprite::ItemImages, berry)?, [0, 0, 8, 8]);
    Ok(())
}

#[test]
fn menu_font_is_optional_and_binds_only_valid_artwork() -> Result<()> {
    let fixture = crate::library::tests::Fixture::new();
    let mut art: MenuArt = serde_json::from_value(document())?;
    let image = resonance_asset_writer::ktx2::encode_levels(4, 4, &[&[255; 64]])?;
    let read = |_: &str| -> Result<&[u8]> { Ok(&image) };
    art.prepare_resources(read, &fixture.open(&[])?, &Diagnostics::new(true))?;
    assert!(art.font.is_none());
    fixture.publish(
        "mod",
        MenuArt::FONT_PATH,
        serde_json::json!({
            "texture": "fonts/menu/atlas.ktx2", "width": 4, "height": 4,
            "line_height": 4, "glyph_size": [4,4], "advance": 3,
            "glyphs": [{"characters":"A", "position":[0,0]}]
        }),
    );
    fixture.write("mod/fonts/menu/atlas.ktx2", &image);
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    crate::menu_screen::capture_images(&mut snapshot, &Diagnostics::new(true), &|| false)?;
    assert!(snapshot.contains_key("fonts/menu/atlas.ktx2"));
    art.prepare_resources(read, &library, &Diagnostics::new(true))?;
    let (slot, atlas) = art.font.as_ref().unwrap();
    assert_eq!(art.texture(*slot)?.path, atlas.texture);
    assert!(atlas.covers('A') && !atlas.covers('界'));
    art.prepare_resources(|_| Ok(b"bad"), &library, &Diagnostics::new(true))?;
    assert!(art.font.is_none());
    Ok(())
}

#[test]
fn screen_images_reuse_compatible_atlases_and_preserve_sprite_slots() -> Result<()> {
    let fixture = crate::library::tests::Fixture::new();
    fixture.publish(
        "base",
        "items/gel/item.jsonc",
        serde_json::json!({"category":"gel","icon":{"image":"mod/gel.ktx2","size":[32,16],"rect":[0,0,8,8]}}),
    );
    fixture.publish(
        "mod",
        "menus/example/screen.jsonc",
        serde_json::json!({
            "module": "example::journal",
            "images": {
                "badge": {"image":"mod/art.ktx2","size":[16,8],"rect":[0,0,8,8]},
                "stamp": {"image":"mod/art.ktx2","size":[16,8],"rect":[8,0,8,8]},
                "banner": {"image":"mod/art.ktx2","size":[32,16],"rect":[0,0,32,16]},
                "gel": {"image":"mod/gel.ktx2","size":[32,16],"rect":[8,0,8,8]},
                "icon": {"image":"ui/icons.ktx2","size":[32,16],"rect":[0,0,8,8]}
            }
        }),
    );
    let image = resonance_asset_writer::ktx2::encode_levels(32, 16, &[&vec![255; 32 * 16 * 4]])?;
    let read = |_: &str| -> Result<&[u8]> { Ok(&image) };
    let mut art: MenuArt = serde_json::from_value(document())?;
    let mut stock = art.clone();
    stock.prepare_resources(read, &fixture.open(&[])?, &Diagnostics::new(true))?;
    let library = fixture.open(&["mod"])?;
    let screens = library.catalogue::<crate::menu_screen::Screen>()?;
    let images = &screens.values().next().unwrap().images;
    art.prepare_resources(read, &library, &Diagnostics::new(true))?;
    assert_eq!(stock.sprites.texture_slots, art.sprites.texture_slots);
    assert_eq!(art.textures.len(), stock.textures.len() + 2);
    assert_eq!(art.image_texture(&images["icon"])?, MenuArt::ATLAS_TEXTURE);
    assert_eq!(
        art.image_texture(&images["gel"])?,
        stock.sprites.texture_slots[&(Sprite::ItemImages, 1)]
    );
    let badge = art.image_texture(&images["badge"])?;
    assert_eq!(badge, art.image_texture(&images["stamp"])?);
    assert_ne!(badge, art.image_texture(&images["banner"])?);
    let mut invalid = images["badge"].clone();
    invalid.rect = [u32::MAX, 0, 8, 8];
    assert!(art.image_texture(&invalid).is_err());
    art.prepare_resources(
        |path| {
            if path == "mod/art.ktx2" {
                Ok(&b"bad"[..])
            } else {
                read(path)
            }
        },
        &library,
        &Diagnostics::new(true),
    )?;
    assert_eq!(art.textures.len(), stock.textures.len() + 2);
    assert!(art.image_texture(&images["badge"]).is_err());
    assert_eq!(art.image_texture(&images["icon"])?, MenuArt::ATLAS_TEXTURE);
    Ok(())
}

#[test]
fn doll_badges_prefer_the_neutral_portrait_then_the_item_icon() -> Result<()> {
    use serde_json::json;
    let fixture = crate::library::tests::Fixture::new();
    let publish = |path: &str, value| fixture.publish("base", path, value);
    let actor = crate::battle_enemy::rules::tests::fixture()?;
    let normals = crate::battle_normal::document::Role::ALL
        .map(|role| (role, json!({"action":"battle/artes/guard","reach":[120,0]})));
    publish(
        "battle/party/test/party.jsonc",
        json!({
            "parts":[{"mesh":"body.glb"}], "victory":{"file":"victory.jsonc","costume":"default"}
        }),
    );
    publish(
        "battle/profiles/test/profile.jsonc",
        json!({
            "profile":actor.profile, "body_collider":actor.body_collider,
            "default_strategy":crate::battle_rules::Strategy::from_ids([1;3])?,
            "normal_attacks":BTreeMap::from(normals), "item_use_offset":[0,0,0],
            "casting_voices":{"default":{"chant_ticks":0,"fallback_ticks":0}},
            "contact_sound":"audio/sounds/hit"
        }),
    );
    publish(
        "audio/sounds/hit/sound.jsonc",
        json!({"kind":"effect","file":"hit.flac"}),
    );
    publish(
        "battle/artes/guard/action.jsonc",
        json!({
            "execution":{"kind":"martial","duration":1,"recovery":1,"events":[]}
        }),
    );
    publish(
        "battle/artes/guard/arte.jsonc",
        json!({"action":"battle/artes/guard","rules":{}}),
    );
    publish("ex-skills/test/skill.jsonc", json!({}));
    let key = crate::items::Key::new("items/doll")?;
    let skills = ["ex-skills/test"; 4];
    publish(
        &key.entry_path(),
        json!({
            "category": "doll", "stack_limit": 1,
            "icon": {"image":"ui/item.ktx2","size":[32,16],"rect":[0,0,8,8]},
            "properties": {"battle_form": {
                "portrait": {"image":"ui/face.ktx2","size":[64,256]},
                "model":"battle/party/test", "profile":"battle/profiles/test",
                "artes":["battle/artes/guard"], "guard":"battle/artes/guard",
                "normal_combo_limit":3, "shortcuts":[null,null,null,null],
                "ex_skills":{"name":"Test","initial":skills,
                    "board":{"levels":[skills,skills,skills,skills],"compounds":{}}}
            }}
        }),
    );
    let library = fixture.open(&[])?;
    let image = resonance_asset_writer::ktx2::encode_rgba8(32, 16, &[255; 32 * 16 * 4])?;
    let mut corrupt = image.clone();
    let offset = u64::from_le_bytes(image[80..88].try_into()?) as usize;
    corrupt[offset] ^= 0xff; // Damage the compressed payload but leave its header intact.
    let strict = Diagnostics::new(true);
    let mut menu = MenuArt::decode(&serde_json::to_vec(&document())?, &strict)?;
    menu.prepare_resources(|_| Ok(&image), &library, &strict)?;
    let (rect, portrait) = menu.sprites.doll_portraits[&key];
    assert_eq!(rect, [0, 0, 64, 64]);
    assert_eq!(menu.texture(portrait)?.path, "ui/face.ktx2");

    let read = |path: &str| {
        Ok(if path == "ui/face.ktx2" {
            &corrupt
        } else {
            &image
        })
    };
    assert!(
        menu.clone()
            .prepare_resources(read, &library, &strict)
            .is_err()
    );
    menu.prepare_resources(read, &library, &Diagnostics::default())?;
    let icon = menu.sprite_with_texture(Sprite::ItemImages, 1)?.unwrap();
    assert_eq!(menu.sprites.doll_portraits[&key], icon);

    menu.prepare_resources(|_| Ok(&corrupt), &library, &Diagnostics::default())?;
    assert!(menu.sprites.doll_portraits.is_empty());
    assert_eq!(menu.sprite_with_texture(Sprite::ItemImages, 1)?, Some(icon));
    Ok(())
}

#[test]
fn menu_patch_edits_typed_images_and_preserves_inherited_draw_slots() -> Result<()> {
    let f = crate::library::tests::Fixture::new();
    f.publish("base", "ui/menu.jsonc", document());
    f.write(
        "mod/ui/menu.patch.sym",
        br#"
        script assets; use assets::MenuArt;
        pub fn patch(original: MenuArt) -> MenuArt {
            let mut menu = original;
            menu.patterns[1].image = "ui/new-pattern.ktx2";
            menu.images["icons"].size[0] = 64;
            menu.sprites.number_colors["normal"] = MenuArt::Gradient::Solid([5, 8, 13, 255]);
            return menu;
        }
    "#,
    );
    let library = f.open(&["mod"])?;
    let art = library.document::<MenuArt>("ui/menu.jsonc")?;
    assert_eq!(art.texture(46)?.path, "ui/new-pattern.ktx2");
    assert_eq!(art.texture(45)?.path, "ui/pattern.ktx2");
    assert_eq!(art.texture(MenuArt::ATLAS_TEXTURE)?.width, 64);
    assert_eq!(art.sprites.number_colors[12], [[5, 8, 13, 255]; 2]);
    assert_eq!(art.sprite(Sprite::Buttons, 0)?, [0, 0, 8, 8]);
    Ok(())
}
