//! Native battle programs and the two authored Vidarr actor recipes.
use crate::{
    animation::Animation,
    battle_event_media, battle_event_scripts,
    battle_party_model::Bodies,
    model,
    prelude::*,
    resources::Resources,
    script::{self, Script},
};
use resonance_content::{
    AppearanceTextures, AtlasChannel, SceneClip,
    animation::Skeleton,
    battle_event::document::{Actor, ActorSource},
    field_audio::Selection,
    model_preview::{self, ModelPreview},
};
use symphonia_constants::{BattleEventId, MonsterId};

fn clip(
    job: Import<'_>,
    rig: &model::Rig,
    skeleton: &Skeleton,
    native: &str,
    path: String,
    slot: u16,
    resource: Option<u32>,
) -> Result<SceneClip> {
    let motion = Animation::read(&job.source.require(native)?)?.bind(rig, skeleton)?;
    job.output.save_bytes(&path, &motion.encode(skeleton)?)?;
    Ok(output::clip(path, slot, resource))
}

fn soldier(job: Import<'_>, resources: &Resources) -> Result<Actor> {
    let package = job.source.package(resources.loaded(0x2005d)?)?;
    let rig = model::Rig::read(
        &job.source
            .require(package.name(0, "soldier body absent")?)?,
    )?;
    let path = model_preview::Key::new("models/previews/figurines/renegade-0150")?;
    let preview: ModelPreview = job.output.entry(&path)?;
    let body = preview.parts.first().context("soldier body mesh missing")?;
    let skeleton = Skeleton::from_glb(&job.output.bytes(&body.scene.mesh)?)?;
    let mut clips = Vec::new();
    for slot in [3u16, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17] {
        clips.push(clip(
            job,
            &rig,
            &skeleton,
            package.name(usize::from(slot) + 2, "soldier motion absent")?,
            format!("battle/events/actors/soldier/motion-{slot}.glb"),
            slot,
            None,
        )?);
    }
    clips.push(clip(
        job,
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

fn audio(job: Import<'_>, script: &Script, banks: &mut AudioBindings) -> Result<Selection> {
    let mut media = script.media()?;
    media.voices.extend(&script.voices);
    let selected = crate::audio_fields::scripted(job, banks, media)?;
    Ok(Selection {
        sounds: selected.effects,
        streams: BTreeSet::new(),
        voices: selected.speech,
        music: selected.music,
    })
}

fn program(job: Import<'_>, owner: &str, native: &str) -> Result<Script> {
    let (_, script) = script::cook(
        job,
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

pub(crate) fn cook(
    job: Import<'_>,
    resources: &Resources,
    bodies: Bodies,
    banks: &mut AudioBindings,
) -> Result<()> {
    let source = job.source;
    let mut actors = BTreeMap::new();
    for member in source.roster()? {
        let external: &[u32] = match member.role.raw() {
            1 => &[0x3008e, 0x300a8],
            2 => &[0x4008e, 0x400a8],
            3 => &[0x5008e, 0x500a8],
            9 => &[0xb008e],
            _ => continue,
        };
        let name = member.name;
        let path = member.costumes[0].battle.clone();
        let (rig, skeleton) = bodies.get(&path).context("event party body missing")?;
        let clips = read_table(external, |&id| {
            let file = format!("battle/events/actors/{name}/motion-{id:08x}.glb");
            clip(job, rig, skeleton, resources.loaded(id)?, file, 0, Some(id))
        })?;
        actors.insert(
            name,
            Actor {
                character: Some(crate::characters::source_key(member.role.into())?),
                source: ActorSource::Party { path },
                clips,
                appearance: None,
            },
        );
    }
    actors.insert("soldier", soldier(job, resources)?);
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
        job.output
            .save(battle_event_media::actor_path(name), &actor)?;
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
            (!playable).require_with(|| format!("missing playable battle event {id}"))?;
            continue;
        }
        let decoded = program(job, &battle_event_scripts::owner(event)?, &native)?;
        count += 1;
        if playable {
            let audio =
                audio(job, &decoded, banks).with_context(|| format!("battle event {id} audio"))?;
            battle_event_media::write_event(job.output, event, audio)?;
        }
    }
    if source.contains("btl.so")? {
        program(job, "battle/scripts/common", "btl.so")?;
    }
    battle_event_scripts::write_bindings(job.output)?;
    eprintln!("  Battle events: {count} source programs and two playable actor bindings");
    Ok(())
}
