//! Native battle programs and the two authored Vidarr actor recipes.
use crate::{
    animation::Animation,
    battle_event_media, battle_event_scripts, battle_party_mappings, model,
    prelude::*,
    resources::Resources,
    script::{self, Script},
};
use resonance_content::{
    AppearanceTextures, AtlasChannel, SceneClip,
    animation::Skeleton,
    battle_audio::Selection,
    battle_event::document::{Actor, ActorSource},
    battle_model::document::PartyDefinition,
    model_preview::{self, ModelPreview},
};
use symphonia_constants::{BattleEventId, MonsterId, PartyCharacterId};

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
    library.save_bytes(&path, &motion.encode(skeleton)?)?;
    Ok(output::clip(path, slot, resource))
}

fn party(
    source: &Source,
    library: &Path,
    resources: &Resources,
    image: &PeImage,
    character: u8,
    external: &[u32],
) -> Result<Actor> {
    let name = PartyCharacterId::try_from(character)?
        .resource_name()
        .context("unnamed event party actor")?;
    let path = battle_party_mappings::source_key(image, character, 0)?;
    let actor: PartyDefinition = library.entry(&path)?;
    let body = actor.parts.first().context("event party body missing")?;
    let skeleton = Skeleton::from_glb(&authoring::read_document(library, &body.mesh)?)?;
    let package = source.package(battle_party_mappings::source_name(image, character, 0)?)?;
    let rig = model::Rig::read(&source.require(package.name(0, "event party body absent")?)?)?;
    let clips = read_table(external.iter(), |&id| {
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
    })?;
    Ok(Actor {
        character: Some(crate::characters::source_key(u32::from(character))?),
        source: ActorSource::Party { path },
        clips,
        appearance: None,
    })
}

fn soldier(source: &Source, library: &Path, resources: &Resources) -> Result<Actor> {
    let package = source.package(resources.loaded(0x2005d)?)?;
    let rig = model::Rig::read(&source.require(package.name(0, "soldier body absent")?)?)?;
    let path = model_preview::Key::new("models/previews/figurines/renegade-0150")?;
    let preview: ModelPreview = library.entry(&path)?;
    let body = preview.parts.first().context("soldier body mesh missing")?;
    let skeleton = Skeleton::from_glb(&authoring::read_document(library, &body.scene.mesh)?)?;
    let mut clips = Vec::new();
    for slot in [3u16, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17] {
        clips.push(clip(
            source,
            library,
            &rig,
            &skeleton,
            package.name(usize::from(slot) + 2, "soldier motion absent")?,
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

fn audio(source: &Source, library: &Path, script: &Script) -> Result<Selection> {
    let mut media = script.media()?;
    media.voices.extend(&script.voices);
    let bindings =
        crate::audio_fields::Recordings::read(source, library, media.effects.iter().copied())?;
    let selected = bindings.scene(media, None)?;
    Ok(Selection {
        sounds: selected.effects,
        streams: BTreeSet::new(),
        voices: selected.speech,
        music: selected.music,
    })
}

fn program(source: &Source, library: &Path, owner: &str, native: &str) -> Result<Script> {
    let (_, script) = script::cook(
        source,
        library,
        owner,
        symphonia_script::compiler::scenario::Context::Battle,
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
        library.save(battle_event_media::actor_path(name), &actor)?;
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
