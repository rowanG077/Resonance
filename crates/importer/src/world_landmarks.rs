//! Native world locations and controller rules directly into editable landmarks.
use crate::{dol, rel::Rel, text};
use anyhow::{Context, Result, ensure};
use resonance_content::overworld::{
    EntryOverride, EntryPlacement, FlightFloor, Guidepost, Interaction, Landmark, Landmarks,
    Marker, Mount, ShipCameraClearance, ShopVariant, World,
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, num::NonZeroU16, path::Path};
use symphonia_constants::NATIVE_SHOP_COUNT;

const LOCATIONS: [(u32, usize); 2] = [(0x8026ae80, 100), (0x8026b650, 83)];
const WORLD_TABLES: u32 = 0x8035a1c8;
const SHOP_BINDINGS: u32 = 0x80227f00;
const REWARDS: u32 = 0x8026bccc;
const REQUIREMENTS: u32 = 0x8026bd24;

#[derive(Deserialize)]
struct EntryRecipes {
    provenance: String,
    entries: BTreeMap<u16, EntrySource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntrySource {
    direction: Option<u8>,
    placement: EntryPlacement,
    mount: Option<Mount>,
    height_offset: Option<usize>,
    heading_offset: Option<usize>,
    camera_yaw_offset: Option<usize>,
}

fn float(bytes: &[u8], at: usize) -> Result<f32> {
    Ok(f32::from_bits(dol::u32(bytes, at)?))
}

fn rel_float(rel: &Rel, at: usize) -> Result<f32> {
    float(rel.slice(5, at, 4)?, 0)
}

fn list(
    exe: &[u8],
    address: u32,
    shops: &resonance_content::resources::NativeBindings<
        resonance_content::menu_data::world_map::Shop,
    >,
) -> Result<Option<Vec<resonance_content::menu_data::world_map::ShopKey>>> {
    if address == 0 {
        return Ok(None);
    }
    let count = dol::slice(exe, address, 1)?[0] as usize;
    ensure!(
        count <= NATIVE_SHOP_COUNT,
        "world shop list exceeds catalogue"
    );
    let values = dol::slice(exe, address, count + 1)?[1..].to_vec();
    ensure!(
        values.iter().all(|&id| usize::from(id) < NATIVE_SHOP_COUNT),
        "invalid world shop ID"
    );
    Ok(Some(
        values
            .into_iter()
            .map(|id| shops.target(u32::from(id)).cloned())
            .collect::<Result<_>>()?,
    ))
}

type Locations = BTreeMap<u16, Landmark>;
fn landmark(landmarks: &mut Locations, id: u16) -> Result<&mut Landmark> {
    landmarks
        .get_mut(&id)
        .with_context(|| format!("missing native world location {id}"))
}

/// One source-name projection reused by location publication and field/UI adapters.
pub(crate) fn source_bindings(
    exe: &[u8],
) -> Result<resonance_content::resources::NativeBindings<Landmark>> {
    let labels: BTreeMap<u16, String> =
        serde_json::from_str(include_str!("world-location-labels.json"))?;
    let mut result = BTreeMap::new();
    for (world, (address, count)) in LOCATIONS.into_iter().enumerate() {
        let mut names = BTreeMap::new();
        for (index, row) in dol::slice(exe, address, count * 20)?
            .chunks_exact(20)
            .enumerate()
            .skip(1)
        {
            if dol::u32(row, 0)? == u32::MAX || dol::u32(row, 4)? == u32::MAX {
                break;
            }
            let id = (world * 256 + index) as u16;
            let caption = labels
                .get(&id)
                .cloned()
                .unwrap_or(text::string(exe, dol::u32(row, 16)?)?);
            let name = resonance_content::menu_data::document::unique_name(&caption, &names);
            names.insert(name.clone(), ());
            result.insert(
                u32::from(id),
                resonance_content::overworld::landmarks::Key::new(format!(
                    "world/locations/{}/{name}",
                    ["sylvarant", "tethe-alla"][world]
                ))?,
            );
        }
    }
    resonance_content::resources::NativeBindings::new(result)
}

fn native_locations(
    exe: &[u8],
    library: &Path,
    extracted: &Path,
    keys: &resonance_content::resources::NativeBindings<Landmark>,
) -> Result<Locations> {
    let shop_bindings = crate::authoring::read_json(library, "bindings/shops.jsonc")?;
    let formations = crate::battle_formations::source_bindings(extracted)?;
    let mut locations = BTreeMap::new();
    for world in 0..2 {
        let address = dol::u32(dol::slice(exe, WORLD_TABLES + world as u32 * 4, 4)?, 0)?;
        ensure!(
            address == LOCATIONS[world].0,
            "unknown world location table"
        );
        let rows: Vec<_> = dol::slice(exe, address, LOCATIONS[world].1 * 20)?
            .chunks_exact(20)
            .collect();
        ensure!(
            rows.last().is_some_and(|row| {
                [dol::u32(row, 0).ok(), dol::u32(row, 4).ok()].contains(&Some(u32::MAX))
            }),
            "missing world location terminator"
        );
        for (index, row) in rows.into_iter().enumerate().skip(1) {
            let x = dol::u32(row, 0)? as i32;
            let z = dol::u32(row, 4)? as i32;
            if x == -1 || z == -1 {
                break;
            }
            let id = (world * 256 + index) as u16;
            let name = text::string(exe, dol::u32(row, 16)?)?;
            let shop_address = if index < 11 {
                dol::u32(
                    dol::slice(exe, SHOP_BINDINGS + (world * 44 + index * 4) as u32, 4)?,
                    0,
                )?
            } else {
                0
            };
            let mut shops = list(exe, shop_address, &shop_bindings)?.unwrap_or_default();
            let mut shop_variants = Vec::new();
            let variant = match id {
                7 => Some((62, 500_000, 0x8035a190, 0x8035a194)),
                8 => Some((19, 301, 0x8035a198, 0x8035a19c)),
                262 => Some((16, 22_006_000, 0x8035a1b8, 0x8035a1bc)),
                _ => None,
            };
            if let Some((global, at_least, before, after)) = variant {
                shops = list(exe, before, &shop_bindings)?.context("missing before-stock list")?;
                shop_variants.push(ShopVariant {
                    global,
                    at_least,
                    shops: list(exe, after, &shop_bindings)?.context("missing after-stock list")?,
                });
            }
            let interaction = match row[14] & 0x7f {
                0 => Interaction::Disabled,
                1 => Interaction::Active,
                2 => Interaction::Blocked,
                value => anyhow::bail!("unknown world interaction {value}"),
            };
            let marker = match row[15] {
                0 => Marker::None,
                id @ 1..=17 => Marker::Model(crate::world_markers::source_key(world, id)?),
                0xfe => Marker::FieldPoint,
                0xff => Marker::Unmodeled,
                value => anyhow::bail!("unknown world marker {value}"),
            };
            let elevation = float(row, 8)?;
            locations.insert(
                id,
                Landmark {
                    world: World::try_from(world as u8)?,
                    order: index as i32,
                    name: name.clone(),
                    position: [x as f32, z as f32],
                    height: if elevation == 0. {
                        None
                    } else if elevation == 0.01 {
                        Some(0.)
                    } else {
                        Some(elevation)
                    },
                    radius: dol::u16(row, 12)? as f32,
                    interaction,
                    marker,
                    map_listed: row[14] & 0x80 != 0,
                    visit_alias: matches!(id, 43 | 44)
                        .then(|| keys.target(7).cloned())
                        .transpose()?,
                    shops,
                    shop_variants,
                    automatic: name.starts_with('*'),
                    event: Some(
                        resonance_content::overworld::landmarks::LocationEvent::Native {
                            selector: u32::from(id),
                        },
                    ),
                    portal_to: match id {
                        15 => Some(World::TetheAlla),
                        271 => Some(World::Sylvarant),
                        _ => None,
                    },
                    battle: (id == 94)
                        .then(|| -> Result<_> {
                            Ok(resonance_content::overworld::landmarks::LocationBattle {
                                formation: formations.target(96)?.clone(),
                                arena: crate::battle_stages::source_key(5)?,
                                reward: Some(crate::items::source_key(u32::from(
                                    symphonia_constants::ItemId::SoulEater.raw(),
                                ))?),
                                flags: vec![
                                    symphonia_constants::StoryFlag::SandWormSoulEaterRewardReceived
                                        .raw(),
                                    symphonia_constants::StoryFlag::SoulEaterDevilsArmObtained
                                        .raw(),
                                ],
                            })
                        })
                        .transpose()?,
                    airborne: match id {
                        24 | 280 => {
                            Some(resonance_content::overworld::landmarks::AirborneContact::Always)
                        }
                        304 => Some(
                            resonance_content::overworld::landmarks::AirborneContact::Height {
                                tolerance: 200.,
                            },
                        ),
                        _ => None,
                    },
                    ship_camera_clearance: None,
                    flight_floor: None,
                    entry_overrides: Vec::new(),
                    reward_item: None,
                    required_character: None,
                    guidepost: None,
                },
            );
        }
    }
    let mut result = locations;
    for row in dol::slice(exe, REWARDS, 22 * 4)?.chunks_exact(4) {
        let id = dol::u16(row, 0)?;
        if id == 0 {
            break;
        }
        ensure!(
            landmark(&mut result, id)?
                .reward_item
                .replace(crate::authoring::native_key(
                    library,
                    "bindings/items.jsonc",
                    u32::from(dol::u16(row, 2)?)
                )?)
                .is_none(),
            "duplicate world reward"
        );
    }
    for row in dol::slice(exe, REQUIREMENTS, 43 * 4)?.chunks_exact(4) {
        let id = dol::u16(row, 0)?;
        if id == 0 {
            break;
        }
        let character = crate::authoring::native_key(
            library,
            "bindings/characters.jsonc",
            u32::from(dol::u16(row, 2)?),
        )?;
        ensure!(
            landmark(&mut result, id)?
                .required_character
                .replace(character)
                .is_none(),
            "duplicate world party requirement"
        );
    }
    Ok(result)
}

fn controller_rules(landmarks: &mut Locations, rel: &Rel) -> Result<()> {
    landmark(landmarks, 266)?.ship_camera_clearance = Some(ShipCameraClearance {
        near_margin: rel_float(rel, 0x954)?,
        far_margin: rel_float(rel, 0xb8c)?,
        height: f64::from_be_bytes(rel.slice(5, 0xb90, 8)?.try_into()?) as f32,
    });
    for (id, margin, height, active_only) in [
        (23, 0x960, 0xa94, true),
        (25, 0x960, 0xa94, true),
        (266, 0x954, 0xa8c, true),
        (274, 0x960, 0xa8c, false),
    ] {
        landmark(landmarks, id)?.flight_floor = Some(FlightFloor {
            margin: rel_float(rel, margin)?,
            height: rel_float(rel, height)?,
            active_only,
        });
    }
    let recipes: EntryRecipes = serde_json::from_str(include_str!("world-entries.json"))?;
    ensure!(
        !recipes.provenance.is_empty(),
        "missing world entry provenance"
    );
    let heading_scale = rel_float(rel, 0x958)?;
    let camera_scale = rel_float(rel, 0xa0c)?;
    ensure!(
        heading_scale > 0. && camera_scale > 0.,
        "invalid saved entry angle scales"
    );
    for (id, source) in recipes.entries {
        let mut placement = source.placement;
        if let Some(offset) = source.height_offset {
            let EntryPlacement::LandmarkCenter { height } = &mut placement else {
                anyhow::bail!("height constant needs landmark center placement");
            };
            *height = rel_float(rel, offset)?.trunc() / 100.;
        }
        let rule = EntryOverride {
            direction: source.direction,
            placement,
            mount: source.mount,
            heading: source
                .heading_offset
                .map(|at| -> Result<f32> { Ok(rel_float(rel, at)?.trunc() / heading_scale) })
                .transpose()?,
            camera_yaw: source
                .camera_yaw_offset
                .map(|at| -> Result<f32> { Ok(rel_float(rel, at)?.trunc() / camera_scale) })
                .transpose()?,
        };
        rule.validate()?;
        landmark(landmarks, id)?.entry_overrides.push(rule);
    }
    let guideposts = rel.slice(6, 0x8c, 13 * 12)?;
    ensure!(
        guideposts[12 * 12..] == [0; 12],
        "invalid guidepost terminator"
    );
    ensure!(
        rel.pointers
            .range((6, 0x8c)..(6, 0x8c + 13 * 12))
            .all(|(&(section, at), _)| section == 6
                && (at - 0x8c) % 12 == 0
                && at < 0x8c + 12 * 12),
        "unexpected guidepost relocation"
    );
    for (index, row) in guideposts[..12 * 12].chunks_exact(12).enumerate() {
        let id = dol::u16(row, 4)?;
        let flags = [dol::u16(row, 6)?, dol::u16(row, 8)?, dol::u16(row, 10)?];
        ensure!(
            flags[0] != 0 && flags.iter().all(|&flag| flag < 4096),
            "invalid guidepost flags"
        );
        let (section, at) = rel.pointer(6, 0x8c + index * 12)?;
        let post = Guidepost {
            name: rel.text(section, at)?,
            discovery_flag: NonZeroU16::new(flags[0]).unwrap(),
            unlock_flags: flags[1..]
                .iter()
                .filter_map(|&flag| NonZeroU16::new(flag))
                .collect(),
        };
        post.validate()?;
        ensure!(
            landmark(landmarks, id)?.guidepost.replace(post).is_none(),
            "duplicate world guidepost"
        );
    }
    Ok(())
}

fn convert(
    exe: &[u8],
    module: Vec<u8>,
    library: &Path,
    extracted: &Path,
    keys: &resonance_content::resources::NativeBindings<Landmark>,
) -> Result<Landmarks> {
    let mut landmarks = native_locations(exe, library, extracted, keys)?;
    controller_rules(&mut landmarks, &Rel::read(module)?)?;
    let labels: BTreeMap<u16, String> =
        serde_json::from_str(include_str!("world-location-labels.json"))?;
    for (id, entry) in &mut landmarks {
        if let Some(name) = labels.get(id) {
            entry.name.clone_from(name);
        }
    }
    let catalogue = resonance_content::resources::Catalogue::new(
        landmarks
            .into_iter()
            .map(|(id, entry)| Ok((keys.target(u32::from(id))?.clone(), entry)))
            .collect::<Result<Vec<_>>>()?,
    )?;
    Landmarks::from_catalogue(&catalogue)
}

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let extracted = root.join("disc1");
    let exe = fs::read(extracted.join("sys/main.dol"))?;
    let keys = source_bindings(&exe)?;
    let locations = convert(
        &exe,
        fs::read(extracted.join("files/US_r_Top2field.rel"))?,
        library,
        root,
        &keys,
    )?;
    for location in locations.worlds.into_iter().flatten() {
        crate::output::resource(library, &location.key, &location.definition)?;
    }
    crate::output::json(&library.join("bindings/world-locations.jsonc"), &keys)
}
