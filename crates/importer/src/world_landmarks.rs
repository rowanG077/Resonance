//! Travel locations are the single shared source for maps, shops and guideposts.
use crate::prelude::*;
use crate::world::{double, float};
use resonance_content::{
    menu_data::{
        document::unique_name,
        world_map::{Shop, ShopKey, document::Document},
    },
    overworld::{
        EntryOverride, EntryPlacement, FlightFloor, Guidepost, Interaction, Landmark, Landmarks,
        Marker, Mount, ShipCameraClearance, ShopVariant, World, document,
        landmarks::{self, AirborneContact, LocationEvent},
    },
    resources::Catalogue,
};
use std::num::NonZeroU16;

const LOCATIONS: [(u32, usize); 2] = [(0x8b7700, 100), (0x8b7ed0, 83)];

fn labels() -> Result<BTreeMap<u16, String>> {
    let mut labels =
        serde_json::from_str::<BTreeMap<u16, String>>(include_str!("world-location-labels.json"))?;
    // Steam uses a "#" placeholder and a Japanese internal name here.
    labels.insert(282, "Unassigned location 282".into());
    labels.insert(304, "Flying Dragon".into());
    Ok(labels)
}

type Locations = BTreeMap<u16, Landmark>;
fn landmark(landmarks: &mut Locations, id: u16) -> Result<&mut Landmark> {
    lookup!(mut landmarks[&id] => "missing landmark {id}")
}
fn shop_list(image: &PeImage, at: u32, shops: &NativeBindings<Shop>) -> Result<Vec<ShopKey>> {
    if at == 0 {
        return Ok(Vec::new());
    }
    native!(pe image; count: size @ at =>
        count <= symphonia_constants::NATIVE_SHOP_COUNT, "invalid shop-list length");
    native!(values = image.slice(at + 1, count)? =>
        values.iter().all(|&id| usize::from(id) < symphonia_constants::NATIVE_SHOP_COUNT),
        "invalid shop ID");
    read_rows(values.iter(), |&id| shops.target(u32::from(id)).cloned())
}

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let library = job.output;
    let menu = job.source.menu()?;
    let image = menu.image;
    let inventory = menu.directory(0x8b943c)?;
    let rows = menu
        .image
        .rows::<48>(0x8b8950, symphonia_constants::NATIVE_SHOP_COUNT)?;
    let shops = crate::menu_catalogues::merchants(
        &menu,
        library,
        rows,
        0x8b9484,
        21,
        None,
        |name, stock| {
            let stock = read_rows(stock, |id| crate::items::source_key(u32::from(id)))?;
            Ok(Shop {
                name,
                stock: output::ordered(stock)?,
                // Steam records the selected shop directly.
                visits: Default::default(),
            })
        },
    )?;
    let mut keys = NativeBindings::default();
    let labels = labels()?;
    let english = menu.word(0x8b9500)?;
    let names = menu.directory(0x8b94fc)?;
    let mut landmarks = Locations::new();
    for (world, (address, count)) in LOCATIONS.into_iter().enumerate() {
        let mut used = BTreeMap::new();
        let continent = ["sylvarant", "tethe-alla"][world];
        native!(rows = image.rows::<20>(address, count)? =>
            word(&rows[count - 1], 0)? == u32::MAX, "missing Steam landmark terminator");
        for (index, row) in rows.iter().enumerate().skip(1).take(count - 2) {
            let name_id = word(row, 16)?;
            let id = (world * 256 + index) as u16;
            // Keep resource names stable even for locations with blank regional captions.
            let fallback = menu.caption(english, name_id)?;
            let slug = unique_name(labels.get(&id).unwrap_or(&fallback), &used);
            let owner = landmarks::Key::new(format!("world/locations/{continent}/{slug}"))?;
            keys.bind(u32::from(id), owner)?;
            used.insert(slug, ());
            let mut name = menu.caption(names, name_id)?;
            if name.is_empty() {
                name = fallback;
            }
            (!name.is_empty()).require_with(|| format!("Steam landmark {id} has no name"))?;
            let height = f32::from_bits(word(row, 8)?);
            landmarks.insert(
                id,
                Landmark {
                    world: World::try_from(world as u8)?,
                    order: index as i32,
                    event: Some(LocationEvent::Native {
                        selector: u32::from(id),
                    }),
                    portal_to: match id {
                        15 => Some(World::TetheAlla),
                        271 => Some(World::Sylvarant),
                        _ => None,
                    },
                    airborne: match id {
                        24 | 280 => Some(AirborneContact::Always),
                        304 => Some(AirborneContact::Height { tolerance: 200. }),
                        _ => None,
                    },
                    battle: (id == 94)
                        .then(|| {
                            sandworm_battle(job.source.encounters()?.bindings.target(96)?.clone())
                        })
                        .transpose()?,
                    position: [word(row, 0)? as i32 as f32, word(row, 4)? as i32 as f32],
                    height: (height != 0.).then_some(if height == 0.01 { 0. } else { height }),
                    radius: f32::from(half(row, 12)?),
                    // Bit 0 controls menu visibility. The remaining bits
                    // select the interaction on contact.
                    interaction: match row[14] >> 1 {
                        0 => Interaction::Disabled,
                        1 => Interaction::Active,
                        2 => Interaction::Blocked,
                        other => bail!("unsupported Steam landmark interaction {other}"),
                    },
                    marker: match row[15] {
                        0 => Marker::None,
                        id @ 1..=17 => Marker::Model(crate::world::marker_key(world, id)?),
                        0xfe => Marker::FieldPoint,
                        0xff => Marker::Unmodeled,
                        other => bail!("unsupported Steam landmark marker {other}"),
                    },
                    map_listed: row[14] & 1 != 0,
                    visit_alias: matches!(id, 43 | 44)
                        .then(|| keys.target(7).cloned())
                        .transpose()?,
                    shops: if index < 11 {
                        shop_list(
                            image,
                            image.word(0x8b95a0 + (world as u32 * 11 + index as u32) * 4)?,
                            &shops,
                        )?
                    } else {
                        Vec::new()
                    },
                    shop_variants: Vec::new(),
                    flight_floor: None,
                    reward_item: None,
                    required_character: None,
                    guidepost: None,
                    automatic: name.starts_with('*'),
                    name: labels.get(&id).cloned().unwrap_or(name),
                    entry_overrides: Vec::new(),
                    ship_camera_clearance: None,
                },
            );
        }
    }
    for (id, item) in pairs(image, 0x8b8558)? {
        landmark(&mut landmarks, id)?.reward_item =
            Some(crate::items::source_key(u32::from(item))?);
    }
    for (id, member) in pairs(image, 0x8b85b0)? {
        landmark(&mut landmarks, id)?.required_character = Some(authoring::source_key(
            symphonia_constants::PartyCharacterId::try_from(u8::try_from(member)?)?,
        )?);
    }
    for (id, global, at_least, before, after) in [
        (7, 62, 500_000, 0x8b9534, 0x8b9538),
        (8, 19, 301, 0x8b953c, 0x8b9540),
        (262, 16, 0x014fc8f0, 0x8b955c, 0x8b9560),
    ] {
        let entry = landmark(&mut landmarks, id)?;
        entry.shops = shop_list(image, before, &shops)?;
        entry.shop_variants.push(ShopVariant {
            global,
            at_least,
            shops: shop_list(image, after, &shops)?,
        });
    }
    entries(image, &mut landmarks)?;
    for (id, margin, height, active_only) in [
        (23, 0x882b60, 0x882e64, true),
        (25, 0x882b60, 0x882e64, true),
        (266, 0x882a78, 0x88332c, true),
        (274, 0x882b60, 0x88332c, false),
    ] {
        landmark(&mut landmarks, id)?.flight_floor = Some(FlightFloor {
            margin: double(image, margin)?,
            height: float(image, height)?,
            active_only,
        });
    }

    // Exire has its own clearance settings for the ship camera.
    landmark(&mut landmarks, 266)?.ship_camera_clearance = Some(ShipCameraClearance {
        near_margin: double(image, 0x882a78)?,
        far_margin: double(image, 0x883318)?,
        height: double(image, 0x883310)?,
    });
    let names = menu.directory(0x8df978)?;
    let rows = image.rows::<12>(0x8dfa00, 13)?;
    (rows[12] == [0; 12]).require("missing Steam guidepost terminator")?;
    for row in &rows[..12] {
        let flags = [half(row, 6)?, half(row, 8)?, half(row, 10)?];
        let post = Guidepost {
            name: menu.caption(names, word(row, 0)?)?,
            discovery_flag: NonZeroU16::new(flags[0])
                .context("missing guidepost discovery flag")?,
            unlock_flags: flags[1..]
                .iter()
                .filter_map(|&flag| NonZeroU16::new(flag))
                .collect(),
        };
        post.validate()?;
        landmark(&mut landmarks, half(row, 4)?)?
            .guidepost
            .replace(post)
            .is_none()
            .require("duplicate guidepost")?;
    }
    let catalogue = Catalogue::new(read_rows(landmarks, |(id, landmark)| {
        Ok((keys.target(u32::from(id))?.clone(), landmark))
    })?)?;
    let landmarks = Landmarks::from_catalogue(&catalogue)?;
    for location in landmarks.worlds.into_iter().flatten() {
        library.publish(&location.key, &location.definition)?;
    }
    library.save(document::LOCATIONS, &keys)?;
    let fields = job.source.fields()?;
    let mut field_locations = BTreeMap::new();
    for (id, name) in fields.keys.iter() {
        (id < 554).require_with(|| format!("field {id} has no native phase row"))?;
        let location = half(fields.row(id)?, 6)?;
        if !matches!(location, 0 | 0x100 | 0x200) {
            field_locations.insert(name.clone(), keys.target(u32::from(location))?.clone());
        }
    }
    let document = Document {
        names: serde_json::json!([menu.caption(inventory, 1)?, menu.caption(inventory, 2)?]),
        field_locations,
    };
    library.save("bindings/shops.jsonc", &shops)?;
    library.save("game/menu/world-map.jsonc", &document)
}

fn pairs(image: &PeImage, address: u32) -> Result<BTreeMap<u16, u16>> {
    let mut pairs = BTreeMap::new();
    for index in 0..64 {
        let row = image.slice(address + index * 4, 4)?;
        let location = half(row, 0)?;
        if location == 0 {
            return Ok(pairs);
        }
        declare!(pairs, location => half(row, 2)?, "duplicate Steam landmark handler");
    }
    bail!("unterminated Steam landmark handlers")
}

fn entries(image: &PeImage, landmarks: &mut Locations) -> Result<()> {
    // Field returns use the same normalized map and heading units
    // as ordinary transfers for fixed coordinates and saved angles.
    let immediate = |at| -> Result<f32> { Ok(image.word(at)? as f32) };
    for (id, direction, x, y, heading, camera) in [
        (2, Some(6), 0x4b16b2, 0x4b16bc, 0x4b16cc, 0x4b16d6),
        (280, None, 0x4b1760, 0x4b176a, 0x4b177a, 0x4b1784),
    ] {
        landmark(landmarks, id)?
            .entry_overrides
            .push(EntryOverride {
                direction,
                placement: EntryPlacement::Fixed {
                    position: [immediate(x)?, immediate(y)?, 0.],
                },
                mount: None,
                heading: Some(immediate(heading)? / double(image, 0x882cf8)?),
                camera_yaw: Some(f32::from(image.byte(camera)?) / double(image, 0x882cf0)?),
            });
    }
    landmark(landmarks, 264)?
        .entry_overrides
        .push(EntryOverride {
            direction: None,
            placement: EntryPlacement::Perimeter {
                allow_disabled: true,
            },
            mount: Some(Mount::Ship),
            heading: None,
            camera_yaw: None,
        });
    for (id, height) in [(266, float(image, 0x8834b0)?.trunc() / 100.), (304, 0.)] {
        landmark(landmarks, id)?
            .entry_overrides
            .push(EntryOverride {
                direction: None,
                placement: EntryPlacement::LandmarkCenter { height },
                mount: Some(Mount::Rheairds),
                heading: Some(0.),
                camera_yaw: Some(0.),
            });
    }
    Ok(())
}

pub fn sandworm_battle(
    formation: resonance_content::battle_rules::FormationKey,
) -> Result<resonance_content::overworld::landmarks::LocationBattle> {
    use symphonia_constants::{ItemId, StoryFlag};
    Ok(resonance_content::overworld::landmarks::LocationBattle {
        formation,
        arena: crate::world::encounters::arena_key(5)?,
        reward: Some(crate::items::source_key(u32::from(
            ItemId::SoulEater.raw(),
        ))?),
        flags: vec![
            StoryFlag::SandWormSoulEaterRewardReceived.raw(),
            StoryFlag::SoulEaterDevilsArmObtained.raw(),
        ],
    })
}
