//! Native world markers directly into named models, textures and loop clips.
use crate::{compression, dol, native_archive::member, world_gpl, world_motion, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_content::overworld::document::{self, Model};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_constants::{SylvarantMarkerId, TetheAllaMarkerId};

fn source_name(world: usize, id: u8) -> Option<&'static str> {
    match world {
        0 => SylvarantMarkerId::try_from(id)
            .ok()
            .and_then(SylvarantMarkerId::resource_name),
        1 => TetheAllaMarkerId::try_from(id)
            .ok()
            .and_then(TetheAllaMarkerId::resource_name),
        _ => None,
    }
}
pub(crate) fn source_key(world: usize, id: u8) -> Result<document::ModelKey> {
    let name =
        source_name(world, id).context("native world marker has no maintained source name")?;
    document::ModelKey::new(format!("world/models/markers/{name}"))
}

fn texture_path(name: &str, index: usize, count: usize) -> String {
    let shared = match (name, index) {
        ("portal-sylvarant" | "portal-tethe-alla", 1) => Some("portal-glow"),
        ("luin-ruins" | "luin-rebuilding" | "luin-rebuilt", 1) | ("luin", 0) => Some("luin-cliffs"),
        ("ozette" | "ozette-destroyed", 0) => Some("ozette-ground"),
        _ => None,
    };
    if let Some(shared) = shared {
        format!("world/markers/{shared}.ktx2")
    } else if count == 1 {
        format!("world/models/markers/{name}/texture.ktx2")
    } else {
        format!("world/models/markers/{name}/texture-{}.ktx2", index + 1)
    }
}

fn insert(files: &mut BTreeMap<String, Vec<u8>>, path: String, bytes: Vec<u8>) -> Result<()> {
    if let Some(previous) = files.get(&path) {
        ensure!(*previous == bytes, "conflicting shared marker asset {path}");
    } else {
        files.insert(path, bytes);
    }
    Ok(())
}

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let mut files = BTreeMap::new();
    let mut owners = BTreeMap::<String, Vec<u8>>::new();
    let mut mappings = BTreeMap::new();
    for (world, source) in ["s1.dat", "s2.dat"].into_iter().enumerate() {
        let compressed = fs::read(root.join("disc1/files/FIELD").join(source))?;
        let archive = compression::cabinet(&compressed)?;
        for id in 1..=17u8 {
            let name = source_name(world, id);
            let Some(name) = name else { continue };
            mappings.insert(world as u32 * 256 + u32::from(id), source_key(world, id)?);
            let package = member(&archive, usize::from(id - 1), 17)?
                .with_context(|| format!("missing marker {world}:{id}"))?;
            let resource = if id == 1 {
                member(package, 0, 19)?.context("missing portal model")?
            } else {
                package
            };
            if let Some(previous) = owners.insert(name.into(), resource.to_vec()) {
                ensure!(
                    previous == resource,
                    "shared marker {name} differs by world"
                );
                continue;
            }
            let tpl = world_texture::model_palette(resource)?;
            let count = dol::u32(tpl, 4)? as usize;
            let mut paths = Vec::new();
            let mut alpha = Vec::new();
            for index in 0..count {
                let path = texture_path(name, index, count);
                let (texture, transparent) = world_texture::tpl_texture(tpl, index)?;
                insert(&mut files, path.clone(), texture)?;
                paths.push(path);
                alpha.push(transparent);
            }
            let (glb, mut part) = world_gpl::static_model(resource, paths, alpha)
                .with_context(|| format!("convert marker {name}"))?;
            let mesh = format!("world/models/markers/{name}/model.glb");
            if id == 1 {
                let motion = member(package, 2, 19)?.context("missing portal motion")?;
                let path = format!("world/models/markers/{name}/portal-loop.glb");
                insert(
                    &mut files,
                    path.clone(),
                    world_motion::encode(motion, &glb)?,
                )?;
                part.clips.push(crate::output::clip(path, 0, None));
            }
            insert(&mut files, mesh.clone(), glb)?;
            part.mesh = mesh;
            insert(
                &mut files,
                format!("world/models/markers/{name}/model.jsonc"),
                resonance_asset_writer::json::encode(&Model {
                    parts: vec![part],
                    rider: None,
                    marker_presentation: match id {
                        1 => document::MarkerPresentation::Portal,
                        17 => document::MarkerPresentation::FieldPoint,
                        _ => Default::default(),
                    },
                })?,
            )?;
        }
    }
    insert(
        &mut files,
        "bindings/world-markers.jsonc".into(),
        resonance_asset_writer::json::encode(&resonance_content::resources::NativeBindings::new(
            mappings,
        )?)?,
    )?;
    crate::output::write_files(library, files)
}
