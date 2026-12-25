//! Native battle programs and the two authored Vidarr actor recipes.
use crate::script_audio::{Script, select};
use crate::{
    animation::Animation, battle_party_mappings, model, package::Package, pe, resources::Resources,
    script, source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    AppearanceTextures, AtlasChannel, SceneClip,
    animation::Skeleton,
    battle_audio::Selection,
    battle_event::document::{Actor, ActorSource},
    battle_model::document::PartyDefinition,
    field_audio::document as audio,
    model_preview::{self, ModelPreview},
    resources::{Key, NativeBindings, Resource},
};
use resonance_importer::{authoring, battle_event_media, battle_event_scripts, output};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::{BattleEventId, MonsterId, PartyCharacterId};
use symphonia_script::NativeCall;

fn clip(
    source: &Source,
    library: &Path,
    rig: &model::Rig,
    skeleton: &Skeleton,
    native: &str,
    path: String,
    slot: u16,
    resource: Option<u32>,
) -> Result<SceneClip> {
    let motion = Animation::read(&source.require(native)?)?.bind(rig, skeleton)?;
    output::write(&library.join(&path), &motion.encode(skeleton)?)?;
    Ok(output::clip(path, slot, resource))
}

fn party(
    source: &Source,
    library: &Path,
    resources: &Resources,
    image: &pe::Image,
    character: u8,
    external: &[u32],
) -> Result<Actor> {
    let name = PartyCharacterId::try_from(character)?
        .resource_name()
        .context("unnamed event party actor")?;
    let path = battle_party_mappings::source_key(image, character, 0)?;
    let actor: PartyDefinition = authoring::read_json(library, &path.entry_path())?;
    let body = actor.parts.first().context("event party body missing")?;
    let skeleton = Skeleton::from_glb(&authoring::read_document(library, &body.mesh)?)?;
    let bytes = source.require(battle_party_mappings::source_name(image, character, 0)?)?;
    let package = Package::parse(&bytes)?;
    let rig = model::Rig::read(
        &source.require(package.reference(0)?.context("event party body absent")?)?,
    )?;
    let clips = external
        .iter()
        .map(|&id| {
            clip(
                source,
                library,
                &rig,
                &skeleton,
                resources.loaded(id)?,
                format!("battle/events/actors/{name}/motion-{id:08x}.glb"),
                0,
                Some(id),
            )
        })
        .collect::<Result<_>>()?;
    Ok(Actor {
        character: Some(crate::characters::source_key(u32::from(character))?),
        source: ActorSource::Party { path },
        clips,
        appearance: None,
    })
}

fn soldier(source: &Source, library: &Path, resources: &Resources) -> Result<Actor> {
    let bytes = source.require(resources.loaded(0x2005d)?)?;
    let package = Package::parse(&bytes)?;
    let rig =
        model::Rig::read(&source.require(package.reference(0)?.context("soldier body absent")?)?)?;
    let path = model_preview::Key::new("models/previews/figurines/renegade-0150")?;
    let preview: ModelPreview = authoring::read_json(library, &path.entry_path())?;
    let body = preview.parts.first().context("soldier body mesh missing")?;
    let skeleton = Skeleton::from_glb(&authoring::read_document(library, &body.scene.mesh)?)?;
    let mut clips = Vec::new();
    for slot in [3u16, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17] {
        clips.push(clip(
            source,
            library,
            &rig,
            &skeleton,
            package
                .reference(usize::from(slot) + 2)?
                .context("soldier motion absent")?,
            format!("battle/events/actors/soldier/motion-{slot}.glb"),
            slot,
            None,
        )?);
    }
    clips.push(clip(
        source,
        library,
        &rig,
        &skeleton,
        resources.loaded(0x10aa0)?,
        "battle/events/actors/soldier/motion-00010aa0.glb".into(),
        0,
        Some(0x10aa0),
    )?);
    Ok(Actor {
        character: None,
        source: ActorSource::Model {
            path,
            body_parts: None,
        },
        clips,
        appearance: Some(AppearanceTextures {
            eyes: None,
            mouth: Some(2),
            variant: Some(AtlasChannel {
                texture: 1,
                frames: 4,
            }),
            costume: None,
        }),
    })
}

fn selected_keys<T: Resource>(
    library: &Path,
    path: &str,
    requested: impl IntoIterator<Item = Option<i32>>,
) -> Result<BTreeSet<Key<T>>> {
    let bindings: NativeBindings<T> = authoring::read_json(library, path)?;
    let available = bindings.iter().map(|(id, _)| id).collect();
    select(requested, &available)?
        .into_iter()
        .map(|id| bindings.target(id).cloned())
        .collect()
}

fn audio(source: &Source, library: &Path, script: &Script) -> Result<Selection> {
    let mut sounds = BTreeSet::new();
    let dynamic = script.effects(&mut sounds)?;
    let effects = crate::audio_effects::bind_unused(source, library, sounds.iter().copied())?;
    if dynamic {
        sounds.extend(effects.iter().map(|(id, _)| id));
    }
    let mut requested = script.arguments(NativeCall::PlayVoice, 0)?;
    requested.extend(&script.voices);
    Ok(Selection {
        sounds: sounds
            .into_iter()
            .map(|id| effects.target(id).cloned())
            .collect::<Result<_>>()?,
        streams: BTreeSet::new(),
        voices: selected_keys(library, audio::SPEECH, requested)?,
        music: selected_keys(
            library,
            audio::MUSIC,
            script.arguments(NativeCall::AudioCommand, 0)?,
        )?,
    })
}

fn program(source: &Source, library: &Path, owner: &str, native: &str) -> Result<Script> {
    let (_, script) = script::cook(
        source,
        library,
        owner,
        symphonia_script_compiler::scenario::Context::Battle,
        |source| {
            source
                .read_encoded(native)?
                .context("missing battle script")
        },
    )?;
    Ok(script)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let resources = Resources::read(source)?;
    let mut actors = BTreeMap::new();
    for (character, external) in [
        (1, &[0x3008e, 0x300a8][..]),
        (2, &[0x4008e, 0x400a8][..]),
        (3, &[0x5008e, 0x500a8][..]),
        (9, &[0xb008e][..]),
    ] {
        let name = PartyCharacterId::try_from(character)?
            .resource_name()
            .context("unnamed event party actor")?;
        actors.insert(
            name,
            party(source, library, &resources, image, character, external)?,
        );
    }
    actors.insert("soldier", soldier(source, library, &resources)?);
    actors.insert(
        "vidarr",
        Actor {
            character: None,
            source: ActorSource::Model {
                path: crate::monsters::preview_key(u16::from(MonsterId::Vidarr.raw()))?,
                body_parts: Some(2),
            },
            clips: Vec::new(),
            appearance: None,
        },
    );
    for (name, actor) in actors {
        output::json(&library.join(battle_event_media::actor_path(name)), &actor)?;
    }
    let mut count = 0;
    for event in BattleEventId::ALL {
        let id = event.raw();
        let playable = matches!(
            event,
            BattleEventId::VidarrOpening | BattleEventId::VidarrRescue
        );
        let native = format!("btl_ev{id:03}.so");
        if !source.contains(&native)? {
            ensure!(!playable, "missing playable battle event {id}");
            continue;
        }
        let decoded = program(
            source,
            library,
            &battle_event_scripts::owner(event)?,
            &native,
        )?;
        count += 1;
        if playable {
            let audio = audio(source, library, &decoded)
                .with_context(|| format!("battle event {id} audio"))?;
            battle_event_media::write_event(library, event, audio)?;
        }
    }
    if source.contains("btl.so")? {
        program(source, library, "battle/scripts/common", "btl.so")?;
    }
    battle_event_scripts::write_bindings(library)?;
    eprintln!("  Battle events: {count} source programs and two playable actor bindings");
    Ok(())
}
