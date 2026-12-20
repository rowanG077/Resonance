//! Native battle motion banks bind to the ordinary party bodies and GC documents.
use crate::{
    animation::{ActorRig, Animation, Clips},
    model,
    prelude::*,
};
use resonance_content::{
    animation::Skeleton,
    battle_model::document::{PartyDefinition, PartyKey},
    battle_victory::document::Selection,
    field::{COLETTE_WINGS_RESOURCE, document::Model},
};

mod props;

/// The native rig and the exact GLB skeleton that accepted the costume clips.
/// Reuse them for victory and event motion banks before closing the stage.
pub(crate) type Bodies = BTreeMap<PartyKey, (model::Rig, Skeleton)>;

pub(crate) fn cook(job: Import<'_>) -> Result<Bodies> {
    let source = job.source;
    let inputs = job.inputs();
    let library = job.output;
    let image = source.image();
    let props = props::read(image, &crate::equipment::source_bindings(source)?)?;
    let enemy = source.enemy(242)?;
    let duel =
        crate::monsters::reference(&enemy, 0x20 + 60 * 4)?.context("missing Lloyd duel motion")?;
    // The resident col_wing.pac model includes battle's idle clip in slot 12.
    let wings_key = crate::mesh_mappings::source_bindings()?
        .target(COLETTE_WINGS_RESOURCE)?
        .clone();

    let mut owners = BTreeMap::new();
    let mut bodies = BTreeMap::new();
    for member in source.roster()? {
        let character = member.role.raw();
        let name = member.name;
        for row in &member.costumes {
            let costume = row.slot;
            let (filename, variant, owner) = (row.package.as_str(), &row.variant, &row.battle);
            let weapon_prop = props.get(&(character, costume));
            if let Some((previous, previous_prop)) = owners.insert(owner, (filename, weapon_prop)) {
                (previous_prop == weapon_prop).require("aliased costume prop policy differs")?;
                previous
                    .eq_ignore_ascii_case(filename)
                    .require_with(|| format!("conflicting battle costume {owner}"))?;
                continue;
            }
            eprintln!("  Battle party model: {name}/{variant}");
            let package = source.package(filename)?;
            (3..=258)
                .contains(&package.len())
                .require("invalid party battle motion count")?;
            let descriptor = package.name(0, "missing battle body")?;
            let field = source.package(image.pointer(row.field_pointer)?)?;
            // The GC importer also shares field geometry with battle. Reuse only
            // when the native descriptor identifies exactly the same body.
            let (mut parts, rig, mesh_root) = if field
                .reference(0)?
                .is_some_and(|name| name.eq_ignore_ascii_case(descriptor))
                && package.reference(1)?.is_none()
            {
                let document: Model = inputs.entry(&row.field)?;
                (
                    document.parts,
                    model::Rig::read(&source.require(descriptor)?)?,
                    inputs,
                )
            } else {
                let bodies = [descriptor, package.reference(1)?.unwrap_or("")];
                let (mut preview, native) = job.model(owner.as_str()).preview(bodies, &[])?;
                preview.parts[0].scene.appearance =
                    Some(model::party_appearance(&native.materials)?);
                (
                    preview.parts.into_iter().map(|part| part.scene).collect(),
                    native.rig,
                    library.into(),
                )
            };
            (parts.len() == 2).require("battle body needs its body and outline")?;
            let mesh = mesh_root.bytes(&parts[0].mesh)?;
            let skeleton = Skeleton::from_glb(&mesh)?;
            let dynamics = parts[0].secondary_motion.clone();
            parts[1].secondary_motion = dynamics.clone();
            let attachments = skeleton
                .bones
                .iter()
                .map(|bone| &bone.name)
                .filter(|name| name.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("kk")));
            let attachment_nodes: BTreeMap<_, _> = read_table(attachments, |name| {
                Ok((u8::from_str_radix(&name[2..], 16)?, name.clone()))
            })?;
            (!attachment_nodes.is_empty()).require("missing battle weapon targets")?;
            let mut selected = BTreeMap::new();
            let mut null_motions = BTreeSet::new();
            for index in 2..package.len() {
                let slot = u16::try_from(index - 2)?;
                if let Some(name) = package.reference(index)? {
                    selected.insert(slot, name);
                } else {
                    null_motions.insert(slot);
                }
            }
            if character == 1 {
                declare!(selected, 100 => duel, "duel motion slot collision");
                null_motions.remove(&100);
            }
            let actor = ActorRig::new(&rig, &skeleton, &dynamics);
            let mut bank = Clips::new(format!("{owner}/motions"));
            let clips = read_rows(selected, |(slot, name)| {
                name.to_ascii_lowercase()
                    .ends_with(".toanmb")
                    .require_with(|| format!("unknown battle motion {name}"))?;
                let animation = Animation::read(&source.require(name)?)?;
                let member = resonance_content::battle_motion::name(slot);
                actor.animation(&mut bank, &member, slot, &animation)
            })?;
            bank.write(library)?;
            for part in &mut parts {
                part.autoplay = false;
                part.clips.clone_from(&clips);
            }
            crate::corrections::Owner::Battle(character, costume).apply(&mut parts);
            library.publish(
                owner,
                &PartyDefinition {
                    body: attachment_nodes,
                    parts,
                    null_motions,
                    wings: (character == 2).then(|| wings_key.clone()),
                    weapon_prop: weapon_prop.cloned(),
                    victory: Selection {
                        file: format!("battle/party/{name}/victory.jsonc"),
                        costume: variant.clone(),
                    },
                },
            )?;
            bodies.insert(owner.clone(), (rig, skeleton));
        }
    }
    Ok(bodies)
}
