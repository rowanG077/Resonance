//! Native field scripts with localized dialogue and optional collision meshes.

use crate::dol;
use crate::{
    audio_fields, corrections::messages, field_directory, package::Package, script, script::Script,
    source::Source,
};
use crate::{authoring, field_actors, output};
use anyhow::{Context, Result, ensure};
use resonance_content::field::{
    CollisionGroup, collision_mesh,
    document::{Collision, Definition, Key},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::FieldId;
use symphonia_script::{NativeCall, scenario};
use symphonia_script_compiler::scenario::Context as ScriptContext;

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
        let package = Package::parse(bytes.as_ref())?;
        let native = package.name(6, "field has no scenario member")?;
        let mut original_voices = BTreeSet::new();
        let (path, mut scenario) = script::cook(
            source,
            library,
            key.as_str(),
            ScriptContext::FieldScene(u16::try_from(id)?),
            |source| messages::scenario(source, id, native, &mut original_voices),
        )
        .with_context(|| format!("field {id} scenario {native}"))?;
        scenario.voices.extend(original_voices);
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
        let collision = write_collision(library, key, &collision)?;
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
            base(id, key, collision)
        };
        output::resource(library, key, &definition)?;
    }
    Ok((selections_by_field, retired))
}

pub(crate) fn optional_section(bytes: &[u8], index: usize) -> Result<Option<&[u8]>> {
    let count = dol::u32(bytes, 0)? as usize;
    ensure!(
        count > index && count <= bytes.len().saturating_sub(4) / 4,
        "invalid field section table"
    );
    let table_end = 4 + count * 4;
    let (offsets, _) = bytes[4..table_end].as_chunks::<4>();
    let start = u32::from_be_bytes(offsets[index]) as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= table_end && start < bytes.len(),
        "invalid field section offset"
    );
    let end = offsets
        .iter()
        .map(|&offset| u32::from_be_bytes(offset) as usize)
        .filter(|&at| at > start && at <= bytes.len())
        .min()
        .unwrap_or(bytes.len());
    Ok(Some(&bytes[start..end]))
}

pub fn field_name(id: usize) -> String {
    u16::try_from(id)
        .ok()
        .and_then(|raw| FieldId::try_from(raw).ok())
        .and_then(FieldId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("field-{id:04}"))
}

/// Field and world meshes may use compact indices. Actor meshes use halfwords.
pub(crate) fn collision_groups(bytes: &[u8], short_indices: bool) -> Result<Vec<CollisionGroup>> {
    use crate::le::{half, word};
    // Actor packages use short triangle indices even when the first header
    // word is nonzero. Field ground/region sections encode that choice there.
    let compact = !short_indices && word(bytes, 0)? != 0;
    let (header, stride, index_bytes, count) = if compact {
        (4, 16, 1, word(bytes, 0)? as usize)
    } else {
        (8, 20, 2, word(bytes, 4)? as usize)
    };
    ensure!(
        count <= bytes.len().saturating_sub(header) / stride,
        "truncated field collision groups"
    );
    let table_end = header + count * stride;
    let mut groups = Vec::with_capacity(count);
    for index in 0..count {
        let at = header + index * stride;
        let vertex_count = half(bytes, at)? as usize;
        let triangle_count = half(bytes, at + 2)? as usize;
        let vertices_at = word(bytes, at + 4)? as usize;
        let triangles_at = word(bytes, at + 8)? as usize;
        ensure!(
            vertices_at >= table_end
                && vertices_at
                    .checked_add(vertex_count * 12)
                    .is_some_and(|end| end <= bytes.len())
                && triangles_at >= table_end
                && triangles_at
                    .checked_add(triangle_count * 3 * index_bytes)
                    .is_some_and(|end| end <= bytes.len()),
            "field collision geometry exceeds source"
        );
        let vertices = (0..vertex_count)
            .map(|vertex| {
                let at = vertices_at + vertex * 12;
                Ok([
                    f32::from_bits(word(bytes, at)?),
                    f32::from_bits(word(bytes, at + 4)?),
                    f32::from_bits(word(bytes, at + 8)?),
                ])
            })
            .collect::<Result<Vec<_>>>()?;
        let triangles = (0..triangle_count)
            .map(|triangle| {
                let at = triangles_at + triangle * 3 * index_bytes;
                if compact {
                    Ok([bytes[at] as u16, bytes[at + 1] as u16, bytes[at + 2] as u16])
                } else {
                    Ok([half(bytes, at)?, half(bytes, at + 2)?, half(bytes, at + 4)?])
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let group = CollisionGroup {
            surface: word(bytes, at + 12)?,
            vertices,
            triangles,
        };
        group.validate()?;
        groups.push(group);
    }
    Ok(groups)
}

fn collision_path(owner: &Key, collision: &Collision) -> Option<String> {
    collision
        .ground
        .iter()
        .chain(&collision.regions)
        .any(|group| !group.triangles.is_empty())
        .then(|| format!("{owner}/collision.glb"))
}

/// Empty collision tables do not own a GLB or a reference in the field entry.
pub fn write_collision(
    library: &Path,
    owner: &Key,
    collision: &Collision,
) -> Result<Option<String>> {
    let path = collision_path(owner, collision);
    if let Some(path) = &path {
        crate::output::write(&library.join(path), &collision_mesh::encode(collision)?)?;
    }
    Ok(path)
}

fn base(id: u32, key: &Key, collision: Option<String>) -> Definition {
    Definition {
        entry: None,
        interactions: Vec::new(),
        script: format!("{key}/scenario.sym"),
        scene: format!("{key}/scene.jsonc"),
        actors: format!("{key}/actors.jsonc"),
        collision,
        audio: Default::default(),
        movies: Default::default(),
        battle_music: None,
        ring_scenery: match id {
            412..=415 => resonance_content::field::RingScenery::Bomb,
            492..=498 => resonance_content::field::RingScenery::Bubble,
            511..=518 => resonance_content::field::RingScenery::Sunlight,
            _ => resonance_content::field::RingScenery::None,
        },
    }
}
