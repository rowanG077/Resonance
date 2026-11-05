//! Travel locations are the single shared source for maps, shops and guideposts.
use crate::authoring;
use crate::{
    output, pe,
    source::Source,
    text,
    world::{double, float},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    menu_data::world_map::{Shop, ShopKey},
    overworld::{
        EntryOverride, EntryPlacement, FlightFloor, Guidepost, Interaction, Landmark, Landmarks,
        Marker, Mount, ShipCameraClearance, ShopVariant, World, document,
        landmarks::{self, AirborneContact, LocationEvent},
    },
    resources::{Catalogue, NativeBindings},
};
use std::{collections::BTreeMap, num::NonZeroU16, path::Path};

const LOCATIONS: [(u32, usize); 2] = [(0x8b7700, 100), (0x8b7ed0, 83)];

fn labels() -> Result<BTreeMap<u16, String>> {
    let mut labels =
        serde_json::from_str::<BTreeMap<u16, String>>(include_str!("world-location-labels.json"))?;
    // Steam uses a "#" placeholder and a Japanese internal name here.
    labels.insert(282, "Unassigned location 282".into());
    labels.insert(304, "Flying Dragon".into());
    Ok(labels)
}

/// Resource names use the English directory regardless of the selected language.
/// The displayed names and guideposts still come from the localized tables.
pub(crate) fn bindings(image: &pe::Image, bank: &text::Bank) -> Result<NativeBindings<Landmark>> {
    let labels = labels()?;
    let names = image.word(0x8b9500)?;
    let mut keys = BTreeMap::new();
    for (world, (address, count)) in LOCATIONS.into_iter().enumerate() {
        let mut used = BTreeMap::new();
        for (index, row) in image
            .slice(address, count * 20)?
            .chunks_exact(20)
            .enumerate()
            .skip(1)
            .take(count - 2)
        {
            let id = (world * 256 + index) as u16;
            let name = if let Some(name) = labels.get(&id) {
                name.clone()
            } else {
                let at = names + pe::word(row, 16)? * 4;
                bank.menu(image.word(at)?, encoding_rs::WINDOWS_1252)?
            };
            let name = resonance_content::menu_data::document::unique_name(&name, &used);
            used.insert(name.clone(), ());
            let continent = ["sylvarant", "tethe-alla"][world];
            keys.insert(
                u32::from(id),
                landmarks::Key::new(format!("world/locations/{continent}/{name}"))?,
            );
        }
    }
    NativeBindings::new(keys)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let bank = source.text()?;
    let keys = bindings(image, bank)?;
    let landmarks = read(image, bank, source, library, &keys)?;
    for location in landmarks.worlds.into_iter().flatten() {
        crate::output::resource(library, &location.key, &location.definition)?;
    }
    output::json(&library.join(document::LOCATIONS), &keys)
}

type Locations = BTreeMap<u16, Landmark>;
fn landmark(landmarks: &mut Locations, id: u16) -> Result<&mut Landmark> {
    landmarks
        .get_mut(&id)
        .with_context(|| format!("missing landmark {id}"))
}
fn shop_list(image: &pe::Image, at: u32, shops: &NativeBindings<Shop>) -> Result<Vec<ShopKey>> {
    if at == 0 {
        return Ok(Vec::new());
    }
    let count = usize::from(image.byte(at)?);
    ensure!(
        count <= symphonia_constants::NATIVE_SHOP_COUNT,
        "invalid shop-list length"
    );
    let values = image.slice(at + 1, count)?;
    ensure!(
        values
            .iter()
            .all(|&id| usize::from(id) < symphonia_constants::NATIVE_SHOP_COUNT),
        "invalid shop ID"
    );
    values
        .iter()
        .map(|&id| shops.target(u32::from(id)).cloned())
        .collect()
}

fn read(
    image: &pe::Image,
    bank: &text::Bank,
    source: &Source,
    library: &Path,
    keys: &NativeBindings<Landmark>,
) -> Result<Landmarks> {
    let labels = labels()?;
    let shops = authoring::read_json(library, "bindings/shops.jsonc")?;
    let slot = source.language.slot();
    let caption = |directory, index| {
        bank.menu(
            image.word(directory + index * 4)?,
            encoding_rs::WINDOWS_1252,
        )
    };
    let names = image.word(0x8b94fc + slot * 4)?;
    let mut landmarks = Locations::new();
    for (world, (address, count)) in LOCATIONS.into_iter().enumerate() {
        let rows = image.slice(address, count * 20)?;
        ensure!(
            pe::word(rows, (count - 1) * 20)? == u32::MAX,
            "missing Steam landmark terminator"
        );
        for (index, row) in rows.chunks_exact(20).enumerate().skip(1).take(count - 2) {
            let name_id = pe::word(row, 16)?;
            let mut name = caption(names, name_id)?;
            // Several unlisted locations have blank Western translations.
            // Retain their shipped English name in the shared landmark entry.
            if name.is_empty() {
                name = caption(image.word(0x8b9500)?, name_id)?;
            }
            ensure!(
                !name.is_empty(),
                "Steam landmark {} has no name",
                world * 256 + index
            );
            let height = f32::from_bits(pe::word(row, 8)?);
            let id = (world * 256 + index) as u16;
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
                            sandworm_battle(
                                crate::formations::source_bindings(source)?
                                    .target(96)?
                                    .clone(),
                            )
                        })
                        .transpose()?,
                    position: [
                        pe::word(row, 0)? as i32 as f32,
                        pe::word(row, 4)? as i32 as f32,
                    ],
                    height: (height != 0.).then_some(if height == 0.01 { 0. } else { height }),
                    radius: f32::from(pe::half(row, 12)?),
                    // Bit 0 controls menu visibility. The remaining bits
                    // select the interaction on contact.
                    interaction: match row[14] >> 1 {
                        0 => Interaction::Disabled,
                        1 => Interaction::Active,
                        2 => Interaction::Blocked,
                        other => anyhow::bail!("unsupported Steam landmark interaction {other}"),
                    },
                    marker: match row[15] {
                        0 => Marker::None,
                        id @ 1..=17 => Marker::Model(crate::world::marker_key(world, id)?),
                        0xfe => Marker::FieldPoint,
                        0xff => Marker::Unmodeled,
                        other => anyhow::bail!("unsupported Steam landmark marker {other}"),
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
        (23, double(image, 0x882b60)?, float(image, 0x882e64)?, true),
        (25, double(image, 0x882b60)?, float(image, 0x882e64)?, true),
        (266, double(image, 0x882a78)?, float(image, 0x88332c)?, true),
        (
            274,
            double(image, 0x882b60)?,
            float(image, 0x88332c)?,
            false,
        ),
    ] {
        landmark(&mut landmarks, id)?.flight_floor = Some(FlightFloor {
            margin,
            height,
            active_only,
        });
    }

    // Exire has its own clearance settings for the ship camera.
    landmark(&mut landmarks, 266)?.ship_camera_clearance = Some(ShipCameraClearance {
        near_margin: double(image, 0x882a78)?,
        far_margin: double(image, 0x883318)?,
        height: double(image, 0x883310)?,
    });
    let names = image.word(0x8df978 + slot * 4)?;
    let rows = image.slice(0x8dfa00, 13 * 12)?;
    ensure!(
        rows[12 * 12..] == [0; 12],
        "missing Steam guidepost terminator"
    );
    for row in rows[..12 * 12].chunks_exact(12) {
        let flags = [pe::half(row, 6)?, pe::half(row, 8)?, pe::half(row, 10)?];
        let post = Guidepost {
            name: caption(names, pe::word(row, 0)?)?,
            discovery_flag: NonZeroU16::new(flags[0])
                .context("missing guidepost discovery flag")?,
            unlock_flags: flags[1..]
                .iter()
                .filter_map(|&flag| NonZeroU16::new(flag))
                .collect(),
        };
        post.validate()?;
        ensure!(
            landmark(&mut landmarks, pe::half(row, 4)?)?
                .guidepost
                .replace(post)
                .is_none(),
            "duplicate guidepost"
        );
    }
    let catalogue = Catalogue::new(
        landmarks
            .into_iter()
            .map(|(id, landmark)| Ok((keys.target(u32::from(id))?.clone(), landmark)))
            .collect::<Result<Vec<_>>>()?,
    )?;
    Landmarks::from_catalogue(&catalogue)
}

fn pairs(image: &pe::Image, address: u32) -> Result<BTreeMap<u16, u16>> {
    let mut pairs = BTreeMap::new();
    for index in 0..64 {
        let row = image.slice(address + index * 4, 4)?;
        let location = pe::half(row, 0)?;
        if location == 0 {
            return Ok(pairs);
        }
        ensure!(
            pairs.insert(location, pe::half(row, 2)?).is_none(),
            "duplicate Steam landmark handler"
        );
    }
    anyhow::bail!("unterminated Steam landmark handlers")
}

fn entries(image: &pe::Image, landmarks: &mut Locations) -> Result<()> {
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
        arena: crate::world_encounters::arena_key(5)?,
        reward: Some(crate::items::source_key(u32::from(
            ItemId::SoulEater.raw(),
        ))?),
        flags: vec![
            StoryFlag::SandWormSoulEaterRewardReceived.raw(),
            StoryFlag::SoulEaterDevilsArmObtained.raw(),
        ],
    })
}
