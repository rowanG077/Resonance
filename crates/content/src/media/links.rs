//! The schema records media fields during admission, so patches keep their
//! usual string semantics. File-only fields use readers without selectors.
use super::Binding;
use anyhow::{Result, ensure};
pub(crate) use resonance_audio::package::RecordingReference as Recording;
use symphonia_script::schema::{AssetSchema, Graph, Shape, TypeId};

macro_rules! media_field {
    ($name:ident, $family:literal) => {
        pub(crate) struct $name;

        impl AssetSchema for $name {
            fn register(graph: &mut Graph) -> TypeId {
                graph.declare::<Self>(|graph| Shape::StringReference {
                    string: graph.register::<String>(),
                    family: concat!("media:", $family).into(),
                })
            }
        }
    };
}

media_field!(Motion, "motion");
media_field!(Texture, "texture");
media_field!(Sprite, "sprite");
media_field!(Voice, "voice");
media_field!(Effect, "effect");
media_field!(ImageFile, "file:image");
media_field!(AudioFile, "file:audio");
media_field!(VideoFile, "file:video");
media_field!(MeshFile, "file:mesh");
media_field!(CameraFile, "file:camera");
media_field!(OverlayFile, "file:overlay");
media_field!(ScriptFile, "file:script");
media_field!(FieldSceneFile, "file:field-scene");
media_field!(FieldActorsFile, "file:field-actors");

/// A field's meaning survives selection. In particular a GLB on disk is
/// not necessarily a motion.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Role {
    Motion,
    Texture,
    Sprite,
    Mesh,
    Camera,
    Video,
    Voice,
    Recording,
    SoundRecipe,
    Overlay,
    Script,
    FieldScene,
    FieldActors,
    Program,
}

pub(crate) fn check(kind: &str, name: &str, entry: Option<&Binding>) -> Result<Role> {
    use Role::*;
    let (role, expected) = match kind {
        "motion" => (Motion, "glb"),
        "file:mesh" => (Mesh, "glb"),
        "file:camera" => (Camera, "glb"),
        "file:script" => (Script, "sym"),
        // Check these documents by their registered type in the final inventory.
        "file:field-scene" => return Ok(FieldScene),
        "file:field-actors" => return Ok(FieldActors),
        "effect" if name.ends_with(".jsonc") => (SoundRecipe, "jsonc"),
        "file:overlay" if name.ends_with(".jsonc") => (Overlay, "jsonc"),
        "texture" | "file:image" | "file:overlay" => (Texture, "ktx2"),
        "sprite" => (Sprite, "ktx2"),
        "file:video" => (Video, "m1v"),
        "voice" => (Voice, "flac"),
        "recording" | "effect" | "file:audio" | "sample" => (Recording, "flac"),
        _ => anyhow::bail!("unknown media kind {kind}"),
    };
    let actual = entry.map_or_else(|| super::extension(name), Binding::extension);
    ensure!(
        actual == expected,
        "expected {expected} {kind} for {name}, found extension {actual:?}"
    );
    if let Some(entry) = entry {
        ensure!(
            role != Texture || entry.region().is_none(),
            "expected a whole texture for {name}, found a sprite region in {}",
            entry.source
        );
        ensure!(
            role != Recording || entry.silence().is_none(),
            "expected a recording for {name}, found a silence clock"
        );
    }
    Ok(role)
}
