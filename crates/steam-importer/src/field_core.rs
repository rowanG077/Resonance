//! Native field scripts with localized dialogue and optional collision meshes.

use crate::{
    audio_fields, field_directory, package::Package, pe, script, script_audio::Script,
    source::Source,
};
use anyhow::{Context, Result};
use resonance_content::field::{
    CollisionGroup,
    document::{Collision, Definition, Key},
};
use resonance_importer::{authoring, field_actors, field_core, field_definition, output};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_script::{NativeCall, scenario};
use symphonia_script_compiler::scenario::Context as ScriptContext;

pub(crate) fn companion(source: &Source, name: &str) -> Result<Option<Vec<u8>>> {
    // Archive reads normally fall back to English. Pair only files from
    // the same archive when looking up a localized message by slot.
    if source.has_localized(&format!("{name}_")) != source.has_localized(name) {
        return Ok(None);
    }
    source.read(name)
}

/// Steam's updated .bin_ can leave slots to the matching .bin. Retain the
/// updated executable and every non-placeholder line, even in a mixed table.
pub(crate) fn scenario(source: &Source, name: &str) -> Result<(Vec<u8>, script::TextEncoding)> {
    let (bytes, encoding) = source.scenario(name)?;
    let current = script::NativeMessages::read(&bytes)?;
    let missing = |body: &[u8]| body == [0] || body == b"[JP]\0";
    if current.lines.iter().any(|body| missing(body))
        && let Some(original) = companion(source, name)?
    {
        let old = script::NativeMessages::read(&original)?;
        if current.lines.len() == old.lines.len() {
            let filled = current.rewrite(|slot, body| {
                let alternate = old.lines[slot];
                Ok(Cow::Borrowed(
                    if missing(body)
                        && !missing(alternate)
                        && script::decodable_line(alternate, encoding)
                    {
                        alternate
                    } else {
                        body
                    },
                ))
            })?;
            return Ok((filled, encoding));
        }
    }
    Ok((bytes, encoding))
}

pub(crate) fn collision_groups(bytes: &[u8], short_indices: bool) -> Result<Vec<CollisionGroup>> {
    field_core::decode_collision_groups(bytes, short_indices, pe::word, pe::half)
}

/// Keep only the normalized scenario's resource selections for later field passes.
pub(crate) struct Field {
    pub id: u32,
    pub key: Key,
    pub declared: BTreeSet<u32>,
    pub dynamic: bool,
    pub services: Vec<u32>,
    pub media: audio_fields::Selectors,
}

fn selections(id: u32, key: &Key, script: &Script) -> Result<Field> {
    let (program, analysis) = (&script.program, &script.analysis);
    let call = NativeCall::ResolveScriptResource;
    let arguments = scenario::calls::analyzed_arguments(program, analysis, call)?;
    let finite = if arguments.values().any(|args| args[0].is_none()) {
        scenario::calls::finite_arguments(program, analysis, call)
    } else {
        BTreeMap::new()
    };
    let mut declared = BTreeSet::new();
    let mut dynamic = false;
    // Packed field-local selectors use the signed VM argument's full bit pattern.
    for (pc, args) in arguments {
        if let Some(resource) = args[0] {
            declared.insert(resource as u32);
        } else if let Some(possible) = finite.get(&pc) {
            declared.extend(possible.iter().map(|id| *id as u32));
        } else {
            dynamic = true;
        }
    }
    Ok(Field {
        id,
        key: key.clone(),
        declared,
        dynamic,
        services: field_actors::service_models(program, analysis),
        media: audio_fields::Selectors::read(script)?,
    })
}

pub(crate) fn cook(
    source: &Source,
    inputs: &Path,
    library: &Path,
    selected: Option<u32>,
) -> Result<(Vec<Field>, Vec<String>)> {
    let fields = field_directory::bindings(inputs)?;
    let mut selections_by_field = Vec::new();
    let mut retired = Vec::new();
    if let Some(id) = selected {
        fields.target(id)?;
    }
    for (id, key) in fields
        .iter()
        .filter(|(id, _)| selected.is_none_or(|only| only == *id))
    {
        eprintln!("  Field source: {key} ({id})");
        let bytes = field_directory::archive(source, id)?;
        let package = Package::parse(&bytes)?;
        let native = package
            .reference(6)?
            .context("field has no scenario member")?;
        let (path, scenario) = script::cook(
            source,
            library,
            key.as_str(),
            ScriptContext::FieldScene(u16::try_from(id)?),
            |source| scenario(source, native),
        )
        .with_context(|| format!("field {id} scenario {native}"))?;
        let member = |index| -> Result<Vec<CollisionGroup>> {
            package
                .reference(index)?
                .map(|name| {
                    collision_groups(&source.require(name)?, false)
                        .with_context(|| format!("field {id} collision {name}"))
                })
                .transpose()
                .map(Option::unwrap_or_default)
        };
        let collision = Collision {
            ground: member(4)?,
            regions: member(5)?,
        };
        let collision = field_core::write_collision(library, key, &collision)?;
        let definition = if inputs != library {
            // A focused recook retains the field's authored entry task, media
            // selections and scene overrides. Only our collision file can retire.
            let mut field: Definition = authoring::read_json(inputs, &key.entry_path())?;
            field.script = path;
            if collision.is_none() {
                retired.push(format!("{key}/collision.glb"));
            }
            field.collision = collision;
            field
        } else {
            selections_by_field.push(
                selections(id, key, &scenario)
                    .with_context(|| format!("field {id} resource selections"))?,
            );
            field_definition::base(id, key, collision)
        };
        output::resource(library, key, &definition)?;
    }
    Ok((selections_by_field, retired))
}
