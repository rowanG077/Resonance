//! The schema records media fields during admission, so patches keep their
//! usual string semantics. File-only fields use readers without selectors.
use super::Binding;
use crate::prelude::*;
pub(crate) use resonance_audio::package::RecordingReference as Recording;
use symphonia_script::schema::{AssetSchema, Graph, Shape, TypeId};

// A schema marker and the corresponding admission rule are one contract.
// The final inventory checks typed documents independently of file extensions.
macro_rules! media_fields {
    ($($marker:ident: $family:literal => $role:ident $(, $extension:literal)?;)+) => {
        $(
            pub(crate) struct $marker;

            impl AssetSchema for $marker {
                fn register(graph: &mut Graph) -> TypeId {
                    graph.declare::<Self>(|graph| Shape::StringReference {
                        string: graph.register::<String>(),
                        family: concat!("media:", $family),
                    })
                }
            }
        )+

        fn selection(kind: &str) -> Result<(Role, Option<&'static str>)> {
            match kind {
                $($family => Ok((Role::$role,media_fields!(@extension $($extension)?))),)+
                // The audio package owns these two cross-crate schema markers.
                "recording" | "sample" => Ok((Role::Recording,Some("flac"))),
                _ => anyhow::bail!("unknown media kind {kind}"),
            }
        }
    };
    (@extension) => { None };
    (@extension $ext:literal) => { Some($ext) };
}

media_fields! {
    Motion: "motion" => Motion, "glb";
    Texture: "texture" => Texture, "ktx2";
    Sprite: "sprite" => Sprite, "ktx2";
    Voice: "voice" => Voice, "flac";
    ImageFile: "file:image" => Texture, "ktx2";
    AudioFile: "file:audio" => Recording, "flac";
    VideoFile: "file:video" => Video, "m1v";
    MeshFile: "file:mesh" => Mesh, "glb";
    CameraFile: "file:camera" => Camera, "glb";
    OverlayFile: "file:overlay" => Overlay, "jsonc";
    ScriptFile: "file:script" => Script, "sym";
    FieldSceneFile: "file:field-scene" => FieldScene;
    FieldActorsFile: "file:field-actors" => FieldActors;
}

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
    Overlay,
    Script,
    FieldScene,
    FieldActors,
    Program,
}

pub(crate) fn check(kind: &str, name: &str, entry: Option<&Binding>) -> Result<Role> {
    use Role::*;
    let (role, expected) = match selection(kind)? {
        (role, None) => return Ok(role),
        (Overlay, _) if !name.ends_with(".jsonc") => (Texture, "ktx2"),
        (role, Some(ext)) => (role, ext),
    };
    let actual = entry.map_or_else(|| super::extension(name), Binding::extension);
    (actual == expected).require_with(|| {
        format!("expected {expected} {kind} for {name}, found extension {actual:?}")
    })?;
    if let Some(entry) = entry {
        (role != Texture || entry.region().is_none()).require_with(|| {
            format!(
                "expected a whole texture for {name}, found a sprite region in {}",
                entry.source
            )
        })?;
        (role != Recording || entry.silence().is_none())
            .require_with(|| format!("expected a recording for {name}, found a silence clock"))?;
    }
    Ok(role)
}
