//! Native field scripts with localized dialogue and optional collision meshes.

use crate::field_actors;
use crate::prelude::*;
use crate::{
    audio_fields,
    corrections::messages,
    field_directory,
    script::{self, Script},
};
use resonance_content::field::{
    CollisionGroup, collision_mesh,
    document::{Actors, Collision, Definition, Key, ModelBinding},
};
use symphonia_constants::FieldId;
use symphonia_script::compiler::scenario::Context as ScriptContext;
use symphonia_script::{NativeCall, scenario};

/// A single field owns the metadata written after its visuals and recordings
/// are resolved. Native files and the script VM are released after each field.
pub(crate) struct Field {
    pub id: u32,
    pub key: Key,
    pub declared: BTreeSet<u32>,
    pub definition: Definition,
    pub actors: Actors,
    // These packages use the original disc layout. Assign their names after
    // ordinary Steam packages have claimed their shared selectors.
    pub retained: Vec<(u32, String)>,
    pub services: Vec<u32>,
    pub media: audio_fields::Selectors,
}

pub(crate) fn prepare(
    source: &Source,
    library: &Path,
    id: u32,
    key: &Key,
    package: &Package<'_>,
) -> Result<Field> {
    let (path, script, collision) = scenario(source, library, id, key, package)?;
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
        definition: Definition {
            script: path,
            scene: format!("{key}/scene.jsonc"),
            actors: format!("{key}/actors.jsonc"),
            collision,
            ring_scenery: match id {
                412..=415 => resonance_content::field::RingScenery::Bomb,
                492..=498 => resonance_content::field::RingScenery::Bubble,
                511..=518 => resonance_content::field::RingScenery::Sunlight,
                _ => resonance_content::field::RingScenery::None,
            },
            entry: None,
            interactions: Vec::new(),
            audio: Default::default(),
            movies: Default::default(),
            battle_music: None,
        },
        actors: Actors {
            dynamic_resources: dynamic,
            models: vec![ModelBinding::Group {
                group: "party".into(),
            }],
            ..Default::default()
        },
        retained: Vec::new(),
        services: field_actors::service_models(program, analysis),
        media: audio_fields::Selectors::read(&script)?,
    })
}

fn scenario(
    source: &Source,
    library: &Path,
    id: u32,
    key: &Key,
    package: &Package<'_>,
) -> Result<(String, Script, Option<String>)> {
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

    Ok((path, scenario, collision))
}

/// Refresh only the script and collision. A focused cook retains authored
/// entry tasks, media and scene overrides from the admitted library.
pub(crate) fn update(
    source: &Source,
    inputs: &Path,
    library: &Path,
    selected: Option<u32>,
) -> Result<Vec<String>> {
    let fields = field_directory::bindings(inputs)?;
    if let Some(id) = selected {
        fields.target(id)?;
    }
    let mut retired = Vec::new();
    for (id, key) in fields
        .iter()
        .filter(|(id, _)| selected.is_none_or(|only| only == *id))
    {
        eprintln!("  Field source: {key} ({id})");
        let bytes = field_directory::archive(source, id)?;
        let package = Package::parse(bytes.as_ref())?;
        let (script, _, collision) = scenario(source, library, id, key, &package)?;
        let mut field: Definition = inputs.entry(key)?;
        field.script = script;
        if collision.is_none() {
            retired.push(format!("{key}/collision.glb"));
        }
        field.collision = collision;
        library.publish(key, &field)?;
    }
    Ok(retired)
}

pub(crate) fn optional_section(bytes: &[u8], index: usize) -> Result<Option<&[u8]>> {
    native!(be bytes; count: offset @ 0 =>
        count > index && count <= bytes.len().saturating_sub(4) / 4,
            "invalid field section table");
    crate::native_archive::battle_member(
        bytes,
        4 + index * 4,
        4..4 + count * 4,
        "invalid field section offset",
    )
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
    // Record extents are checked once below. Complete vectors are grouped
    // directly from the packed scalar arrays, without a second offset walk.
    fn triples<const W: usize, T>(bytes: &[u8], decode: fn([u8; W]) -> T) -> Vec<[T; 3]> {
        let components = bytes.as_chunks::<W>().0;
        map_rows(components.as_chunks::<3>().0, |row| row.map(decode))
    }
    // Actor packages use short triangle indices even when the first header
    // word is nonzero. Field ground/region sections encode that choice there.
    let compact = !short_indices && word(bytes, 0)? != 0;
    let (header, stride, count) = if compact {
        (4, 16, word(bytes, 0)? as usize)
    } else {
        (8, 20, word(bytes, 4)? as usize)
    };
    requirements!("truncated field collision groups" =>
        count <= bytes.len().saturating_sub(header) / stride
    );
    let table_end = header + count * stride;
    let geometry = |at: usize, length: usize| {
        let start = word(bytes, at)? as usize;
        let error = "field collision geometry exceeds source";
        ensure!(start >= table_end, error);
        bytes
            .get(start..)
            .and_then(|tail| tail.get(..length))
            .context(error)
    };
    read_rows((header..table_end).step_by(stride), |at| {
        let vertices = geometry(at + 4, usize::from(half(bytes, at)?) * 12)?;
        let triangle_count = usize::from(half(bytes, at + 2)?);
        let triangles = geometry(at + 8, triangle_count * if compact { 3 } else { 6 })?;
        let group = CollisionGroup {
            surface: word(bytes, at + 12)?,
            vertices: triples(vertices, f32::from_le_bytes),
            triangles: if compact {
                triples(triangles, |[byte]| u16::from(byte))
            } else {
                triples(triangles, u16::from_le_bytes)
            },
        };
        group.validate()?;
        Ok(group)
    })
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
        library.save_bytes(path, &collision_mesh::encode(collision)?)?;
    }
    Ok(path)
}
