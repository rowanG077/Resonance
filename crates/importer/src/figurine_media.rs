//! Figurine previews directly from the native catalogue and NPC model archive.
use crate::{
    character_models, compression, dol, field_core, native_archive, output, text, world_gpl,
    world_motion,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    SceneClip,
    model_preview::{ModelPreview, PreviewPart},
};
use std::{collections::BTreeSet, fs, path::Path};
use symphonia_constants::{FieldModelId, FigurineId};

const RECORDS: u32 = 0x8022_80c0;
const ARCHIVE: u32 = 0x801a_aa18;
const COUNT: usize = 288;
const STRIDE: usize = 80;

fn party_variant(id: u16) -> Option<(u8, u8)> {
    match id {
        0..=8 => Some((id as u8 + 1, 0)),
        10..=17 => Some(((id - 10) as u8 + 1, 1)),
        18..=25 => Some(((id - 18) as u8 + 1, 2)),
        26 => Some((9, 1)),
        27..=34 => Some(((id - 27) as u8 + 1, 4)),
        _ => None,
    }
}

/// The catalogue selects its body by NPC archive member. A few members use
/// the named field version of the character as their shared media owner.
fn shared_body(selector: u32) -> Option<&'static str> {
    if selector >> 16 != 2 {
        return None;
    }
    match selector {
        131114 => FieldModelId::MayorOfAsgard,
        131115 => FieldModelId::Harley,
        131116 => FieldModelId::Linar,
        131117 => FieldModelId::Aisha,
        131135 => FieldModelId::Koton,
        131185 => FieldModelId::MaidSylvarant,
        131208 => FieldModelId::Nova,
        131209 => FieldModelId::Alduin,
        131210 => FieldModelId::May,
        131282 => FieldModelId::Sarah,
        131353 => FieldModelId::Noishe,
        id => FieldModelId::try_from(id).ok()?,
    }
    .resource_name()
}

fn native_archive(extracted: &Path, exe: &[u8]) -> Result<Vec<u8>> {
    let name = dol::slice(exe, ARCHIVE, 12)?;
    let end = name
        .iter()
        .position(|&byte| byte == 0)
        .context("unterminated figurine archive name")?;
    let name = std::str::from_utf8(&name[..end])?;
    native_archive::read_named(&extracted.join("disc1/files"), name)
}

fn native_model<'a>(bank: &'a [u8], selector: u32) -> Result<&'a [u8]> {
    let index = (selector & 0xffff) as usize;
    ensure!(
        selector < 0x40000,
        "invalid figurine model selector {selector}"
    );
    native_archive::group_member(bank, index)?
        .with_context(|| format!("empty figurine model {index}"))
}

fn payload(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    for _ in 0..16 {
        if bytes.starts_with(b"MSCF") {
            bytes = compression::cabinet(&bytes)?;
            continue;
        }
        let wrapped = bytes.get(..9).and_then(|head| {
            if !matches!(head[0], 0 | 1 | 3) {
                return None;
            }
            let packed = u32::from_le_bytes(head[1..5].try_into().ok()?) as usize;
            let size = u32::from_le_bytes(head[5..9].try_into().ok()?) as usize;
            let end = 9usize.checked_add(packed)?;
            (size > 0
                && size <= 16 * 1024 * 1024
                && end <= bytes.len()
                && bytes.len() - end < 32
                && bytes[end..].iter().all(|&value| value == 0))
            .then_some(end)
        });
        if let Some(end) = wrapped {
            bytes = compression::decode(&bytes[..end])?;
        } else {
            return Ok(bytes);
        }
    }
    anyhow::bail!("figurine model compression nesting exceeds 16 levels")
}

fn first_motion(package: &[u8]) -> Result<Option<Vec<u8>>> {
    let count = dol::u32(package, 0)? as usize;
    for index in 2..count.saturating_sub(1) {
        if let Some(source) = field_core::optional_section(package, index)? {
            return Ok(Some(if dol::u32(source, 0)? == 0x007b_7960 {
                source.to_vec()
            } else {
                compression::decode(source)?
            }));
        }
    }
    Ok(None)
}

fn party_idle(library: &Path, character: u8, variant: u8) -> Result<Option<String>> {
    let key = character_models::source_key(character, variant)?;
    let model: resonance_content::field::document::Model =
        match crate::authoring::read_json(library, &key.entry_path()) {
            Ok(model) => model,
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
    let Some(idle) = model
        .parts
        .first()
        .and_then(|body| body.clips.iter().find(|clip| clip.resource_slot == 12))
    else {
        return Ok(None);
    };
    crate::authoring::read_document(library, &idle.motion)?;
    Ok(Some(idle.motion.clone()))
}

fn preview(
    id: u16,
    exe: &[u8],
    row: &[u8],
    package: &[u8],
    base: &str,
    shared: Option<&str>,
    library: &Path,
) -> Result<ModelPreview> {
    let body = field_core::optional_section(package, 0)?.context("figurine has no body")?;
    let outline = field_core::optional_section(package, 1)?;
    let motion = first_motion(package)?;
    let media = shared
        .map(|name| format!("models/field/{name}"))
        .unwrap_or_else(|| base.to_owned());
    let shared_model: Option<resonance_content::field::document::Model> = shared
        .map(|_| crate::authoring::read_json(library, &format!("{media}/model.jsonc")))
        .transpose()?;
    let own_media = shared.is_none();
    let party = party_variant(id);
    let mut parts: Vec<PreviewPart> = Vec::new();
    let mut animation_path: Option<String> = None;
    let mut body_motion: Option<Vec<u8>> = None;
    let mut selector = Vec::new();
    let mut rows = 0;
    for (index, source) in [Some(body), outline].into_iter().enumerate() {
        let Some(source) = source else { continue };
        let own_palette = dol::u32(source, 0)? != 0;
        let normalized = if own_palette {
            source.to_vec()
        } else {
            world_gpl::with_primary_palette(body, source)?
        };
        let layer = if index == 0 { "body" } else { "outline" };
        let palette_source = if own_palette { source } else { body };
        let mut emit = |path: String, bytes: Vec<u8>| output::write(&library.join(path), &bytes);
        let (mut paths, alpha, sizes) = character_models::texture_paths(
            crate::world_texture::model_palette(palette_source)?,
            &media,
            if own_palette { layer } else { "body" },
            if own_media && own_palette {
                Some(&mut emit)
            } else {
                None
            },
        )?;
        if let Some(model) = &shared_model {
            let palette = if own_palette { index } else { 0 };
            let part = model
                .parts
                .iter()
                .find(|part| usize::from(part.resource) == palette)
                .with_context(|| format!("shared figurine {media} has no {layer} palette part"))?;
            ensure!(
                part.textures.len() == paths.len(),
                "shared figurine {media} {layer} palette count differs from native source"
            );
            for path in &part.textures {
                crate::authoring::read_document(library, path)
                    .with_context(|| format!("shared figurine {media} {layer} texture {path}"))?;
            }
            paths = part.textures.clone();
        }
        let chosen = source
            .get(0x0e)
            .copied()
            .and_then(|slot| slot.checked_sub(1))
            .map(usize::from);
        if let Some(chosen) = chosen {
            ensure!(
                chosen < paths.len(),
                "figurine appearance selector exceeds palette"
            );
        }
        if index == 0 {
            rows = chosen
                .map(|slot| match sizes[slot].1 {
                    512 => 2,
                    1024 => 4,
                    _ => 0,
                })
                .unwrap_or(0);
        }
        selector.push(chosen);
        let (mesh, mut scene) = world_gpl::static_model(&normalized, paths, alpha)?;
        scene.mesh = format!("{media}/meshes/{layer}.glb");
        scene.resource = index as u16;
        if own_media {
            output::write(&library.join(&scene.mesh), &mesh)?;
        }
        scene.prepare_bones(&mesh)?;
        if index == 0 {
            if let Some((character, variant)) = party {
                character_models::body_materials(&mut scene, character, variant);
            } else {
                world_gpl::opaque_untextured(&mut scene);
            }
            if let Some(model) = &shared_model {
                scene.secondary_motion = model
                    .parts
                    .first()
                    .context("shared figurine body has no part")?
                    .secondary_motion
                    .clone();
            } else if let Some((character, _)) = party {
                let bindings = world_gpl::animation_bindings(body)?;
                scene.secondary_motion = character_models::party_dynamics(
                    character,
                    &mesh,
                    &bindings,
                    &scene.bone_names,
                )?;
            }
        } else {
            scene.secondary_motion = parts[0].scene.secondary_motion.clone();
        }
        if index == 1 {
            world_gpl::outline(&mut scene, 65536);
        }
        if let Some(motion) = &motion {
            let bindings = world_gpl::animation_bindings(&normalized)?;
            let pose_chains = if scene.secondary_motion.chains.is_empty() {
                Vec::new()
            } else {
                character_models::pose_chains(
                    motion,
                    &bindings,
                    &scene.bone_names,
                    &scene.secondary_motion,
                )?
            };
            let glb = world_motion::encode_bound(motion, &mesh, &bindings)?;
            let path = if index == 1 && body_motion.as_ref() == Some(&glb) {
                animation_path
                    .as_ref()
                    .context("figurine body has no motion path")?
                    .clone()
            } else {
                let shared_idle = match (index, party) {
                    (0, Some((character, variant))) => party_idle(library, character, variant)?,
                    _ => None,
                };
                match shared_idle {
                    Some(path) => path,
                    None => {
                        let name = if index == 0 { "idle" } else { "outline-idle" };
                        let path = format!("{base}/animations/{name}.glb");
                        output::write(&library.join(&path), &glb)?;
                        path
                    }
                }
            };
            if index == 0 {
                body_motion = Some(glb);
                animation_path = Some(path.clone());
            }
            scene.clips.push(SceneClip {
                pose_chains,
                ..output::clip(path, 0, None)
            });
            scene.autoplay = true;
        }
        parts.push(PreviewPart {
            animation: motion.as_ref().map(|_| 0),
            scene,
            attached_to: None,
            additive: false,
            uv_offsets: Vec::new(),
        });
    }
    let appearance_row = dol::u32(row, 12)?;
    if rows > 0 && appearance_row > 0 && appearance_row < rows {
        let shift = appearance_row as f32 / rows as f32;
        for (part, chosen) in parts.iter_mut().zip(selector) {
            if let Some(chosen) = chosen {
                part.uv_offsets = part
                    .scene
                    .materials
                    .iter()
                    .map(|material| {
                        let y = |binding: &Option<resonance_content::TextureBinding>| {
                            binding
                                .as_ref()
                                .is_some_and(|b| b.texture == chosen)
                                .then_some(shift)
                                .unwrap_or(0.)
                        };
                        [0., y(&material.color), 0., y(&material.multiply)]
                    })
                    .collect();
            }
        }
    }
    let prefix = std::str::from_utf8(dol::slice(exe, 0x8035_d3b8, 2)?)?;
    let mut hidden: BTreeSet<String> = parts[0]
        .scene
        .bone_names
        .iter()
        .filter(|name| name.starts_with(prefix))
        .cloned()
        .collect();
    for pointer in row[16..].chunks_exact(4) {
        let pointer = dol::u32(pointer, 0)?;
        if pointer == 0 {
            continue;
        }
        let rule = text::string(exe, pointer)?;
        let target = rule.strip_prefix('-').unwrap_or(&rule);
        for name in parts[0]
            .scene
            .bone_names
            .iter()
            .filter(|name| name.starts_with(target))
        {
            if rule.starts_with('-') {
                hidden.insert(name.clone());
            } else {
                hidden.remove(name);
            }
        }
    }
    let elevation = f32::from_bits(dol::u32(dol::slice(exe, 0x8035_d350, 4)?, 0)?);
    let behavior = (id == 80).then(|| resonance_content::model_behavior::ModelBehaviorBinding {
        module: "preview::efreet".into(),
        function: "apply".into(),
    });
    let result = ModelPreview {
        scale: 1.,
        elevation,
        parts,
        hidden_geometry: hidden.into_iter().collect(),
        behavior,
    };
    result.validate_definition()?;
    Ok(result)
}

/// Convert one native figurine or the complete 288-entry preview catalogue.
pub fn cook(extracted: &Path, library: &Path, selected: Option<u16>) -> Result<()> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let records = dol::slice(&exe, RECORDS, COUNT * STRIDE)?;
    let bank = native_archive(extracted, &exe)?;
    if let Some(id) = selected {
        ensure!((id as usize) < COUNT, "figurine ID exceeds catalogue");
    }
    let ids = selected.map_or(0..COUNT, |id| usize::from(id)..usize::from(id) + 1);
    let count = ids.len();
    for (index, id) in ids.enumerate() {
        let row = &records[id * STRIDE..][..STRIDE];
        let selector = dol::u32(row, 8)?;
        let native = native_model(&bank, selector)?;
        let name = FigurineId::try_from(id as u16)?
            .resource_name()
            .context("unnamed figurine")?;
        eprintln!("  [{}/{} jobs] Figurine media: {name}", index + 1, count);
        let base = format!("meshes/figurines/{name}");
        let owner = shared_body(selector);
        let package = payload(native.to_vec())?;
        let model = preview(id as u16, &exe, row, &package, &base, owner, library)
            .with_context(|| format!("figurine {id} {name}"))?;
        output::json(
            &library.join(format!("models/previews/figurines/{name}/model.jsonc")),
            &model,
        )?;
    }
    Ok(())
}
