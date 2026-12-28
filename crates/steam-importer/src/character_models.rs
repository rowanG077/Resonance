//! Party bodies and field/service motions use the ordinary shared model documents.
use crate::{
    actor_model,
    animation::{Animation, Clips},
    output,
    package::Package,
    pe,
    source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    animation::Skeleton,
    appearance::costume_resource,
    field::{
        COLETTE_WINGS_RESOURCE, FIELD_SERVICE_MOTION_RESOURCE_BASE, ServiceMotion,
        ServiceMotionBinding,
        document::{self, Actor, Model, ModelGroup, ModelKey, ModelMappings},
    },
};
use resonance_importer::{
    authoring,
    character_models::{self, motion_name},
    output::{clip, read, resource},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::PartyCharacterId;

/// The field costume table is also the source of battle body aliases.
pub(crate) fn field_package(image: &pe::Image, character: u32, costume: u8) -> Result<&str> {
    ensure!(
        (1..=9).contains(&character) && costume < 7,
        "invalid party costume"
    );
    let index = (character - 1) * 7 + u32::from(costume);
    image.text(pe::word(image.slice(0x8cfe80 + index * 4, 4)?, 0)?)
}

/// Keep the shared field names, including story selectors which reuse a body.
/// The Steam table also declares outfits absent from the original catalogue.
pub(crate) fn source_key(character: u8, variant: u8) -> Result<ModelKey> {
    ensure!(variant < 7, "invalid party costume");
    if character_models::costumes()?
        .get(&character)
        .is_some_and(|rows| rows.contains_key(&variant))
    {
        return character_models::source_key(character, variant);
    }
    let base = character_models::source_key(character, 0)?;
    let name = crate::titles::costume_name(character, variant)?;
    ModelKey::new(format!("{base}/{name}"))
}

pub(crate) fn source_start_idle() -> Result<ServiceMotionBinding> {
    let base = source_key(PartyCharacterId::Lloyd.raw(), 0)?;
    let slot = 116;
    Ok(ServiceMotionBinding {
        motion: format!("{base}/motions#{}", motion_name(slot, false)),
        slot,
    })
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<ModelMappings> {
    let image = source.executable.as_ref();
    let mut mappings = Vec::new();
    let mut models = Vec::new();
    let mut keys = BTreeSet::new();
    for character in PartyCharacterId::ALL {
        let id = character.raw();
        let motions = bank(source, image.text(0x870990 + u32::from(id - 1) * 12)?)?;
        let services = bank(source, image.text(0x870df8 + u32::from(id - 1) * 16)?)?;
        let mut owners = BTreeMap::<String, ModelKey>::new();
        for variant in 0..7u8 {
            let selector = costume_resource(u32::from(id), variant);
            let target = source_key(id, variant)?;
            ensure!(
                keys.insert(target.clone()),
                "duplicate party model {target}"
            );
            let package = field_package(image, u32::from(id), variant)?;
            let package_id = package.to_ascii_lowercase();
            // Each selector has its own editable model entry. Identical packages
            // share the first entry's media and service clip paths.
            let mut document: Model = if let Some(owner) = owners.get(&package_id) {
                authoring::read_json(library, &owner.entry_path())?
            } else {
                eprintln!("  Party model: {target}");
                let document = cook_body(
                    source, library, package, &target, character, &motions, &services,
                )?;
                owners.insert(package_id, target.clone());
                document
            };
            document.character = Some(authoring::source_key(character)?);
            document.native_resource = Some(selector);
            resource(library, &target, &document)?;
            mappings.push((selector, target.clone()));
            models.push(Actor {
                model: target,
                hidden_geometry: None,
            });
        }
    }
    // The resident wings belong to the party roster but have no costume or motion bank.
    let wings = resident_wings(source, library)?;
    mappings.push((COLETTE_WINGS_RESOURCE, wings.clone()));
    models.push(Actor {
        model: wings,
        hidden_geometry: None,
    });
    let native_models = ModelMappings::new(mappings)?;
    output::json(
        &library.join(document::MODEL_GROUPS),
        &BTreeMap::from([(
            "party",
            ModelGroup {
                models,
                native_models: native_models.clone(),
            },
        )]),
    )?;
    Ok(native_models)
}

fn cook_body(
    source: &Source,
    library: &Path,
    package: &str,
    target: &ModelKey,
    character: PartyCharacterId,
    motions: &BTreeMap<u16, Animation>,
    services: &BTreeMap<u16, Animation>,
) -> Result<Model> {
    let (mut document, native) = actor_model::cook(
        source,
        library,
        package,
        target.as_str(),
        actor_model::Origin::Party,
    )?;
    let id = character.raw();
    let (body, layers) = document
        .parts
        .split_first_mut()
        .context("party model lacks a body")?;
    let mesh = read(&library.join(&body.mesh))?;
    let skeleton = Skeleton::from_glb(&mesh)?;
    let ordinary = motions.iter().map(|(&slot, motion)| (slot, None, motion));
    let service = ServiceMotion::ALL.into_iter().filter_map(|role| {
        let slot = role as u16;
        Some((slot, Some(role), services.get(&slot)?))
    });
    let mut clips = Clips::new(format!("{target}/motions"));
    for (slot, role, animation) in ordinary.chain(service) {
        let name = motion_name(slot, role.is_some());
        let path = clips.push(&name, &animation.bind(&native.rig, &skeleton)?, &skeleton)?;
        if let Some(role) = role {
            document.service_motions.insert(
                role,
                ServiceMotionBinding {
                    motion: path.clone(),
                    slot,
                },
            );
        }
        let bank = role.map(|_| FIELD_SERVICE_MOTION_RESOURCE_BASE + u32::from(id));
        let mut clip = clip(path, slot, bank);
        clip.pose_chains =
            crate::character_dynamics::pose_chains(animation, &native.rig, &body.secondary_motion);
        body.clips.push(clip);
    }
    clips.write(library)?;
    if character == PartyCharacterId::Lloyd && target == &source_key(id, 0)? {
        let initial = source_start_idle()?;
        ensure!(
            body.clips.iter().any(|clip| initial.matches(clip)),
            "native initial party pose is absent"
        );
    }
    for part in layers {
        part.secondary_motion = body.secondary_motion.clone();
        for clip in &body.clips {
            if !part.clips.iter().any(|c| {
                c.resource_slot == clip.resource_slot
                    && c.animation_resource == clip.animation_resource
            }) {
                part.clips.push(clip.clone());
            }
        }
    }
    Ok(document)
}

fn bank(source: &Source, name: &str) -> Result<BTreeMap<u16, Animation>> {
    let bytes = source.require(name)?;
    let package = Package::parse(&bytes)?;
    let mut motions = BTreeMap::new();
    for slot in 2..package.len() {
        if let Some(name) = package.reference(slot)? {
            motions.insert(
                (4 + slot * 4).try_into()?,
                Animation::read(&source.require(name)?)
                    .with_context(|| format!("party motion {name}"))?,
            );
        }
    }
    Ok(motions)
}

fn resident_wings(source: &Source, library: &Path) -> Result<ModelKey> {
    let image = source.executable.as_ref();
    let instruction = image.slice(0x4c3104, 5)?;
    ensure!(
        instruction[0] == 0x68,
        "resident field wing package load changed"
    );
    let bytes = source.require(image.text(pe::word(instruction, 1)?)?)?;
    let package = Package::parse(&bytes)?;
    ensure!(package.len() == 31, "resident field wing directory changed");
    let motions = (2..package.len())
        .filter_map(|member| match package.reference(member) {
            Ok(Some(name)) => Some(Ok(((4 + member * 4) as u16, name.to_owned()))),
            Ok(None) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        motions.iter().any(|(slot, _)| *slot == 12),
        "resident field wings have no idle motion"
    );
    let owner = resonance_importer::mesh_mappings::source_bindings()?
        .target(COLETTE_WINGS_RESOURCE)?
        .clone();
    let (mut scene, _) = crate::preview_model::part(
        source,
        library,
        package
            .reference(0)?
            .context("resident field wings have no body")?,
        owner.as_str(),
        "body",
        &motions,
    )?;
    scene.autoplay = true;
    let model = Model {
        native_resource: Some(COLETTE_WINGS_RESOURCE),
        parts: vec![scene],
        character: None,
        service_motions: Default::default(),
        collision: None,
        hidden_geometry: Vec::new(),
    };
    resource(library, &owner, &model)?;
    Ok(owner)
}
