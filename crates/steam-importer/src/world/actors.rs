//! Travel actors reuse the character owner and ordinary model/motion writers.
use super::*;
use crate::{
    animation::{Animation, Clips},
    model,
};
use resonance_content::{
    AppearanceTextures, animation::Skeleton, field::document::Model as FieldModel,
};
use resonance_importer::{
    authoring,
    output::{clip, resource},
    world_actors::{OWNERS, source_key},
};
use symphonia_constants::WorldActorId;

pub(super) fn cook(source: &Source, library: &Path, image: &pe::Image) -> Result<()> {
    let bytes = source.require(image.text(0x86ff64)?)?;
    let common = Package::parse(&bytes)?;
    ensure!(common.len() == 21, "unexpected world actor directory");
    let bytes = source.require(common.reference(20)?.context("missing mount motion bank")?)?;
    let mounts = Package::parse(&bytes)?;
    ensure!(mounts.len() == 18, "unexpected mount motion directory");
    let indices = motion_indices(image)?;
    let mut mappings = BTreeMap::new();
    for id in 1..=9u16 {
        let key = source_key(id)?;
        let owner = key.as_str();
        let path = crate::character_models::source_key(u8::try_from(id)?, 0)?.entry_path();
        let mut model: FieldModel = authoring::read_json(library, &path)?;
        let native = source.require(crate::character_models::field_package(
            image,
            u32::from(id),
            0,
        )?)?;
        let native = Package::parse(&native)?;
        let native = model::Rig::read(
            &source.require(
                native
                    .reference(0)?
                    .context("party world actor has no body")?,
            )?,
        )?;
        let body = model
            .parts
            .first()
            .context("party world actor has empty shared model")?;
        let skeleton = Skeleton::from_glb(&authoring::read_document(library, &body.mesh)?)?;
        let bytes = source.require(image.text(0x870990 + u32::from(id - 1) * 12)?)?;
        let bank = Package::parse(&bytes)?;
        let mut selected = Vec::new();
        for (slot, &index) in indices.iter().enumerate() {
            if index < bank.len() && bank.reference(index)?.is_some() {
                selected.push((slot as u16, u16::try_from(4 + index * 4)?));
            }
        }
        let mut mount_clips = Vec::new();
        let mut clips = Clips::new(format!("{owner}/motions"));
        for slot in 0..2 {
            let name = mounts
                .reference((usize::from(id) - 1) * 2 + slot)?
                .context("missing party mount motion")?;
            let animation = Animation::read(&source.require(name)?)?.bind(&native, &skeleton)?;
            let path = clips.push(&format!("motion-{}", slot + 4), &animation, &skeleton)?;
            mount_clips.push(clip(path, (slot + 4) as u16, None));
        }
        clips.write(library)?;
        for part in &mut model.parts {
            let shared = std::mem::take(&mut part.clips);
            for &(slot, shared_slot) in &selected {
                let mut clip = shared
                    .iter()
                    .find(|clip| {
                        clip.resource_slot == shared_slot && clip.animation_resource.is_none()
                    })
                    .with_context(|| {
                        format!("party world actor {id} lacks shared motion {shared_slot}")
                    })?
                    .clone();
                clip.resource_slot = slot;
                part.clips.push(clip);
            }
            part.clips.extend(mount_clips.iter().cloned());
            part.autoplay = false;
        }
        resource(
            library,
            &key,
            &document::Model {
                parts: model.parts,
                rider: Some(source_key(id + 203)?),
                marker_presentation: Default::default(),
            },
        )?;
        mappings.insert(u32::from(id), key);
    }
    for (slot, actor) in OWNERS {
        let key = source_key(actor.raw())?;
        let owner = key.as_str();
        let package_name = common
            .reference(slot)?
            .context("missing world actor package")?;
        let bytes = source.require(package_name)?;
        let package = Package::parse(&bytes)?;
        let motions = motions(&package, &indices)?;
        let body = package.reference(0)?.context("world actor has no body")?;
        // The Rheaird's second member is its expanded, untextured outline.
        let mut parts = if slot <= 3 {
            preview_model::cook(
                source,
                library,
                [body, package.reference(1)?.unwrap_or("")],
                owner,
                &motions,
            )?
            .0
            .parts
            .into_iter()
            .map(|part| part.scene)
            .collect::<Vec<_>>()
        } else {
            let (mut part, native) =
                preview_model::part(source, library, body, owner, "body", &motions)?;
            // These seated bodies have no atlas tags. The crystal strips have
            // a transparent fourth frame, unlike Presea's opaque weapon strip.
            if matches!(
                actor,
                WorldActorId::RheairdRiderLloyd
                    | WorldActorId::RheairdRiderColette
                    | WorldActorId::RheairdRiderGenis
                    | WorldActorId::RheairdRiderKratos
            ) {
                let costume = native
                    .materials
                    .textures
                    .iter()
                    .position(|texture| texture.size == [32, 128] && texture.alpha[0])
                    .with_context(|| format!("{owner} missing crystal atlas"))?;
                part.appearance = Some(AppearanceTextures {
                    eyes: None,
                    mouth: None,
                    variant: None,
                    costume: Some(costume),
                });
            }
            vec![part]
        };
        for part in &mut parts {
            part.autoplay = !part.clips.is_empty();
        }
        resource(
            library,
            &key,
            &document::Model {
                parts,
                rider: None,
                marker_presentation: Default::default(),
            },
        )?;
        mappings.insert(u32::from(actor.raw()), key);
    }
    output::json(
        &library.join(document::ACTORS),
        &NativeBindings::new(mappings)?,
    )?;
    eprintln!("  World actors: nine party bodies and twenty travel/symbol owners");
    Ok(())
}
