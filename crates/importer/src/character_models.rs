//! Party bodies and field/service motions share model documents.
use crate::field_models::Models;
use crate::prelude::*;
use crate::{
    actor_model,
    animation::{ActorRig, Animation, Clips},
};
use resonance_content::{
    appearance::costume_resource,
    field::{
        COLETTE_WINGS_RESOURCE, FIELD_SERVICE_MOTION_RESOURCE_BASE, ServiceMotion,
        ServiceMotionBinding,
        document::{self, Actor, Model, ModelKey},
    },
};
use serde::Deserialize;
use std::sync::LazyLock;
use symphonia_constants::PartyCharacterId;

pub(crate) fn source_start_idle() -> Result<ServiceMotionBinding> {
    let base = named_key(PartyCharacterId::Lloyd.raw(), 0)?;
    let slot = 116;
    Ok(ServiceMotionBinding {
        motion: format!("{base}/motions#{}", motion_name(slot, false)),
        slot,
    })
}

pub(crate) fn cook<'a>(job: Import<'a>) -> Result<Models<'a>> {
    let source = job.source;
    let image = source.image();
    let mut roster = Vec::new();
    let mut models = Models::new(job)?;
    for member in source.roster()? {
        let character = member.role;
        let id = character.raw();
        let motions = bank(source, image.text(0x870990 + u32::from(id - 1) * 12)?)?;
        let services = bank(source, image.text(0x870df8 + u32::from(id - 1) * 16)?)?;
        for row in &member.costumes {
            let variant = row.slot;
            let selector = costume_resource(u32::from(id), variant);
            let target = row.field.clone();
            (!models.targets.contains_key(&target))
                .require_with(|| format!("duplicate party model {target}"))?;
            let package = image.pointer(row.field_pointer)?;

            // Each selector has its own editable model entry. Identical packages
            // share the first entry's media and service clip paths.
            let owner = crate::corrections::Owner::Costume(id, variant);
            models.publish(package, selector, &target, owner, |writer| {
                eprintln!("  Party model: {target}");
                cook_body(writer, package, character, &motions, &services)
            })?;
            models.party.insert(selector, target.clone());
            models.mappings.bind(selector, target.clone())?;
            roster.push(Actor::mapped(selector, target));
        }
        models.owners.clear();
    }
    // The resident wings belong to the party roster but have no costume or motion bank.
    let wings = resident_wings(&mut models)?;
    models
        .mappings
        .bind(COLETTE_WINGS_RESOURCE, wings.clone())?;
    roster.push(Actor::mapped(COLETTE_WINGS_RESOURCE, wings));
    job.output
        .save(document::MODEL_GROUPS, &BTreeMap::from([("party", roster)]))?;
    Ok(models)
}

fn cook_body(
    writer: crate::model::Writer<'_>,
    package: &str,
    character: PartyCharacterId,
    motions: &BTreeMap<u16, Animation>,
    services: &BTreeMap<u16, Animation>,
) -> Result<actor_model::Actor> {
    let (library, target) = (writer.job.output, writer.owner);
    let mut cooked = writer.actor(package, actor_model::Origin::Party)?;
    let document = &mut cooked.document;
    document.character = Some(authoring::source_key(character)?);
    let id = character.raw();
    let (body, layers) = document
        .parts
        .split_first_mut()
        .context("party model lacks a body")?;
    let (_, native, skeleton) = &cooked.body;
    let actor = ActorRig::new(native, skeleton, &body.secondary_motion);
    let ordinary = motions.iter().map(|(&slot, motion)| (slot, None, motion));
    let service = ServiceMotion::ALL.into_iter().filter_map(|role| {
        let slot = role as u16;
        Some((slot, Some(role), services.get(&slot)?))
    });
    let mut clips = Clips::new(format!("{target}/motions"));
    for (slot, role, animation) in ordinary.chain(service) {
        let name = motion_name(slot, role.is_some());
        let mut clip = actor.animation(&mut clips, &name, slot, animation)?;
        if let Some(role) = role {
            document.service_motions.insert(
                role,
                ServiceMotionBinding {
                    motion: clip.motion.clone(),
                    slot,
                },
            );
        }
        clip.animation_resource = role.map(|_| FIELD_SERVICE_MOTION_RESOURCE_BASE + u32::from(id));
        body.clips.push(clip);
    }
    clips.write(library)?;
    if character == PartyCharacterId::Lloyd && target == named_key(id, 0)?.as_str() {
        let initial = source_start_idle()?;
        body.clips
            .iter()
            .any(|clip| initial.matches(clip))
            .require("native initial party pose is absent")?;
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
    Ok(cooked)
}

fn bank(source: &Source, name: &str) -> Result<BTreeMap<u16, Animation>> {
    let package = source.package(name)?;
    read_table(package.motions(), |row| {
        let (slot, name) = row?;
        let clip = Animation::read(&source.require(name)?)
            .with_context(|| format!("party motion {name}"))?;
        Ok((slot, clip))
    })
}

fn resident_wings(models: &mut Models) -> Result<ModelKey> {
    let source = models.job.source;
    let image = source.image();
    instruction!(image, 0x4c3104, "resident field wing package load changed"; [0x68] => file: u32);
    let package = source.package(image.text(file)?)?;
    (package.len() == 31).require("resident field wing directory changed")?;
    native!(motions = package.motions().collect::<Result<Vec<_>>>()? =>
        motions.iter().any(|(slot, _)| *slot == 12), "resident field wings have no idle motion");
    let owner = models.names.target(COLETTE_WINGS_RESOURCE)?.clone();
    let descriptor = package.name(0, "resident field wings have no body")?;
    let (mut scene, native, skeleton) = models
        .job
        .model(owner.as_str())
        .part(descriptor, "body", &motions)?;
    scene.autoplay = true;
    let model = Model {
        native_resource: Some(COLETTE_WINGS_RESOURCE),
        parts: vec![scene],
        character: None,
        service_motions: Default::default(),
        collision: None,
        hidden_geometry: Vec::new(),
    };
    models.install(
        COLETTE_WINGS_RESOURCE,
        &owner,
        actor_model::Actor {
            document: model,
            body: (descriptor.to_owned(), native.rig, skeleton),
            outline: None,
        },
    )?;
    Ok(owner)
}

#[derive(Clone, Deserialize, Default)]
pub struct Costume {
    pub name: String,
    field: Option<String>,
    pub battle: Option<String>,
}

pub type Costumes = BTreeMap<u8, BTreeMap<u8, Costume>>;

pub fn costumes() -> Result<&'static Costumes> {
    static NAMES: LazyLock<serde_json::Result<Costumes>> =
        LazyLock::new(|| serde_json::from_str(include_str!("costume-names.json")));
    NAMES.as_ref().map_err(anyhow::Error::new)
}

/// Named variants are shared with the disc importer. Only the extra Steam
/// slots use their selector number as the name.
pub fn costume(character: u8, variant: u8) -> Result<Costume> {
    ((1..=9).contains(&character) && variant < 7).require("invalid Steam costume")?;
    if variant >= 5 || (character, variant) == (9, 4) {
        return Ok(Costume {
            name: format!("costume-{variant}"),
            ..Default::default()
        });
    }
    costumes()?
        .get(&character)
        .and_then(|row| row.get(&variant))
        .cloned()
        .context("unnamed party costume")
}

pub(crate) fn named_key(character: u8, variant: u8) -> Result<ModelKey> {
    let base = crate::characters::source_key(u32::from(character))?;
    if variant == 0 {
        return ModelKey::new(format!("models/field/{base}"));
    }
    let names = costume(character, variant)?;
    let field = names.field.unwrap_or(names.name);
    ModelKey::new(format!("models/field/{base}/{field}"))
}

pub fn motion_name(slot: u16, service: bool) -> String {
    match (slot, service) {
        (12, false) => "idle".into(),
        (36, false) => "walk".into(),
        (40, false) => "run".into(),
        (20, true) => "field-service-open-door".into(),
        (24, true) => "field-service-pull-door".into(),
        (32, true) => "field-service-hold-block".into(),
        (36, true) => "field-service-push-block".into(),
        (40, true) => "field-service-pull-block".into(),
        (52, true) => "field-service-cast-ring".into(),
        _ => format!("motion-{slot}"),
    }
}

/// Reserve native names before suffixing duplicates in either model format.
pub fn unique_joint_names<'a>(names: impl Iterator<Item = &'a mut String>) {
    let names = names.collect::<Vec<_>>();
    let reserved = names
        .iter()
        .map(|name| name.to_string())
        .collect::<BTreeSet<_>>();
    let mut used = BTreeSet::new();
    for name in names {
        if used.insert(name.clone()) {
            continue;
        }
        for suffix in 2.. {
            let candidate = format!("{name}-{suffix}");
            if !reserved.contains(&candidate) && used.insert(candidate.clone()) {
                *name = candidate;
                break;
            }
        }
    }
}
