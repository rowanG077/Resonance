//! Test-only access to the private candidate transaction and live menu draft.
use super::*;
// Common vocabulary for command, editor and result cases.
pub(super) use crate::battle::fixtures::*;
pub(super) use crate::battle::{
    command::{self, Command, Event, Input, InputKind, View},
    lifecycle,
};
use crate::menu::script::External;
pub(super) use crate::menu::{MenuAction, Page, script::UiState};
pub(super) use resonance_battle::{BattleFrame, BattleInput, ControllerPort, item::Release};
use resonance_content::library::Library;
pub(super) use resonance_content::{diagnostics::Diagnostics, menu_data::MenuData};

mod commands;
pub(super) use commands::*;

/// Run a sequence of typed operations, checking the listed observations after
/// each. Inputs use the real menu, lifecycle or combat channel named by the
/// case. Keep operation names in failed checks even in a long replay.
macro_rules! trace {
    ($( $step:expr => $(|$capture:pat_param|)? { $( $actual:expr => $expected:expr ),+ $(,)? } )+) => {
        $({
            $(let $capture =)? $step.with_context(|| stringify!($step))?;
            $(assert_eq!($actual, $expected, "{} after {}", stringify!($actual), stringify!($step));)+
        })+
    };
}
pub(super) use trace;

/// Checks around a rejected operation need to compare the very same values.
/// Own the readings so neither a live draft nor a later edit can alias them.
macro_rules! preserves {
    ($operation:expr; $($value:expr),+ $(,)?) => {{
        let before = ($(($value).to_owned(),)+);
        let outcome = $operation;
        assert_eq!(($(($value).to_owned(),)+), before,
            "changed during {}: {}", stringify!($operation), stringify!($($value),+));
        outcome
    }};
}
pub(super) use preserves;

pub(super) fn commit_once(
    field: Party,
    session: &SessionData,
    completed: Completed,
) -> Result<Party> {
    let library = session.namespace.clone();
    let mut world = resonance_events::GameWorld::default();
    world.party = Some(field);
    let mut events = field_call(world, library)?;
    let world = &mut events.world;
    let request = world
        .battle_request
        .take()
        .context("missing suspended field caller")?;
    let duplicate = Completed {
        party: completed.party.clone(),
        gameplay_random: completed.gameplay_random,
        result: completed.result,
    };
    completed.commit(world, &request)?;
    let saved = serde_json::to_vec(world.party.as_ref().unwrap())?;
    assert!(duplicate.commit(world, &request).is_err());
    assert_eq!(serde_json::to_vec(world.party.as_ref().unwrap())?, saved);

    Ok(serde_json::from_slice(&saved)?)
}

pub(super) fn field_call(
    world: resonance_events::GameWorld,
    library: Library,
) -> Result<resonance_events::EventRuntime> {
    use resonance_events::{EventRuntime, ResourceLibrary};
    use symphonia_script::NativeCall;
    // The same suspended native caller as the existing once-only return tests.
    let mut words = vec![4u16, 0, 0, 0];
    crate::common::native(
        &mut words,
        NativeCall::StartBattle,
        &[1, 13, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    words.extend([0x3000, 0x20ff]);
    EventRuntime::with_state(
        crate::common::decode_program(words)?,
        Arc::new(ResourceLibrary {
            library: Some(library),
            ..Default::default()
        }),
        world,
        Default::default(),
    )
}

impl Candidate {
    /// Commit through the same candidate boundary as a normal escape, then reload
    /// the serialized party. The suspended field remains available for comparison.
    pub(super) fn escape_save(mut self, battle: &mut Battle) -> Result<Party> {
        let outcome = self.finish_as_escaped(battle)?;
        let completed = self.finish(battle, &outcome)?;
        Ok(serde_json::from_slice(&serde_json::to_vec(
            &completed.party,
        )?)?)
    }

    pub(super) fn select_leader(&mut self, pose: Option<u8>) {
        let (actor, character) = self.setup.actors[0].clone();
        self.selection = Some(Selection {
            actor,
            character,
            pose,
            group: None,
            voice: None,
        });
    }

    pub(super) fn begin_editor(&mut self, page: Page, battle: &Battle, ui: UiState) -> Result<()> {
        let mut frame = command::test_frame(View::Strip);
        frame.actor = self.setup.actors[0].0;
        self.script.screen = Some(External::open_battle_with_resources(
            self.script.catalog()?,
            &frame,
            ui,
            Some(self.menu_resources()),
        )?);
        self.start_editor(page, battle, frame.connected).map(|_| ())
    }

    pub(super) fn open_editor(
        &mut self,
        battle: &Battle,
        page: Page,
        character: i32,
    ) -> Result<()> {
        let mut ui = UiState::default();
        ui.retain("menu::battle_state::character", character);
        self.begin_editor(page, battle, ui)
    }

    pub(super) fn update_editor(
        &mut self,
        battle: &mut Battle,
        input: crate::menu::Input,
    ) -> Result<Visit> {
        let page = self.editor().unwrap().page();
        let issuer = self.setup.actors[0].0;
        let input = (Default::default(), input);
        let (visit, cast) = self.advance_editor(page, battle, &[false; 4], issuer, input)?;
        assert!(cast.is_none());
        Ok(visit)
    }

    pub(super) fn actor_for(&self, character: u32) -> Result<ActorId> {
        self.tech_actor(&native_key::<CharacterEntry>(&self.session, character)?)
    }

    pub(super) fn capture_keys(&mut self, keys: &[&str]) {
        use resonance_content::input::PhysicalInput;
        let inputs = keys
            .iter()
            .map(|&key| PhysicalInput::Key(key.into()))
            .collect();
        assert!(self.capture_arte_binding(&Default::default()));
        assert!(self.capture_arte_binding(&inputs));
        assert!(self.capture_arte_binding(&Default::default()));
    }
}

pub(super) fn close_equipment(candidate: &mut Candidate, battle: &mut Battle) -> Result<()> {
    for _ in 0..12 {
        candidate.update_editor(battle, Default::default())?;
    }
    for _ in 0..20 {
        if candidate
            .update_editor(battle, Some(MenuAction::Cancel))?
            .closed
        {
            return Ok(());
        }
    }
    anyhow::bail!("equipment page did not close")
}

pub(super) fn refresh_equipment(candidate: &mut Candidate, battle: &mut Battle) -> Result<()> {
    candidate.open_editor(battle, crate::menu::Page::Equip, 0)?;
    close_equipment(candidate, battle)
}

pub(crate) struct Display;
impl Presentation for Display {
    fn request(&mut self, _: Request, _: Option<&Results>, _: &Battle) -> Result<()> {
        Ok(())
    }
}

impl Scenario {
    pub(super) fn member_index(&self, id: u32) -> Result<usize> {
        native_member(&self.candidate.party, &self.candidate.session, id)
    }

    pub(in crate::battle) fn item(&self, id: u16) -> Result<(ItemKey, u16)> {
        native_item_with_id(&self.candidate.session, id)
    }

    pub(super) fn arte(&self, id: u32) -> Result<(ArteKey, TechniqueId, u16)> {
        let key = native_key(&self.candidate.session, id)?;
        let core = self.candidate.technique_handle(&key)?;
        let ui = self.candidate.session.rules.arte_ui_handle(&key)?;
        Ok((key, core, ui))
    }

    pub(super) fn award(&mut self) -> Result<()> {
        self.candidate.select_leader(Some(0));
        self.candidate.construct_rewards(&mut self.battle)
    }

    pub(super) fn actor_id(&self, slot: usize) -> ActorId {
        self.candidate.setup.actors[slot].0
    }

    pub(super) fn leader(&self) -> ActorId {
        self.actor_id(0)
    }

    /// The field, the persistent candidate, and the menu preview are distinct
    /// observations even while an editor is paused in the same encounter.
    pub(super) fn party(&self) -> &Party {
        self.candidate.persistent_party()
    }

    pub(super) fn draft(&self) -> &Party {
        self.candidate.menu_party()
    }

    pub(super) fn roster<'a>(
        &'a self,
        connected: &'a [bool; 4],
    ) -> Result<crate::menu::Roster<'a>> {
        self.candidate.editor_roster(connected, &self.battle)
    }

    pub(super) fn snapshot(&self) -> Result<Party> {
        self.candidate.snapshot_party(&self.battle)
    }

    pub(super) fn open(&mut self, page: Page, character: i32) -> Result<()> {
        self.candidate.open_editor(&self.battle, page, character)
    }

    pub(super) fn press_all(&mut self, actions: &[MenuAction]) -> Result<()> {
        for &action in actions {
            self.press(action)
                .with_context(|| format!("menu action {action:?}"))?;
        }
        Ok(())
    }

    pub(super) fn reject_edit(&mut self, action: MenuAction) -> Result<()> {
        let rejected = self.edit(action)?;
        assert_eq!(
            rejected.cue,
            Some(symphonia_constants::ServiceCue::Error),
            "{action:?}"
        );
        assert!(!rejected.changed && !rejected.closed, "{action:?}");
        Ok(())
    }

    pub(super) fn edit_all(&mut self, actions: &[MenuAction]) -> Result<()> {
        for &action in actions {
            self.edit(action)
                .with_context(|| format!("editor action {action:?}"))?;
        }
        Ok(())
    }

    /// Consume real combat ticks, stopping as soon as the requested state is visible.
    #[track_caller]
    pub(super) fn advance_until(
        &mut self,
        limit: u16,
        ready: impl Fn(&Self) -> Result<bool>,
    ) -> Result<()> {
        for _ in 0..limit {
            if ready(self)? {
                return Ok(());
            }
            self.step()?;
        }
        assert!(
            ready(self)?,
            "condition not met within {limit} combat updates"
        );
        Ok(())
    }

    pub(super) fn idle(&mut self, ticks: usize) -> Result<()> {
        for _ in 0..ticks {
            self.command(Input::default())?;
        }
        Ok(())
    }

    pub(super) fn view(&self) -> View {
        self.lifecycle
            .commands()
            .frame()
            .expect("command menu closed")
            .view
    }

    pub(super) fn open_command(&mut self, command: Command) -> Result<Vec<Event>> {
        let (_, events) = self.command(Input::open())?;
        assert!(events.contains(&Event::VoiceStreamsPaused(true)));
        assert_eq!(self.view(), View::Strip);
        for _ in 0..command.index() {
            self.command(Input::step(1))?;
        }
        Ok(self.command(Input::confirm())?.1)
    }

    pub(super) fn press(&mut self, action: MenuAction) -> Result<()> {
        let (frame, _) = self.command(Input::shared(action))?;
        if let Some(error) = self.lifecycle.take_menu_failure() {
            return Err(error);
        }
        assert!(frame.clock.paused());
        Ok(())
    }

    pub(super) fn edit(&mut self, action: MenuAction) -> Result<Visit> {
        self.candidate.update_editor(&mut self.battle, Some(action))
    }
}

impl Scenario {
    pub(super) fn command(&mut self, command: Input) -> Result<(BattleFrame, Vec<Event>)> {
        self.command_with(command, BattleInput::default())
    }

    pub(super) fn command_with(
        &mut self,
        command: Input,
        battle: BattleInput,
    ) -> Result<(BattleFrame, Vec<Event>)> {
        let input = lifecycle::Input {
            command,
            battle,
            ..Default::default()
        };
        let frame = self.visit(input, &mut Display)?;
        Ok((frame, self.lifecycle.take_command_events()))
    }

    pub(super) fn menu_step(&mut self, input: Input) -> Result<command::Frame> {
        self.command(input)?;
        self.lifecycle
            .commands()
            .frame()
            .context("missing command frame")
    }

    pub(super) fn recover_page(&mut self) -> Result<()> {
        self.lifecycle
            .recover_command_page(&mut self.battle, &mut self.candidate)
    }

    pub(super) fn party_value(&self) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(self.party())?)
    }

    pub(super) fn ui(&self) -> &UiState {
        &self.candidate.editor().expect("missing battle editor").ui
    }

    pub(super) fn ui_value(&self, key: &str) -> i32 {
        self.ui().get(key, -1)
    }
}

impl Candidate {
    pub(in crate::battle) fn finish_as_escaped(
        &mut self,
        battle: &mut Battle,
    ) -> Result<BattleOutcome> {
        // Isolate the persistent finish boundary from the authored escape timeline.
        // Actual event/once-only commit is covered by the existing Completed tests.
        battle.recognize_escape(true)?;
        ensure!(
            battle.recognize_result() == Some(BattleResult::Escaped),
            "escape not recognized"
        );
        self.recorded_escape = true;
        self.party.battles.record_escape();
        battle
            .finish_result()?
            .outcome
            .context("missing escape outcome")
    }
}
