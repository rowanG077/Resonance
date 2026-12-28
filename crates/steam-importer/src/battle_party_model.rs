//! Native battle motion banks bind to the ordinary party bodies and GC documents.
use crate::character_dynamics as dynamics;
use crate::{
    animation::{Animation, Clips},
    battle_party_mappings, model,
    package::Package,
    preview_model,
    source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    SceneClip,
    animation::Skeleton,
    battle_model::document::{PartyDefinition, take_part_animations},
    battle_victory::document::Selection,
    field::{COLETTE_WINGS_RESOURCE, document::Model},
};
use resonance_importer::{authoring, output};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::PartyCharacterId;
mod props;

pub(crate) fn cook(source: &Source, inputs: &Path, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let props = props::read(image, &crate::equipment::source_bindings(source)?)?;
    let enemy = source.require(crate::monsters::package(image, 242)?)?;
    let duel =
        preview_model::reference(&enemy, 0x20 + 60 * 4)?.context("missing Lloyd duel motion")?;
    // The resident col_wing.pac model includes battle's idle clip in slot 12.
    let wings_key = resonance_importer::mesh_mappings::source_bindings()?
        .target(COLETTE_WINGS_RESOURCE)?
        .clone();

    let mut owners = BTreeMap::new();
    for character in 1..=9u8 {
        let name = PartyCharacterId::try_from(character)?
            .resource_name()
            .context("unnamed party")?;
        for costume in 0..7u8 {
            let variant = battle_party_mappings::costume_name(image, character, costume)?;
            let owner = battle_party_mappings::source_key(image, character, costume)?;
            let filename = battle_party_mappings::source_name(image, character, costume)?;
            let weapon_prop = props.get(&(character, costume));
            if let Some((previous, previous_prop)) =
                owners.insert(owner.clone(), (filename, weapon_prop))
            {
                ensure!(
                    previous_prop == weapon_prop,
                    "aliased costume prop policy differs"
                );
                ensure!(
                    previous.eq_ignore_ascii_case(filename),
                    "conflicting battle costume {owner}"
                );
                continue;
            }
            eprintln!("  Battle party model: {name}/{variant}");
            let bytes = source.require(filename)?;
            let package = Package::parse(&bytes)?;
            ensure!(
                (3..=258).contains(&package.len()),
                "invalid party battle motion count"
            );
            let descriptor = package.reference(0)?.context("missing battle body")?;
            let field = source.require(crate::character_models::field_package(
                image,
                u32::from(character),
                costume,
            )?)?;
            let field = Package::parse(&field)?;
            // The GC importer also shares field geometry with battle. Reuse only
            // when the native descriptor identifies exactly the same body.
            let (mut parts, rig, mesh_root) = if field
                .reference(0)?
                .is_some_and(|name| name.eq_ignore_ascii_case(descriptor))
                && package.reference(1)?.is_none()
            {
                let key = crate::character_models::source_key(character, costume)?;
                let document: Model = authoring::read_json(inputs, &key.entry_path())?;
                (
                    document.parts,
                    model::Rig::read(&source.require(descriptor)?)?,
                    inputs,
                )
            } else {
                let (mut preview, native) = preview_model::cook(
                    source,
                    library,
                    [descriptor, package.reference(1)?.unwrap_or("")],
                    owner.as_str(),
                    &[],
                )?;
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
            let attachment_nodes = skeleton
                .bones
                .iter()
                .filter_map(|bone| {
                    bone.name
                        .to_ascii_lowercase()
                        .strip_prefix("kk")
                        .map(|suffix| Ok((u8::from_str_radix(suffix, 16)?, bone.name.clone())))
                })
                .collect::<Result<BTreeMap<_, _>>>()?;
            ensure!(
                !attachment_nodes.is_empty(),
                "missing battle weapon targets"
            );
            let mut selected = BTreeMap::new();
            let mut null_motions = BTreeSet::new();
            for index in 2..package.len() {
                let slot = u16::try_from(index - 2)?;
                if let Some(name) = package.reference(index)? {
                    selected.insert(slot, name.to_owned());
                } else {
                    null_motions.insert(slot);
                }
            }
            if character == 1 {
                ensure!(
                    selected.insert(100, duel.clone()).is_none(),
                    "duel motion slot collision"
                );
                null_motions.remove(&100);
            }
            let mut bank = Clips::new(format!("{owner}/motions"));
            let mut clips = Vec::with_capacity(selected.len());
            for (slot, name) in selected {
                ensure!(
                    name.to_ascii_lowercase().ends_with(".toanmb"),
                    "unknown battle motion {name}"
                );
                let animation = Animation::read(&source.require(&name)?)?;
                let pose_chains = dynamics::pose_chains(&animation, &rig, &dynamics);
                let motion = animation.bind(&rig, &skeleton)?;
                let path = bank.push(
                    &resonance_content::battle_motion::name(slot),
                    &motion,
                    &skeleton,
                )?;
                clips.push(SceneClip {
                    pose_chains,
                    ..output::clip(path, slot, None)
                });
            }
            bank.write(library)?;
            for part in &mut parts {
                part.autoplay = false;
                part.clips = clips.clone();
            }
            let animations = take_part_animations(&mut parts);
            output::resource(
                library,
                &owner,
                &PartyDefinition {
                    attachment_nodes,
                    parts,
                    animations,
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
