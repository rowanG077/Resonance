//! Shared field/world skit playback. Preparation and simulation never read original assets.
use anyhow::{Context, Result};
use resonance_content::{prepared::Files, skit::SkitCatalog};
use resonance_events::{AudioCommand, EventRuntime, Operation, ResourceLibrary};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::Program;

#[derive(Clone)]
pub struct Prepared {
    key: resonance_content::skit::document::Key,
    title: String,
    allow_skip: bool,
    program: Arc<Program>,
    resources: Arc<ResourceLibrary>,
}
impl Prepared {
    /// The worker supplies the exact program compiled from these captured files.
    pub fn load_one(
        catalog: Arc<SkitCatalog>,
        files: &Files,
        resources: &ResourceLibrary,
        key: &resonance_content::skit::document::Key,
        program: Arc<Program>,
    ) -> Result<Self> {
        anyhow::ensure!(
            catalog.selected.as_ref() == Some(key),
            "skit media scope belongs to another request"
        );
        let captured = files
            .library()
            .context("selected skit namespace was not captured")?;
        if let Some(parent) = resources.library.as_ref() {
            anyhow::ensure!(
                parent.same_namespace(captured),
                "skit inputs belong to another content namespace"
            );
        }
        catalog.validate()?;
        let definition = catalog.definitions.get(key)?;
        files
            .read(&definition.script)
            .context("selected skit source was not captured")?;
        Ok(Self {
            key: key.clone(),
            allow_skip: definition.allow_skip,
            title: definition.title.clone(),
            program,
            resources: Arc::new(ResourceLibrary {
                library: Some(captured.clone()),
                skits: Some(catalog.clone()),
                text: resources.text.clone(),
                session_data: resources.session_data.clone(),
                messages: files.json_or_default(definition.messages.as_deref())?,
                actor_names: resources.actor_names.clone(),
                ..Default::default()
            }),
        })
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Input {
    pub confirm: bool,
    pub cancel: bool,
    pub direction: i8,
    pub accelerate: bool,
    pub skip_dialogue: bool,
    pub skip: bool,
}

pub struct Playback {
    pub key: resonance_content::skit::document::Key,
    pub title: String,
    pub events: EventRuntime,
    pub skippable: bool,
    pub dialogue: BTreeMap<u8, crate::dialogue::DialoguePlayer>,
    choices: crate::choice::ChoicePlayer,
    preview: bool,
    completion: Option<Operation>,
    finished: bool,
}
impl Playback {
    pub fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        Self {
            key: self.key.clone(),
            title: self.title.clone(),
            events: self.events.fork_for_prediction(fork),
            skippable: self.skippable,
            dialogue: self
                .dialogue
                .iter()
                .map(|(&slot, player)| (slot, player.fork_for_prediction(fork)))
                .collect(),
            choices: self.choices.clone(),
            preview: self.preview,
            completion: self.completion.as_ref().map(|op| fork.fork(op)),
            finished: self.finished,
        }
    }
    pub fn start_pending(prepared: &Prepared, parent: &mut EventRuntime) -> Result<Self> {
        let request = parent
            .world
            .skit_request
            .as_ref()
            .context("no pending skit")?
            .clone();
        anyhow::ensure!(
            request.key == prepared.key,
            "prepared skit does not match the pending request"
        );
        anyhow::ensure!(request.operation.is_pending(), "skit request was cancelled");
        let playback = Self::start(
            prepared,
            parent,
            request.skippable,
            request.preview,
            Some(request.operation),
        )?;
        parent.world.skit_request = None;
        Ok(playback)
    }

    pub fn start(
        prepared: &Prepared,
        parent: &mut EventRuntime,
        skippable: bool,
        preview: bool,
        completion: Option<Operation>,
    ) -> Result<Self> {
        let mut memory = symphonia_script_vm::Memory::default();
        memory.copy_from(parent.memory(), 0..0x2000)?;
        let mut world = resonance_events::GameWorld::default();
        world.inherit_prediction_allocator(&parent.world);
        world.current_field = parent.world.current_field.clone();
        world.played_ticks = parent.world.played_ticks;
        world.skit = Some(resonance_events::skit::Scene {
            definition: Some(prepared.key.clone()),
            ..Default::default()
        });
        world.party = parent.world.party.clone();
        world.event_flags = parent.world.event_flags.clone();
        world.script_state = parent.world.script_state.clone();
        world.random_state = parent.world.random_state;
        let mut events = EventRuntime::with_state(
            prepared.program.clone(),
            prepared.resources.clone(),
            world,
            memory,
        )?;
        parent.world.audio_commands.push(AudioCommand::MusicVolume {
            volume: 127 / 2,
            duration_ticks: 60,
        });
        parent
            .world
            .audio_commands
            .append(&mut events.world.audio_commands);
        Ok(Self {
            key: prepared.key.clone(),
            title: prepared.title.clone(),
            events,
            dialogue: BTreeMap::new(),
            choices: Default::default(),
            skippable: skippable && prepared.allow_skip,
            preview,
            completion,
            finished: false,
        })
    }
    /// Returns true when the owner can retire this scene. Repeated completion is inert.
    pub fn step(&mut self, parent: &mut EventRuntime, input: Input) -> Result<bool> {
        if self.finished {
            return Ok(true);
        }
        if self
            .completion
            .as_ref()
            .is_some_and(|operation| !operation.is_pending())
        {
            self.retire(parent);
            return Ok(true);
        }
        self.events.world.played_ticks = parent.world.played_ticks;
        self.events.step()?;
        let choice_slot = self
            .events
            .world
            .choices
            .iter()
            .find(|(_, choice)| choice.operation.is_pending())
            .map(|(&slot, _)| slot);
        crate::dialogue::step_requests(
            &mut self.events.world,
            &mut self.dialogue,
            choice_slot.is_none() && (input.confirm || input.cancel || input.skip_dialogue),
            input.accelerate || input.confirm && choice_slot.is_some(),
        )?;
        if let Some(slot) = choice_slot {
            let player = self
                .dialogue
                .get_mut(&slot)
                .context("skit choice has no dialogue")?;
            let choice = self.events.world.choices.get_mut(&slot).unwrap();
            let (reason, moved) = self.choices.step(
                choice,
                crate::choice::ChoiceInput {
                    horizontal: 0,
                    direction: input.direction,
                    confirm: input.confirm,
                    cancel: input.cancel,
                },
                player.accepts_input() && player.fully_revealed(),
            );
            if moved {
                self.events.world.audio_commands.push(AudioCommand::Sound {
                    id: resonance_content::field_audio::ServiceCue::Navigate as i16,
                    pan: 64,
                    volume: 127,
                    slot: None,
                });
            }
            if let Some(reason) = reason {
                choice.finish(reason).map_err(anyhow::Error::msg)?;
                player.close();
                self.events
                    .world
                    .audio_commands
                    .push(AudioCommand::StopVoice);
            }
        }
        parent
            .world
            .audio_commands
            .append(&mut self.events.world.audio_commands);
        if !(self.events.main_finished()
            || input.skip && self.skippable && self.events.tick() >= 120)
        {
            return Ok(false);
        }
        if !self.preview {
            // Skits share story globals with their caller. Copy only persistent
            // variables; dispatcher registers belong to each suspended VM.
            parent.copy_script_globals(&self.events)?;
            parent.world.party = self.events.world.party.take();
            parent.world.event_flags = std::mem::take(&mut self.events.world.event_flags);
            parent.world.script_state = std::mem::take(&mut self.events.world.script_state);
            parent
                .world
                .party
                .as_mut()
                .context("skit completion has no party")?
                .viewed_skits
                .insert(self.key.clone());
        }
        if let Some(operation) = &self.completion {
            operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        parent.world.random_state = self.events.world.random_state;
        self.retire(parent);
        Ok(true)
    }

    fn retire(&mut self, parent: &mut EventRuntime) {
        parent.world.audio_commands.extend([
            AudioCommand::StopVoice,
            AudioCommand::MusicVolume {
                volume: 127,
                duration_ticks: 60,
            },
        ]);
        self.finished = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_skip_policy_combines_with_caller_and_preserves_minimum_play_time() -> Result<()> {
        // Both IDs share a script. Deliberately reverse their original permissions
        // to prove playback uses per-ID prepared data rather than an ID blacklist.
        let mut words = vec![4u16, 0, 0, 0];
        words.extend([
            0, 0x3000, 0x4000, 0x0200, 1000, 0, 0x3000, 0x4000, 0x2064, 0x20ff,
        ]);
        words[2] = u16::try_from(words.len())?;
        words.extend([0, 0]);
        let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
        let program = Arc::new(Program::decode(&bytes)?);
        let root = tempfile::tempdir()?;
        let write = |path: &str, bytes: &[u8]| -> Result<()> {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            Ok(std::fs::write(path, bytes)?)
        };
        let definitions = symphonia_script_compiler::scenario::Definitions::from_sources(
            &resonance_script_content::modules(),
        )?;
        let source = symphonia_script_compiler::scenario::decompile_with_context(
            &bytes,
            &definitions,
            symphonia_script_compiler::scenario::Context::Skit,
        )?
        .source;
        for (relative, source) in resonance_script_content::files() {
            write(&format!("scripts/{relative}"), source.as_bytes())?;
        }
        write("skits/shared/scenario.sym", source.as_bytes())?;
        write(
            resonance_content::library::DESCRIPTOR,
            &serde_json::to_vec(&serde_json::json!({
                "version":resonance_content::library::VERSION,"game":resonance_content::library::GAME
            }))?,
        )?;
        for (id, allow_skip) in [(472, true), (450, false)] {
            write(
                &format!("skits/test-{id}/skit.jsonc"),
                &serde_json::to_vec(&serde_json::json!({
                    "script":"skits/shared/scenario.sym","allow_skip":allow_skip
                }))?,
            )?;
        }
        let library = resonance_content::library::Library::open(root.path(), &[])?;
        let mut parent = EventRuntime::new(program, Arc::default())?;
        let mut prepared = BTreeMap::new();
        for id in [472, 450] {
            let key = resonance_content::skit::document::Key::new(format!("skits/test-{id}"))?;
            let mut snapshot = library.snapshot();
            let program = resonance_content::scenario::capture_program(
                &mut snapshot,
                "skits/shared/scenario.sym",
                &|| false,
            )?;
            let catalog = resonance_content::skit::document::capture_selected(
                &mut snapshot,
                &key,
                &program,
                &|| false,
            )?;
            let files = Files::from_snapshot(
                snapshot,
                || false,
                resonance_content::diagnostics::Diagnostics::new(true),
            )?;
            prepared.insert(
                id,
                Prepared::load_one(Arc::new(catalog), &files, parent.resources(), &key, program)?,
            );
        }
        for (id, caller_permission, expected) in [
            (472, true, true),
            (472, false, false),
            (450, true, false),
            (450, false, false),
        ] {
            let mut playback =
                Playback::start(&prepared[&id], &mut parent, caller_permission, true, None)?;
            assert_eq!(playback.skippable, expected);
            let input = Input {
                skip: true,
                ..Default::default()
            };
            for _ in 0..119 {
                assert!(!playback.step(&mut parent, input)?);
            }
            assert_eq!(playback.step(&mut parent, input)?, expected);
            if expected {
                let commands = parent.world.audio_commands.len();
                assert!(playback.step(&mut parent, input)?);
                assert_eq!(parent.world.audio_commands.len(), commands);
            }
        }
        let key = prepared[&472].key.clone();
        let retired = parent
            .world
            .queue_skit(key.clone(), true, false, None)
            .map_err(anyhow::Error::msg)?;
        retired.cancel();
        assert!(Playback::start_pending(&prepared[&472], &mut parent).is_err());
        let active = parent
            .world
            .queue_skit(key, true, false, None)
            .map_err(anyhow::Error::msg)?;
        assert_ne!(active.id(), retired.id());
        assert!(Playback::start_pending(&prepared[&450], &mut parent).is_err());
        assert!(parent.world.skit_request.is_some());
        let mut playback = Playback::start_pending(&prepared[&472], &mut parent)?;
        assert!(parent.world.skit_request.is_none());
        active.cancel();
        let tick = playback.events.tick();
        assert!(playback.step(&mut parent, Input::default())?);
        assert_eq!(
            playback.events.tick(),
            tick,
            "retired skit must not advance or commit"
        );
        Ok(())
    }
}
