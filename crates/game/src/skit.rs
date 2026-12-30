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
    /// Standalone previews suspend the selected program as the caller. Only
    /// Playback runs it, and each restart inherits a fresh New Game party.
    pub fn preview_parent(&self) -> Result<EventRuntime> {
        use resonance_events::party::Party;
        let data = self
            .resources
            .session_data
            .as_ref()
            .context("skit preview needs session data")?;
        let mut world = resonance_events::GameWorld::default();
        world.party = Some(Party::new(data, Default::default())?);
        EventRuntime::suspended(
            self.program.clone(),
            self.resources.clone(),
            world,
            Default::default(),
        )
    }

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
        crate::authored::check_skit(&program)
            .with_context(|| format!("prepare skit {}", definition.script))?;
        files
            .read(&definition.script)
            .context("selected skit source was not captured")?;
        Ok(Self {
            key: key.clone(),
            allow_skip: definition.allow_skip,
            title: definition.title.clone(),
            resources: Arc::new(ResourceLibrary {
                library: Some(captured.clone()),
                skits: Some(catalog.clone()),
                text: resources.text.clone(),
                session_data: resources.session_data.clone(),
                menu_data: resources.menu_data.clone(),
                actor_names: resources.actor_names.clone(),
                ..Default::default()
            }),
            program,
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
        memory.copy_from(parent.memory(), EventRuntime::SKIT_MEMORY)?;
        let mut world = resonance_events::GameWorld::default();
        world.inherit_prediction_allocator(&parent.world);
        world.current_field = parent.world.current_field.clone();
        world.played_ticks = parent.world.played_ticks;
        world.skit = Some(resonance_events::skit::Scene {
            definition: Some(prepared.key.clone()),
            story_tick: parent.tick(),
            ..Default::default()
        });
        world.party = parent.world.party.clone();
        world.gameplay_random = parent.world.gameplay_random;
        world.event_flags = parent.world.event_flags.clone();
        world.event_records = parent.world.event_records.clone();
        world.calendar_time = parent.world.calendar_time;
        world.script_state = parent.world.script_state.clone();
        world.random_state = parent.world.random_state;
        let mut events = EventRuntime::with_state(
            prepared.program.clone(),
            prepared.resources.clone(),
            world,
            memory,
        )?;
        let music_level = parent
            .world
            .party
            .as_ref()
            .map_or(127, |party| party.settings.preferences.volumes.music);
        parent.world.audio_commands.push(AudioCommand::MusicVolume {
            volume: music_level / 2,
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
            self.retire(parent)?;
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
            parent.world.gameplay_random = self.events.world.gameplay_random;
            parent.world.random_state = self.events.world.random_state;
            parent.world.event_flags = std::mem::take(&mut self.events.world.event_flags);
            parent.world.event_records = std::mem::take(&mut self.events.world.event_records);
            parent.world.script_state = std::mem::take(&mut self.events.world.script_state);
            parent
                .world
                .party
                .as_mut()
                .context("skit completion has no party")?
                .viewed_skits
                .insert(self.key.clone());
        }
        self.retire(parent)?;
        if let Some(operation) = &self.completion {
            operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        Ok(true)
    }

    fn retire(&mut self, parent: &mut EventRuntime) -> Result<()> {
        // A cancelled or automatically started skit also releases the caller's input context.
        parent.finish_script_scene()?;
        parent.world.audio_commands.extend([
            AudioCommand::StopVoice,
            AudioCommand::MusicVolume {
                volume: 127,
                duration_ticks: 60,
            },
        ]);
        self.finished = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script::{COMPILER_TRANSIENT_BYTE, Width};

    fn prepare_skits(
        source: &str,
        resources: &ResourceLibrary,
    ) -> Result<(tempfile::TempDir, BTreeMap<u16, Prepared>)> {
        use crate::authored::{ScriptKind, compile_field, script_kind};
        use resonance_content::skit::document;
        let root = tempfile::tempdir()?;
        let write = |path: &str, bytes: &[u8]| -> Result<()> {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            Ok(std::fs::write(path, bytes)?)
        };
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
        let mut prepared = BTreeMap::new();
        for id in [472, 450] {
            let key = resonance_content::skit::document::Key::new(format!("skits/test-{id}"))?;
            let mut snapshot = library.snapshot();
            let (catalog, program) = if script_kind("scene", source)? == ScriptKind::Scenario {
                document::capture_scenario(&mut snapshot, &key, &|| false)?
            } else {
                snapshot.read(
                    "skits/shared/scenario.sym",
                    resonance_content::preparation::JSON_LIMIT,
                )?;
                let sources = BTreeMap::from([("scene".into(), source.into())]);
                (
                    document::capture_selected(&mut snapshot, &key, &|| false)?,
                    compile_field("scene", &sources)?,
                )
            };
            let files = Files::from_snapshot(
                snapshot,
                || false,
                resonance_content::diagnostics::Diagnostics::new(true),
            )?;
            prepared.insert(
                id,
                Prepared::load_one(Arc::new(catalog), &files, resources, &key, program)?,
            );
        }
        Ok((root, prepared))
    }

    #[test]
    fn skit_preparation_rejects_reachable_scene_requests() -> Result<()> {
        let source = r#"script field;
            use game::battle;
            use game::field;
            use game::skits;
            use game::ui;
            asset Foes: battle::Formation = "battle/formations/bridge";
            asset Arena: battle::Arena = "battle/arenas/bridge";
            asset Details: ui::Screen<i32, i32> = "menus/details";
            pub task entry() {
                skits::subtitle("Wait");
                let answer = await field::choose("Yes\nNo", 1, 2);
                if answer == 1 { return; }
                await field::next_update();
            }
            pub task fight() {
                let outcome = await battle::start(Foes, Arena, battle::DefeatPolicy::ResumeEvent);
            }
            task menu() { let answer = await ui::open(Details, 1); }
        "#;
        // Unused helpers in the same program do not constrain this entry.
        let (_root, skits) = prepare_skits(source, &ResourceLibrary::default())?;
        let program = &skits[&472].program;
        crate::authored::check_field_entry(program, "scene::fight", &[], |_, _| unreachable!())?;
        let field =
            crate::authored::check_field_entry(program, "scene::entry", &[], |_, _| unreachable!())
                .unwrap_err();
        assert!(
            field.to_string().contains("game::skits::subtitle"),
            "{field}"
        );
        for (request, operation) in [
            ("spawn fight();", "game::battle::start"),
            ("await menu();", "game::ui::open"),
        ] {
            let edited = source.replace("await field::next_update();", request);
            let error = prepare_skits(&edited, &ResourceLibrary::default())
                .err()
                .unwrap();
            let message = format!("{error:#}");
            assert!(
                message.contains(operation)
                    && message.contains("skit")
                    && message.contains("scene:"),
                "{message}"
            );
        }
        Ok(())
    }

    const CALLER_DATA: [(u16, i32); 4] = [(0x20, 1234), (0x24, 91), (0x40, 23500), (0x800, 789)];

    fn with_input_context(parent: EventRuntime) -> Result<EventRuntime> {
        let mut memory = parent.memory().clone();
        for (offset, value) in CALLER_DATA {
            memory.write(offset, Width::S32, value)?;
        }
        memory.write(COMPILER_TRANSIENT_BYTE, Width::S8, 5)?;
        EventRuntime::with_state(
            Arc::new(parent.program().clone()),
            Arc::new(parent.resources().clone()),
            parent.world,
            memory,
        )
    }

    fn input_context(events: &EventRuntime) -> Result<i32> {
        Ok(events.memory().read(COMPILER_TRANSIENT_BYTE, Width::S8)?)
    }

    #[test]
    fn automatic_skits_clear_input_context_and_preserve_caller_data() -> Result<()> {
        let source = format!(
            "script scenario;
            events {{ entry entry; }}
            pub task entry() {{
                result = (memory::i8[{COMPILER_TRANSIENT_BYTE}] = 7);
                native::yield_command(0, 121);
                end;
            }}"
        );
        let (_root, prepared) = prepare_skits(&source, &ResourceLibrary::default())?;
        let skit = &prepared[&472];
        for (preview, skip) in [(false, false), (true, true)] {
            let mut parent = with_input_context(crate::field::skit::tests::events())?;
            // Automatic playback has no completion operation to reset the parent.
            let mut playback = Playback::start(skit, &mut parent, true, preview, None)?;
            let seeds =
                |events: &EventRuntime| (events.world.random_state, events.world.gameplay_random);
            let before = seeds(&parent);
            playback.events.world.random();
            playback.events.world.gameplay_random.next_u32();
            assert_eq!(input_context(&playback.events)?, 7);
            assert_eq!(input_context(&parent)?, 5);
            let input = Input {
                skip,
                ..Default::default()
            };
            for _ in 0..121 {
                if playback.step(&mut parent, input)? {
                    break;
                }
            }
            assert!(playback.finished);
            let expected = if preview {
                before
            } else {
                seeds(&playback.events)
            };
            assert_eq!(seeds(&parent), expected);
            assert_eq!(input_context(&parent)?, 0);
            for (offset, value) in CALLER_DATA {
                assert_eq!(parent.memory().read(offset, Width::S32)?, value);
            }
            let party = parent.world.party.as_ref().unwrap();
            assert_eq!(party.viewed_skits.contains(&skit.key), !preview);
        }
        Ok(())
    }

    #[test]
    fn prepared_skits_respect_skip_policy_and_commit_story_only_on_completion() -> Result<()> {
        // Both IDs share a script. Deliberately reverse their original permissions
        // to prove playback uses per-ID prepared data rather than an ID blacklist.
        let source = "script scenario;
            events { entry entry; }
            pub task entry() {
                native::set_synopsis_record(7, native::get_synopsis_status(7) + 1, 0);
                native::yield_command(0, 121);
                end;
            }";
        let mut parent = crate::field::skit::tests::events();
        parent.world.tick = 700;
        parent.world.calendar_time = Some(1_700_000_000);
        let (_root, prepared) = prepare_skits(source, parent.resources())?;
        let mut playback = Playback::start(&prepared[&472], &mut parent, true, false, None)?;
        for _ in 0..120 {
            assert!(!playback.step(&mut parent, Input::default())?);
        }
        assert!(parent.world.event_records.is_empty());
        assert!(playback.step(&mut parent, Input::default())?);
        let record = &parent.world.event_records[&7];
        assert_eq!((record.value, record.tick), (1, 700));
        assert_eq!(record.recorded_at, parent.world.calendar_time);
        for (id, caller_permission, expected) in [
            (472, true, true),
            (472, false, false),
            (450, true, false),
            (450, false, false),
        ] {
            let mut playback =
                Playback::start(&prepared[&id], &mut parent, caller_permission, true, None)?;
            assert_eq!(playback.skippable, expected);
            assert_eq!(playback.events.world.event_records[&7].value, 2);
            let input = Input {
                skip: true,
                ..Default::default()
            };
            for _ in 0..119 {
                assert!(!playback.step(&mut parent, input)?);
            }
            assert_eq!(playback.step(&mut parent, input)?, expected);
            assert_eq!(parent.world.event_records[&7].value, 1);
            if expected {
                let commands = parent.world.audio_commands.len();
                assert!(playback.step(&mut parent, input)?);
                assert_eq!(parent.world.audio_commands.len(), commands);
            }
        }
        let mut parent = with_input_context(parent)?;
        let key = prepared[&472].key.clone();
        let retired = parent
            .world
            .queue_skit(key.clone(), true, false)
            .map_err(anyhow::Error::msg)?;
        retired.cancel();
        assert!(Playback::start_pending(&prepared[&472], &mut parent).is_err());
        let active = parent
            .world
            .queue_skit(key, true, false)
            .map_err(anyhow::Error::msg)?;
        assert_ne!(active.id(), retired.id());
        assert!(Playback::start_pending(&prepared[&450], &mut parent).is_err());
        assert!(parent.world.skit_request.is_some());
        let mut playback = Playback::start_pending(&prepared[&472], &mut parent)?;
        assert!(parent.world.skit_request.is_none());
        assert_eq!(input_context(&parent)?, 5);
        active.cancel();
        let tick = playback.events.tick();
        assert!(playback.step(&mut parent, Input::default())?);
        assert_eq!(input_context(&parent)?, 0);
        assert_eq!(parent.world.event_records[&7].value, 1);
        assert_eq!(
            playback.events.tick(),
            tick,
            "retired skit must not advance or commit"
        );
        Ok(())
    }
}
