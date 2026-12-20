//! Native field scripts with localized dialogue and optional collision meshes.

use crate::prelude::*;
use crate::{
    corrections::messages,
    script::{self, Script},
};
use resonance_content::field::{
    CollisionGroup, collision_mesh,
    document::{Actors, Collision, Definition, Key, ModelBinding},
};
use symphonia_constants::{CasinoCue, FieldId, SessionCommand};
use symphonia_script::compiler::scenario::Context as ScriptContext;
use symphonia_script::scenario::calls;

/// A single field owns the metadata written after its visuals and recordings
/// are resolved. Native files and the script VM are released after each field.
pub(crate) struct Field {
    pub id: u32,
    pub key: Key,
    pub definition: Definition,
    pub actors: Actors,
    // These packages use the original disc layout. Assign their names after
    // ordinary Steam packages have claimed their shared selectors.
    pub retained: Vec<(u32, String)>,
    pub selectors: Selectors,
}

/// One walk of the scene script discovers all dependencies. Keep direct movie
/// requests ahead of session selections and distinguish native voice calls from dialogue.
#[derive(Default)]
pub(crate) struct Selectors {
    pub declared: BTreeSet<u32>,
    pub services: Vec<u32>,
    pub audio: script::Media,
    pub movies: Vec<Option<i32>>,
    pub dynamic_voice_call: bool,
    dynamic_resources: bool,
}
impl Selectors {
    fn read(script: &Script) -> Result<Self> {
        use symphonia_script::NativeCall::*;
        let mut field = Self::default();
        let mut indirect = Vec::new();
        let mut replays = Vec::new();
        let (mut save, mut chest) = (false, false);
        calls::visit(&script.analysis, |site| {
            match site.call {
                ResolveScriptResource => match site.arguments()?[0] {
                    // Packed field-local selectors use the full signed VM word.
                    Some(id) => {
                        field.declared.insert(id as u32);
                    }
                    None => indirect.push(site.pc),
                },
                CreateSavePoint | CreateSealedSavePoint => save = true,
                CreateTreasureChest => chest = true,
                PlayMovieBlocking => field.movies.push(site.arguments()?[0]),
                ConfigureSession => {
                    let args = site.arguments()?;
                    if args[0].is_none_or(|command| command == SessionCommand::ReplayMovie.raw()) {
                        replays.push(args[1]);
                    }
                    if args[0].is_none_or(|command| command == SessionCommand::Casino.raw()) {
                        field.audio.effects.extend(
                            CasinoCue::ALL
                                .iter()
                                .filter_map(|cue| u32::try_from(cue.raw()).ok()),
                        );
                    }
                }
                _ => field.audio.observe(site, false)?,
            }
            Ok(())
        })?;
        field.movies.extend(replays);
        if !indirect.is_empty() {
            let finite = calls::finite_arguments(&script.analysis, ResolveScriptResource);
            for pc in indirect {
                if let Some(possible) = finite.get(&pc) {
                    field.declared.extend(possible.iter().map(|id| *id as u32));
                } else {
                    field.dynamic_resources = true;
                }
            }
        }
        let groups = &crate::field_services::RESOURCES;
        if save {
            field.services.push(groups[0]);
        }
        if chest {
            field.services.extend_from_slice(&groups[1..]);
        }
        // PlayVoice requires an archive in the high word. Dialogue can use a bare ID.
        field.dynamic_voice_call = field.audio.voices.contains(&None);
        field
            .audio
            .voices
            .retain(|voice| voice.is_some_and(|id| id >= 1 << 16));
        field.audio.voices.extend(&script.voices);
        Ok(field)
    }
}

pub(crate) fn prepare(job: Import<'_>, id: u32, key: &Key, package: &Package<'_>) -> Result<Field> {
    let (path, script, collision) = scenario(job, id, key, package)?;
    let selectors = Selectors::read(&script)?;
    Ok(Field {
        id,
        key: key.clone(),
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
            dynamic_resources: selectors.dynamic_resources,
            models: vec![ModelBinding::Group {
                group: "party".into(),
            }],
            ..Default::default()
        },
        retained: Vec::new(),
        selectors,
    })
}

fn scenario(
    job: Import<'_>,
    id: u32,
    key: &Key,
    package: &Package<'_>,
) -> Result<(String, Script, Option<String>)> {
    let source = job.source;
    let native = package.name(6, "field has no scenario member")?;
    let mut original_voices = BTreeSet::new();
    let (path, mut scenario) = script::cook(
        job,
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
    let collision = write_collision(job.output, key, &collision)?;

    Ok((path, scenario, collision))
}

/// Refresh only the script and collision. A focused cook retains authored
/// entry tasks, media and scene overrides from the admitted library.
pub(crate) fn update(job: Import<'_>, selected: Option<u32>) -> Result<Vec<String>> {
    let fields: NativeBindings<Definition> =
        job.inputs().load(resonance_content::library::FIELDS)?;
    if let Some(id) = selected {
        fields.target(id)?;
    }
    let mut retired = Vec::new();
    for (id, key) in fields
        .iter()
        .filter(|(id, _)| selected.is_none_or(|only| only == *id))
    {
        eprintln!("  Field source: {key} ({id})");
        let bytes = job.source.field(id)?;
        let package = Package::parse(bytes.as_ref())?;
        let (script, _, collision) = scenario(job, id, key, &package)?;
        if collision.is_none() {
            retired.push(format!("{key}/collision.glb"));
        }
        refresh_definition(job.inputs(), job.output, key, script, collision)?;
    }
    Ok(retired)
}

/// A field-script update owns these two properties. The remaining fields
/// and their translations may have been supplied by a scene author.
pub(crate) fn refresh_definition(
    inputs: output::Inputs<'_>,
    stage: &Path,
    key: &Key,
    script: String,
    collision: Option<String>,
) -> Result<()> {
    use serde_json::Value;
    let bind = |mut field: Definition| {
        field.script.clone_from(&script);
        field.collision.clone_from(&collision);
        field
    };
    let field = bind(inputs.entry(key)?);
    stage.publish(key, &field)?;
    for language in Language::ALL {
        let path = resonance_content::localization::path(language, &key.entry_path());
        let Some(mut edits) = inputs.optional_json::<BTreeMap<String, Value>>(&path)? else {
            continue;
        };
        // A root replacement precedes any more specific JSON pointers.
        if let Some(full) = edits.get_mut("") {
            *full = serde_json::to_value(bind(serde_json::from_value(full.take())?))?;
        }
        edits.remove("/script");
        edits.remove("/collision");
        if !edits.is_empty() {
            stage.save(path, &edits)?;
        }
    }
    Ok(())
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
    (count <= bytes.len().saturating_sub(header) / stride)
        .require("truncated field collision groups")?;
    let table_end = header + count * stride;
    let geometry = |at: usize, length: usize| {
        let start = word(bytes, at)? as usize;
        let error = "field collision geometry exceeds source";
        (start >= table_end).require(error)?;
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
