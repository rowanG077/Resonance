//! Materialize one editable file from the selected library. The game itself
//! reads the original bank and never needs these standalone copies.
use crate::{
    animation::Bank,
    library::{Library, StreamReader},
    localization,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::{flac, texture};
use std::io::Cursor;

mod glb;
pub(crate) use glb::clip;

/// Generate editable rows from an author's GLB without opening a game library.
pub fn index_glb(bank: &str, path: &str) -> Result<Vec<u8>> {
    let source = super::Binding::file(path);
    source.validate()?;
    ensure!(source.extension() == "glb", "expected a GLB in _packed/");
    let root = crate::library::Source::directory(std::path::Path::new("."))?;
    let clips = Bank::parse(&root.read_media(path)?)?;
    let mut members = std::collections::BTreeMap::new();
    let mut spellings = std::collections::HashSet::new();
    for clip in clips.clip_names() {
        let name = format!("{bank}#{clip}");
        super::validate_name(&name)
            .with_context(|| format!("invalid bank or clip name {name:?}"))?;
        ensure!(
            spellings.insert(clip.to_ascii_lowercase()),
            "case-conflicting clip {clip}"
        );
        members.insert(
            name,
            super::Binding {
                selector: super::Selector::Clip(clip.into()),
                ..source.clone()
            },
        );
    }
    ensure!(
        !members.is_empty(),
        "name the animation before indexing {path}"
    );
    Ok(resonance_asset_writer::json::encode(&members)?)
}

/// Keep the exported changes and the exact properties they replace together.
pub(crate) struct Translation {
    pub bytes: std::sync::Arc<[u8]>,
    pub properties: Vec<String>,
}

pub(crate) fn translation(selected: &Library, name: &str) -> Result<Translation> {
    let base = selected.unlocalized()?.snapshot().json(name, JSON_LIMIT)?;
    let translated = selected.snapshot().json(name, JSON_LIMIT)?;
    let changes = localization::difference(&base, &translated);
    // Convert pointers from the sparse document to the same property notation
    // as patch provenance. A numeric object key is distinct from an array index.
    let mut properties = Vec::with_capacity(changes.len());
    for pointer in changes.keys() {
        let mut path = String::from("$");
        let mut value = &translated;
        for segment in pointer.split('/').skip(1) {
            let key = segment.replace("~1", "/").replace("~0", "~");
            if value.is_array() {
                path.push_str(&format!("[{key}]"));
                value = &value[key.parse::<usize>()?];
            } else {
                path.push_str(&format!("[{key:?}]"));
                value = &value[&key];
            }
        }
        properties.push(path);
    }
    Ok(Translation {
        bytes: resonance_asset_writer::json::encode(&changes)?.into(),
        properties,
    })
}

/// Write the selected document, including patches, without changing the bytes
/// used by gameplay and diffs. Omitting defaults can change untagged enum
/// selection, so only use the shorter form if it restores the exact document.
pub(crate) fn document(library: &Library, name: &str) -> Result<StreamReader> {
    let bytes = library.snapshot().read(name, JSON_LIMIT)?;
    let (graph, schema) = library.document_schema(name)?;
    let value = if let Ok(sparse) = graph.omit_defaults(schema, serde_json::from_slice(&bytes)?)
        && let Ok(restored) = graph.normalize(schema, sparse.clone())
        && serde_json::to_vec(&restored)?.as_slice() == bytes.as_ref()
    {
        sparse
    } else {
        serde_json::from_slice(&bytes)?
    };
    let output = resonance_asset_writer::json::to_vec(&value)?;
    // Whitespace alone must not make a valid document too large to reimport.
    Ok(StreamReader::from_bytes(if output.len() <= JSON_LIMIT {
        output.into()
    } else {
        bytes
    }))
}

/// Check the selected member and return its standalone file from the start.
/// Music and movies can exceed the resident asset budget.
pub(crate) fn media(
    library: &Library,
    name: &str,
    entry: &super::Binding,
    roles: &std::collections::BTreeSet<super::links::Role>,
) -> Result<StreamReader> {
    if let Some(clock) = entry.silence() {
        clock.validate()?;
        let mut output = Cursor::new(Vec::new());
        let mut writer = flac::Writer::new(&mut output, clock.channels, clock.sample_rate)?;
        let mut frames = clock.frames as usize;
        while frames > 0 {
            let count = frames.min(4096);
            writer.write(&[0; 8192][..count * usize::from(clock.channels)])?;
            frames -= count;
        }
        writer.finish(None)?;
        return Ok(StreamReader::from_bytes(output.into_inner().into()));
    }
    let mut snapshot = library.snapshot();
    match entry.extension() {
        "flac" => {
            let stream = snapshot.open_stream(name)?;
            let reader = crate::flac::Reader::new(stream.clone())?;
            if roles.contains(&super::links::Role::Voice) {
                crate::field_audio::Voice::from_format(name, None, reader.format())?;
            }
            reader.verify()?;
            Ok(stream)
        }
        "glb" if roles.contains(&super::links::Role::Motion) => {
            let bytes = snapshot.read(name, ASSET_LIMIT)?;
            let motion = match entry.clip() {
                Some(selected) => clip(&bytes, selected)
                    .with_context(|| format!("extract clip {selected} from {}", entry.source))?
                    .into(),
                None => bytes,
            };
            // A standalone replacement must decode without the original selector.
            Bank::parse(&motion)?.named(None)?;
            Ok(StreamReader::from_bytes(motion))
        }
        "ktx2" => {
            let bytes = snapshot.read(name, ASSET_LIMIT)?;
            if let Some(region) = entry.region() {
                return Ok(StreamReader::from_bytes(
                    texture::extract_page(&bytes, region)?.into(),
                ));
            }
            // Check every mip, then preserve the original encoding for export.
            texture::ktx2(&bytes).with_context(|| format!("decode KTX2 {}", entry.source))?;
            Ok(StreamReader::from_bytes(bytes))
        }
        // Meshes, cameras and movies are standalone files.
        _ => snapshot.open_stream(name),
    }
}
