//! Travel actors reuse the character owner and ordinary model/motion writers.
use super::*;
use crate::{
    animation::{Animation, Clips},
    field_models::Models,
    output::clip,
    world_actors::{owners, source_key},
};
use resonance_content::AppearanceTextures;
use resonance_content::Required;
use symphonia_constants::WorldActorId::*;

pub(super) fn cook(models: &Models) -> Result<()> {
    let (source, library) = (models.job.source, models.job.output);
    let image = source.image();
    let common = source.package(image.text(0x86ff64)?)?;
    (common.len() == 21).require("unexpected world actor directory")?;
    let mounts = source.package(common.name(20, "missing mount motion bank")?)?;
    (mounts.len() == 18).require("unexpected mount motion directory")?;
    let indices = motion_indices(image)?;
    let mut mappings = BTreeMap::new();
    for id in 1..=9u16 {
        let key = source_key(id)?;
        let owner = key.as_str();
        let model = models.target(&models.party[&u32::from(id)])?;
        let mut parts = model.document.parts.clone();
        let (_, native, skeleton) = &model.body;
        let bank = source.package(image.text(0x870990 + u32::from(id - 1) * 12)?)?;
        let mut selected = Vec::new();
        for (slot, &index) in indices.iter().enumerate() {
            if index < bank.len() && bank.reference(index)?.is_some() {
                selected.push((slot as u16, u16::try_from(4 + index * 4)?));
            }
        }
        let mut clips = Clips::new(format!("{owner}/motions"));
        let start = (usize::from(id) - 1) * 2;
        let mount_clips = read_rows(0..2, |slot| {
            let name = mounts.name(start + slot, "missing party mount motion")?;
            let motion = Animation::read(&source.require(name)?)?.bind(native, skeleton)?;
            let path = clips.push(&format!("motion-{}", slot + 4), &motion, skeleton)?;
            Ok(clip(path, (slot + 4) as u16, None))
        })?;
        clips.write(library)?;
        for part in &mut parts {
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
        }
        // Each travelling party actor uses the default field costume's rig.
        crate::corrections::Owner::Costume(id as u8, 0).apply(&mut parts);
        publish_model(library, &key, parts, Some(source_key(id + 203)?), None)?;
        mappings.insert(u32::from(id), key);
    }
    for (slot, actor) in owners() {
        let key = source_key(actor.raw())?;
        let owner = key.as_str();
        let package_name = common.name(slot, "missing world actor package")?;
        let package = source.package(package_name)?;
        let motions = motions(&package, &indices)?;
        let body = package.name(0, "world actor has no body")?;
        // The Rheaird's second member is its expanded, untextured outline.
        let mut parts = if slot <= 3 {
            models
                .job
                .model(owner)
                .preview([body, package.reference(1)?.unwrap_or("")], &motions)?
                .0
                .parts
                .into_iter()
                .map(|part| part.scene)
                .collect::<Vec<_>>()
        } else {
            let (mut part, native, _) = models.job.model(owner).part(body, "body", &motions)?;
            // These seated bodies have no atlas tags. The crystal strips have
            // a transparent fourth frame, unlike Presea's opaque weapon strip.
            if matches!(
                actor,
                RheairdRiderLloyd | RheairdRiderColette | RheairdRiderGenis | RheairdRiderKratos
            ) {
                let costume = native
                    .materials
                    .textures
                    .iter()
                    .position(|texture| texture.size == [32, 128] && texture.alpha[0])
                    .with_context(|| format!("{owner} missing crystal atlas"))?;
                part.appearance = Some(AppearanceTextures {
                    costume: Some(costume),
                    ..Default::default()
                });
            }
            vec![part]
        };
        crate::corrections::Owner::World(actor.raw()).apply(&mut parts);
        publish_model(library, &key, parts, None, None)?;
        mappings.insert(u32::from(actor.raw()), key);
    }
    library.save(document::ACTORS, &NativeBindings::new(mappings)?)?;
    eprintln!("  World actors: nine party bodies and twenty travel/symbol owners");
    Ok(())
}
