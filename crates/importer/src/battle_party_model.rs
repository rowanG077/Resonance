//! Native battle motion banks bind to the ordinary party bodies and GC documents.
use crate::{
    animation::{ActorRig, Animation, Clips},
    battle_party_mappings, model,
    prelude::*,
};
use resonance_content::{
    animation::Skeleton,
    battle_model::document::PartyDefinition,
    battle_victory::document::Selection,
    field::{COLETTE_WINGS_RESOURCE, document::Model},
};
use symphonia_constants::PartyCharacterId;
mod props;

pub(crate) fn cook(source: &Source, inputs: &Path, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let props = props::read(image, &crate::equipment::source_bindings(source)?)?;
    let enemy = source.enemy(242)?;
    let duel =
        crate::monsters::reference(&enemy, 0x20 + 60 * 4)?.context("missing Lloyd duel motion")?;
    // The resident col_wing.pac model includes battle's idle clip in slot 12.
    let wings_key = crate::mesh_mappings::source_bindings()?
        .target(COLETTE_WINGS_RESOURCE)?
        .clone();

    let mut owners = BTreeMap::new();
    for character in 1..=9u8 {
        let name = PartyCharacterId::try_from(character)?
            .resource_name()
            .context("unnamed party")?;
        for costume in 0..7u8 {
            let (filename, variant) = battle_party_mappings::costume(image, character, costume)?;
            let owner = battle_party_mappings::party_key(name, &variant)?;
            let weapon_prop = props.get(&(character, costume));
            if let Some((previous, previous_prop)) =
                owners.insert(owner.clone(), (filename, weapon_prop))
            {
                requirements! {
                    "aliased costume prop policy differs" => previous_prop == weapon_prop;
                    "conflicting battle costume {owner}" => previous.eq_ignore_ascii_case(filename);
                }
                continue;
            }
            eprintln!("  Battle party model: {name}/{variant}");
            let package = source.package(filename)?;
            ensure!(
                (3..=258).contains(&package.len()),
                "invalid party battle motion count"
            );
            let descriptor = package.name(0, "missing battle body")?;
            let field = source.package(crate::character_models::field_package(
                image,
                u32::from(character),
                costume,
            )?)?;
            // The GC importer also shares field geometry with battle. Reuse only
            // when the native descriptor identifies exactly the same body.
            let (mut parts, rig, mesh_root) = if field
                .reference(0)?
                .is_some_and(|name| name.eq_ignore_ascii_case(descriptor))
                && package.reference(1)?.is_none()
            {
                let key = crate::character_models::source_key(character, costume)?;
                let document: Model = inputs.entry(&key)?;
                (
                    document.parts,
                    model::Rig::read(&source.require(descriptor)?)?,
                    inputs,
                )
            } else {
                let bodies = [descriptor, package.reference(1)?.unwrap_or("")];
                let (mut preview, native) =
                    source.model(library, owner.as_str()).preview(bodies, &[])?;
                preview.parts[0].scene.appearance =
                    Some(model::party_appearance(&native.materials)?);
                (
                    preview.parts.into_iter().map(|part| part.scene).collect(),
                    native.rig,
                    library,
                )
            };
            ensure!(parts.len() == 2, "battle body needs its body and outline");
            let mesh = authoring::read_document(mesh_root, &parts[0].mesh)?;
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
            ensure!(
                !attachment_nodes.is_empty(),
                "missing battle weapon targets"
            );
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
                ensure!(
                    name.to_ascii_lowercase().ends_with(".toanmb"),
                    "unknown battle motion {name}"
                );
                let animation = Animation::read(&source.require(name)?)?;
                let member = resonance_content::battle_motion::name(slot);
                actor.animation(&mut bank, &member, slot, &animation)
            })?;
            bank.write(library)?;
            for part in &mut parts {
                part.autoplay = false;
                part.clips.clone_from(&clips);
            }
            library.publish(
                &owner,
                &PartyDefinition {
                    body: attachment_nodes,
                    parts,
                    null_motions,
                    wings: (character == 2).then(|| wings_key.clone()),
                    weapon_prop: weapon_prop.cloned(),
                    victory: Selection {
                        file: format!("battle/party/{name}/victory.jsonc"),
                        costume: variant,
                    },
                },
            )?;
        }
    }
    Ok(())
}
