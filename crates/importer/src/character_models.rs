//! Party bodies and field/service motions share model documents.
use crate::prelude::*;
use crate::{
    actor_model,
    animation::{ActorRig, Animation, Clips},
};
use crate::{character_dynamics, field_models::Models, world_gpl};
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

/// The field costume table is also the source of battle body aliases.
pub(crate) fn field_package(image: &PeImage, character: u32, costume: u8) -> Result<&str> {
    requirements!("invalid party costume" => (1..=9).contains(&character), costume < 7);
    let index = (character - 1) * 7 + u32::from(costume);
    image.pointer(0x8cfe80 + index * 4)
}

/// Keep the shared field names, including story selectors which reuse a body.
/// The Steam table also declares outfits absent from the original catalogue.
pub(crate) fn source_key(character: u8, variant: u8) -> Result<ModelKey> {
    ensure!(variant < 7, "invalid party costume");
    if costumes()?
        .get(&character)
        .is_some_and(|rows| rows.contains_key(&variant))
    {
        return named_key(character, variant);
    }
    let base = named_key(character, 0)?;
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

pub(crate) fn cook<'a>(source: &'a Source, library: &'a Path) -> Result<Models<'a>> {
    let image = source.executable.as_ref();
    let mut roster = Vec::new();
    let mut models = Models::new(source, library)?;
    for character in PartyCharacterId::ALL {
        let id = character.raw();
        let motions = bank(source, image.text(0x870990 + u32::from(id - 1) * 12)?)?;
        let services = bank(source, image.text(0x870df8 + u32::from(id - 1) * 16)?)?;
        for variant in 0..7u8 {
            let selector = costume_resource(u32::from(id), variant);
            let target = source_key(id, variant)?;
            ensure!(
                !models.targets.contains_key(&target),
                "duplicate party model {target}"
            );
            let package = field_package(image, u32::from(id), variant)?;

            // Each selector has its own editable model entry. Identical packages
            // share the first entry's media and service clip paths.
            models.publish(package, selector, &target, |writer| {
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
    library.save(document::MODEL_GROUPS, &BTreeMap::from([("party", roster)]))?;
    Ok(models)
}

fn cook_body(
    writer: crate::model::Writer<'_>,
    package: &str,
    character: PartyCharacterId,
    motions: &BTreeMap<u16, Animation>,
    services: &BTreeMap<u16, Animation>,
) -> Result<actor_model::Actor> {
    let (library, target) = (writer.library, writer.owner);
    let mut cooked = writer.actor(package, actor_model::Origin::Party)?;
    let document = &mut cooked.document;
    document.character = Some(authoring::source_key(character)?);
    let id = character.raw();
    let (body, layers) = document
        .parts
        .split_first_mut()
        .context("party model lacks a body")?;
    let (_, native, skeleton) = &cooked.body;
    let actor = ActorRig::new(&native.rig, skeleton, &body.secondary_motion);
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
    if character == PartyCharacterId::Lloyd && target == source_key(id, 0)?.as_str() {
        let initial = source_start_idle()?;
        requirements!("native initial party pose is absent" =>
            body.clips.iter().any(|clip| initial.matches(clip))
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
    let (source, library) = (models.source, models.library);
    let image = source.executable.as_ref();
    instruction!(image, 0x4c3104, "resident field wing package load changed"; [0x68] => file: u32);
    let package = source.package(image.text(file)?)?;
    ensure!(package.len() == 31, "resident field wing directory changed");
    native!(motions = package.motions().collect::<Result<Vec<_>>>()? =>
        motions.iter().any(|(slot, _)| *slot == 12), "resident field wings have no idle motion");
    let owner = models.names.target(COLETTE_WINGS_RESOURCE)?.clone();
    let descriptor = package.name(0, "resident field wings have no body")?;
    let (mut scene, native, skeleton) = source
        .model(library, owner.as_str())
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
            body: (descriptor.to_owned(), native, skeleton),
            outline: None,
        },
    )?;
    Ok(owner)
}

#[derive(Deserialize)]
pub struct Costume {
    pub name: String,
    field: Option<String>,
    battle: Option<String>,
}

impl Costume {
    pub fn battle_name(&self) -> &str {
        self.battle.as_deref().unwrap_or(&self.name)
    }
}

pub type Costumes = BTreeMap<u8, BTreeMap<u8, Costume>>;

pub fn costumes() -> Result<&'static Costumes> {
    static NAMES: LazyLock<serde_json::Result<Costumes>> =
        LazyLock::new(|| serde_json::from_str(include_str!("costume-names.json")));
    NAMES.as_ref().map_err(anyhow::Error::new)
}

pub fn costume(character: u8, variant: u8) -> Result<&'static Costume> {
    costumes()?
        .get(&character)
        .and_then(|rows| rows.get(&variant))
        .context("unnamed party costume")
}

pub(crate) fn dynamics(
    mesh: &[u8],
    bindings: &[(u16, String)],
    bones: &[String],
) -> Result<resonance_content::secondary_motion::Definition> {
    let names = map_rows(bindings, |(_, name)| name.clone());
    character_dynamics::bind(&world_gpl::glb_json(mesh)?, &names, bones)
}

pub(crate) fn named_key(character: u8, variant: u8) -> Result<ModelKey> {
    let base = crate::characters::source_key(u32::from(character))?;
    let costume = costume(character, variant)?;
    if variant == 0 {
        return ModelKey::new(format!("models/field/{base}"));
    }
    let field = costume.field.as_deref().unwrap_or(&costume.name);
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
