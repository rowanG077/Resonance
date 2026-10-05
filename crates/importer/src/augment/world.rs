//! Overworld artwork and the two-UV shell from the final barrier cutscene.
use super::terrain::upgrade_texture;
use crate::{
    authoring::read_json, compression, dol, native_archive::member, output, rel::Rel, world_actors,
    world_gpl, world_texture::model_palette,
};
use anyhow::{Context, Result};
use resonance_content::{overworld::document, resources::NativeBindings};
use std::path::Path;
use symphonia_constants::WorldActorId;

pub(super) fn install(source: &mut super::Disc, assets: &Path, output: &Path) -> Result<usize> {
    let rel = Rel::read(source.read("US_r_Top2field.rel")?)?;
    let dust = rel.tail(6, 0x2f100)?;
    for index in 0..4 {
        let path = output.join(format!("world/effects/dust-{index}.ktx2"));
        output::write(&path, &super::lossless_texture(dust, index)?)?;
    }
    let mut count = 4;
    for (name, pointer) in [("normal", 0x2a56c), ("late", 0x2a570)] {
        let (section, offset) = rel.pointer(6, pointer)?;
        let sky = compression::cabinet(rel.tail(section, offset)?)?;
        let owner = format!("world/models/skies/{name}");
        count += upgrade_model(assets, output, &owner, model_palette(&sky)?)?;
    }

    let archive = compression::cabinet(&source.read("FIELD/enemy.d")?)?;
    for (slot, actor) in world_actors::OWNERS {
        use WorldActorId::*;
        if !matches!(
            actor,
            Rheaird | Ship | ShipWake | ShipTravelEffect | WorldPortal
        ) {
            continue;
        }
        let package = member(&archive, slot, 21)?.context("missing travel actor")?;
        let body = member(package, 0, 19)?.context("missing travel actor body")?;
        let tpl = model_palette(body)?;
        let owner = world_actors::source_key(actor.raw())?;
        let path = format!("{owner}/textures/body-texture-0.ktx2");
        if actor == WorldPortal {
            // All three Steam levels are fully transparent, hiding the ring.
            output::write(&output.join(path), &super::lossless_texture(tpl, 0)?)?;
        } else {
            upgrade_texture(assets, output, &path, tpl, 0)?;
        }
        count += 1;
    }

    install_barrier(&source.read("FIELD/e13.d")?, assets, output)?;
    count += 1;

    let markers: NativeBindings<document::Model> = read_json(assets, document::MARKERS)?;
    for (world, file) in ["FIELD/s1.dat", "FIELD/s2.dat"].iter().enumerate() {
        let archive = compression::cabinet(&source.read(file)?)?;
        for id in 1..=17 {
            let Some(owner) = markers.find(world as u32 * 256 + id) else {
                continue;
            };
            // Both maps bind the same stone guidepost.
            if world == 1 && id == 16 {
                continue;
            }
            let package = member(&archive, id as usize - 1, 17)?.context("missing world marker")?;
            let body = if id == 1 {
                member(package, 0, 19)?.context("missing portal marker body")?
            } else {
                package
            };
            let tpl = model_palette(body)?;
            if world == 1 && id == 12 {
                // Meltokio swaps the two maps. Only GC slot 1 is larger.
                let path = format!("{owner}/textures/body-texture-0.ktx2");
                upgrade_texture(assets, output, &path, tpl, 1)?;
                count += 1;
            } else {
                count += upgrade_model(assets, output, owner.as_str(), tpl)?;
            }
        }
    }
    Ok(count)
}

// Scene 526 draws the same shell twice at half intensity on Steam. Its native
// mesh multiplies two UV sets in one pass. The three texture slots still match.
fn install_barrier(archive: &[u8], assets: &Path, output: &Path) -> Result<()> {
    let package = member(archive, 1, 3)?.context("missing barrier actor")?;
    let body = member(package, 0, 19)?.context("missing barrier model")?;
    let key = document::ModelKey::new("world/models/cinematics/journey-to-derris-kharlan/barrier")?;
    let mut model: document::Model = read_json(assets, &key.entry_path())?;
    let part = model.parts.first_mut().context("missing barrier part")?;
    let (mesh, mut native) =
        world_gpl::static_model(body, std::mem::take(&mut part.textures), vec![true; 3])?;
    for (material, steam) in native.materials.iter_mut().zip(&part.materials) {
        material.depth_write = steam.depth_write;
    }
    native.mesh = format!("{key}/meshes/body.glb");
    output::write(&output.join(&native.mesh), &mesh)?;
    *part = native;
    output::resource(output, &key, &model)
}

fn upgrade_model(assets: &Path, output: &Path, owner: &str, tpl: &[u8]) -> Result<usize> {
    let count = dol::u32(tpl, 4)? as usize;
    for index in 0..count {
        let path = format!("{owner}/textures/body-texture-{index}.ktx2");
        upgrade_texture(assets, output, &path, tpl, index)?;
    }
    Ok(count)
}
