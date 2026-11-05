//! Shared CPU encounter preparation and lifecycle helpers for battle result tests.
use super::*;
use crate::battle::{
    command::{self, Command, Event, Input, View},
    encounter::{Assets, PrepareOptions},
    lifecycle,
};
use crate::menu::{
    MenuAction, Page,
    script::{External, UiState},
};
use resonance_battle::{BattleFrame, BattleInput, ButtonInput, item::Release};
use resonance_content::{diagnostics::Diagnostics, library::Library, prepared::Files};
use resonance_events::battle::DefeatPolicy;

mod commands;
pub(super) use commands::*;
mod native;
pub(in crate::battle) use native::*;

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
    let library = session
        .namespace
        .clone()
        .context("fixture namespace is missing")?;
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
    use symphonia_script::{NativeCall, Program};
    // The same suspended native caller as the existing once-only return tests.
    let mut words = vec![4u16, 0, 0, 0];
    for arg in [1u16, 13, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] {
        words.extend([0x0200, arg, 0, 0x3000, 0x4000]);
    }
    words.extend([0x2000 | NativeCall::StartBattle as u16, 0x3000, 0x20ff]);
    let bytes = words
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    EventRuntime::with_state(
        Arc::new(Program::decode(&bytes)?),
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
        let outcome = escape(&mut self, battle)?;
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
    ) -> Result<EditorVisit> {
        let page = self.editor().unwrap().page();
        let issuer = self.setup.actors[0].0;
        let input = (Default::default(), input);
        let (visit, cast) = self.advance_editor(page, battle, &[false; 4], issuer, input)?;
        assert!(cast.is_none());
        Ok(visit)
    }

    pub(super) fn actor_for(&self, character: u32) -> Result<ActorId> {
        Self::tech_actor(
            &self.setup,
            &native_key::<CharacterEntry>(&self.session, character)?,
        )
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

    pub(super) fn editor_value(&self, key: &str) -> i32 {
        self.editor()
            .expect("missing battle editor")
            .ui
            .get(key, -1)
    }
}

pub(crate) fn native_key<T: resonance_content::resources::Resource>(
    session: &SessionData,
    selector: u32,
) -> Result<resonance_content::resources::Key<T>> {
    let namespace = session
        .namespace
        .as_ref()
        .context("fixture resource namespace is missing")?;
    namespace.native_key::<T>(selector)
}

pub(crate) fn native_handle<T: resonance_content::resources::Resource>(
    session: &SessionData,
    selector: u32,
) -> Result<u16> {
    Ok(u16::try_from(
        session
            .catalogue::<T>()?
            .resolve(&native_key(session, selector)?)?,
    )?)
}

pub(in crate::battle) fn technique(data: &SessionData, original: u32) -> Result<TechniqueId> {
    Ok(TechniqueId(native_handle::<ArteEntry>(data, original)?))
}

pub(in crate::battle) fn native_member(
    party: &Party,
    data: &SessionData,
    owner: u32,
) -> Result<usize> {
    party
        .member_index(&native_key(data, owner)?)
        .map_err(anyhow::Error::msg)
}

pub(in crate::battle) fn fixture_party(session: &SessionData, formation: &[u8]) -> Result<Party> {
    let mut party = Party::new(session, Default::default())?;
    party.formation = formation_keys(session, formation)?;
    party.field_leader = party.formation.first().cloned();
    Ok(party)
}

pub(crate) fn native_item(session: &SessionData, original: u16) -> Result<ItemKey> {
    native_key::<resonance_content::items::Entry>(session, u32::from(original))
}

pub(crate) fn native_item_id(session: &SessionData, original: u16) -> Result<u16> {
    Ok(native_item_with_id(session, original)?.1)
}

pub(in crate::battle) fn native_item_with_id(
    session: &SessionData,
    original: u16,
) -> Result<(ItemKey, u16)> {
    let key = native_item(session, original)?;
    let handle = session
        .rules
        .as_ref()
        .context("missing menu rules")?
        .item_ui_handle(&key)?;
    Ok((key, handle))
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

pub(in crate::battle) fn use_on_self(user: ActorId, item: u16) -> Release {
    Release {
        user,
        target: user,
        item,
    }
}

pub(in crate::battle) fn release(
    candidate: &mut Candidate,
    battle: &mut Battle,
    request: Release,
) -> Result<()> {
    battle.queue_item(request)?;
    finish_release(candidate, battle, 300)
}

pub(super) fn finish_release(
    candidate: &mut Candidate,
    battle: &mut Battle,
    limit: u16,
) -> Result<()> {
    for _ in 0..limit {
        step(candidate, battle)?;
        if battle.pending_item().is_none() {
            return Ok(());
        }
    }
    anyhow::bail!("queued item did not complete")
}

pub(super) fn give_item(
    party: &mut Party,
    session: &SessionData,
    id: u16,
    count: i32,
) -> Result<()> {
    party
        .change_item(session, &native_item(session, id)?, count)
        .map_err(anyhow::Error::msg)?;
    Ok(())
}

pub(super) fn stock_items(
    party: &mut Party,
    session: &SessionData,
    menus: &mut MenuData,
    items: &[(u16, u8)],
) -> Result<()> {
    party.items.clear();
    for &(id, count) in items {
        let key = native_item(session, id)?;
        menus.items.get_mut(&key).unwrap().battle_usable = true;
        party.items.insert(key, count);
    }
    Ok(())
}

pub(super) fn duplicate_enemy(
    actors: &mut Vec<resonance_battle::Actor>,
    setup: &mut Setup,
) -> Result<()> {
    let mut enemy = setup.enemies[0].clone();
    let actor = actors[enemy.actor.index()].clone();
    enemy.actor = ActorId::from_index(actors.len())?;
    setup.enemies.push(enemy);
    actors.push(actor);
    Ok(())
}

pub(crate) fn formation_keys(session: &SessionData, selectors: &[u8]) -> Result<Vec<CharacterKey>> {
    selectors
        .iter()
        .map(|selector| native_key(session, u32::from(*selector)))
        .collect()
}

pub(in crate::battle) fn edge() -> ButtonInput {
    ButtonInput {
        held: true,
        pressed: true,
        released: false,
    }
}

impl Input {
    pub(in crate::battle) fn open() -> Self {
        Self {
            open: edge(),
            ..Default::default()
        }
    }

    pub(in crate::battle) fn confirm() -> Self {
        Self {
            confirm_a: edge(),
            ..Default::default()
        }
    }

    pub(in crate::battle) fn cancel() -> Self {
        Self {
            cancel_b: edge(),
            ..Default::default()
        }
    }

    pub(in crate::battle) fn shared(action: MenuAction) -> Self {
        Self {
            shared_menu: Some(action),
            ..Default::default()
        }
    }

    pub(in crate::battle) fn step(step: i8) -> Self {
        Self {
            step,
            ..Default::default()
        }
    }
}

pub(crate) struct Display;
impl Presentation for Display {
    fn request(&mut self, _: Request, _: Option<&Results>, _: &Battle) -> Result<()> {
        Ok(())
    }
}

/// The field is the suspended caller. Only the candidate and battle may
/// change during a visit. Every scenario has both menu and simulation input.
pub(crate) struct Scenario {
    pub candidate: Candidate,
    pub battle: Battle,
    pub field: Party,
    pub lifecycle: crate::battle::lifecycle::Lifecycle,
}

impl lifecycle::Input {
    pub(in crate::battle) fn with_pause(paused: bool) -> Self {
        Self {
            battle: BattleInput {
                paused,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub(in crate::battle) fn with_confirm(confirm: bool) -> Self {
        Self {
            confirm,
            ..Default::default()
        }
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
        let ui = self.candidate.menus.arte_ui_handle(&key)?;
        Ok((key, core, ui))
    }

    pub(in crate::battle) fn enter(&mut self) -> Result<()> {
        enter_battle(&mut self.candidate, &mut self.battle)
    }

    pub(in crate::battle) fn victory(&mut self) -> Result<()> {
        assert_eq!(self.battle.recognize_result(), Some(BattleResult::Victory));
        self.battle.retire_combat()?;
        Ok(())
    }

    pub(super) fn award(&mut self) -> Result<()> {
        self.candidate.select_leader(Some(0));
        self.candidate.construct_rewards(&mut self.battle)
    }

    pub(in crate::battle) fn actor(&self, id: ActorId) -> &resonance_battle::Actor {
        &self.battle.actors()[id.index()]
    }

    pub(super) fn leader(&self) -> ActorId {
        self.candidate.setup.actors[0].0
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
            step(&mut self.candidate, &mut self.battle)?;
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

    pub(in crate::battle) fn world(&mut self, input: BattleInput) -> Result<BattleFrame> {
        let cues = self.candidate.world_update(&mut self.battle, input)?;
        Ok(self.battle.publish(cues))
    }

    pub(in crate::battle) fn visit(
        &mut self,
        input: lifecycle::Input,
        display: &mut impl Presentation,
    ) -> Result<BattleFrame> {
        self.lifecycle
            .step(&mut self.battle, input, &mut self.candidate, display)
    }

    pub(super) fn enable_commands(&mut self, enabled: u8) -> Result<()> {
        let actors = self
            .candidate
            .setup
            .actors
            .iter()
            .map(|(id, _)| *id)
            .collect();
        let setup = command::Setup::new(actors, enabled, self.battle.actors(), false)?;
        self.lifecycle = lifecycle::Lifecycle::new(Some(setup));
        Ok(())
    }

    pub(super) fn view(&self) -> View {
        self.lifecycle
            .command_frame()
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

    pub(super) fn edit(&mut self, action: MenuAction) -> Result<EditorVisit> {
        self.candidate.update_editor(&mut self.battle, Some(action))
    }
}

impl Scenario {
    pub(in crate::battle) fn active(formation: &[u8], encounter: u16) -> Result<Self> {
        let mut scene = prepared_fixture(formation, encounter, &[])?;
        scene.enter()?;
        Ok(scene)
    }

    pub(super) fn reload(formation: &[u8], encounter: u16, saved: Party) -> Result<Self> {
        prepared_fixture_with_party(formation, encounter, &[], |party, _, _| {
            *party = saved;
            Ok(())
        })
    }

    pub(super) fn command(&mut self, command: Input) -> Result<(BattleFrame, Vec<Event>)> {
        let frame = self.visit(
            lifecycle::Input {
                command,
                ..Default::default()
            },
            &mut Display,
        )?;
        Ok((frame, self.lifecycle.take_command_events()))
    }

    /// Each row drives an operation and compares its result, with the input
    /// and one-based row retained in failures. No expected values are inferred.
    #[track_caller]
    pub(in crate::battle) fn check_steps<I: std::fmt::Debug, O: std::fmt::Debug + PartialEq>(
        &mut self,
        rows: impl IntoIterator<Item = (I, O)>,
        mut play: impl FnMut(&mut Self, I) -> Result<O>,
    ) -> Result<()> {
        for (row, (input, expected)) in (1..).zip(rows) {
            let context = format!("step {row}, input {input:?}");
            let actual = play(self, input).with_context(|| context.clone())?;
            assert_eq!(actual, expected, "{context}");
        }
        Ok(())
    }

    pub(super) fn recover_page(&mut self) -> Result<()> {
        self.lifecycle
            .recover_command_page(&mut self.battle, &mut self.candidate)
    }

    pub(super) fn party_value(&self) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(self.candidate.persistent_party())?)
    }

    pub(super) fn ui(&self) -> &UiState {
        &self.candidate.editor().unwrap().ui
    }

    pub(super) fn ui_value(&self, key: &str) -> i32 {
        self.candidate.editor_value(key)
    }

    pub(in crate::battle) fn use_item(&mut self, user: ActorId, item: u16) -> Result<()> {
        let request = use_on_self(user, item);
        release(&mut self.candidate, &mut self.battle, request)
    }
}

pub(crate) fn prepared_fixture(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
) -> Result<Scenario> {
    prepared_fixture_with_party(formation, encounter, techniques, |_, _, _| Ok(()))
}

pub(crate) fn prepared_fixture_with_party(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    configure: impl FnOnce(&mut Party, &SessionData, &MenuData) -> Result<()>,
) -> Result<Scenario> {
    prepared_fixture_with_story(formation, encounter, techniques, 2500, configure)
}

pub(crate) fn prepared_fixture_with_story(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    story: i32,
    configure: impl FnOnce(&mut Party, &SessionData, &MenuData) -> Result<()>,
) -> Result<Scenario> {
    load_fixture(
        formation,
        encounter,
        techniques,
        Diagnostics::default(),
        |party, session, menus, _, _| configure(party, session, menus),
    )?
    .prepare(story)
}

pub(crate) struct LoadedFixture {
    pub inputs: Assets,
    // Keep an overlay alive through preparation, including lazy file reads.
    _modification: tempfile::TempDir,
    party: Party,
    pub(in crate::battle) session: Arc<SessionData>,
    pub(in crate::battle) menus: Arc<MenuData>,
    scripts: Arc<crate::menu::script::Catalog>,
}

/// Installed-scene tests require the caller's exact asset set. Cases with a
/// conventional local cook use asset_root instead.
pub(in crate::battle) fn installed_assets() -> Result<Library> {
    let path = std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
    Library::open(std::path::Path::new(&path), &[])
}

pub(in crate::battle) fn asset_root(default: &str) -> std::path::PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../local")
                .join(default)
        })
}

pub(in crate::battle) fn fixture_base() -> Result<(std::path::PathBuf, Library)> {
    let root = asset_root("steam-assets");
    // Share only the immutable stock index. Each encounter captures a fresh
    // snapshot and any fixture edits open a separate layered library below.
    static STOCK: std::sync::OnceLock<Result<Library>> = std::sync::OnceLock::new();
    let library = STOCK
        .get_or_init(|| Library::open(&root, &[]))
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))?
        .clone();
    Ok((root, library))
}

/// One namespace ties the fixture's party, menu handles and captured assets together.
/// Script loading stays optional for tests that exercise the simulation directly.
pub(in crate::battle) struct Source {
    pub files: Files,
    pub session: Arc<SessionData>,
    pub menus: Arc<MenuData>,
}

impl Source {
    pub fn load(library: &Library, diagnostics: &Diagnostics) -> Result<Self> {
        let files =
            resonance_content::preparation::capture(library, &[], || false, diagnostics.clone())?;
        let session = Arc::new(SessionData::load(&files)?);
        let menus = session
            .rules
            .clone()
            .context("missing fixture menu rules")?;
        Ok(Self {
            files,
            session,
            menus,
        })
    }

    pub fn party(&self, formation: &[u8]) -> Result<Party> {
        fixture_party(&self.session, formation)
    }

    pub fn capture(&self, party: &Party, encounter: u16) -> Result<Assets> {
        let library = self.files.library().context("missing fixture namespace")?;
        Assets::capture(
            &mut library.snapshot(),
            &self.menus,
            &self.session,
            party,
            crate::battle::encounter::fixtures::native_formation(
                library,
                u32::from(encounter),
                13,
                DefeatPolicy::ResumeEvent,
            )?,
            self.files.diagnostics().clone(),
            &|| false,
        )
    }

    pub fn scripts(&self) -> Result<Arc<crate::menu::script::Catalog>> {
        Ok(Arc::new(crate::menu::script::Catalog::prepare(
            &self.files,
        )?))
    }
}

pub(in crate::battle) fn fixture_options(
    library: &Library,
    random_seed: u64,
) -> Result<PrepareOptions> {
    Ok(PrepareOptions {
        random_seed,
        field: Some(library.native_key(332)?),
        story: 2500,
        ..Default::default()
    })
}

pub(crate) fn load_fixture(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    diagnostics: Diagnostics,
    configure: impl FnOnce(
        &mut Party,
        &SessionData,
        &MenuData,
        &mut resonance_content::library::Snapshot,
        &std::path::Path,
    ) -> Result<()>,
) -> Result<LoadedFixture> {
    let (root, mut library) = fixture_base()?;
    let mut source = Source::load(&library, &diagnostics)?;
    let mut scripts = source.scripts()?;
    let session = source.session.as_ref();
    let mut party = source.party(formation)?;
    party.settings.battle_controls = [0; 4];
    for character in party.formation.clone() {
        let index = party.member_index(&character).map_err(anyhow::Error::msg)?;
        party
            .raise_level(session, index, 30, None, || 7)
            .map_err(anyhow::Error::msg)?;
    }
    for member in &mut party.members {
        member.techniques.clear();
        member.disabled_techniques.clear();
        member.arte_bindings.clear();
        member.ex_skills = [None, None, None, None];
        member.compound_ex_skills.clear();
        member.recent_compound_ex_skills.clear();
    }
    for (id, count) in [(1, 2), (37, 4)] {
        give_item(&mut party, session, id, count)?;
    }
    for &(character, technique) in techniques {
        let index = native_member(&party, session, u32::from(character))?;
        party.members[index]
            .techniques
            .insert(native_key(session, u32::from(technique))?);
    }
    let modification = tempfile::tempdir()?;
    configure(
        &mut party,
        session,
        &source.menus,
        &mut library.snapshot(),
        modification.path(),
    )?;
    if modification
        .path()
        .read_dir()?
        .next()
        .transpose()?
        .is_some()
    {
        library = Library::open(
            &root,
            &[resonance_content::library::Mod {
                name: "battle fixture edits".into(),
                root: modification.path().into(),
            }],
        )?;
        source = Source::load(&library, &diagnostics)?;
        scripts = source.scripts()?;
    }
    party.bind_rules(&source.session);
    party.validate(&source.session)?;
    Ok(LoadedFixture {
        inputs: source.capture(&party, encounter)?,
        _modification: modification,
        party,
        session: source.session,
        menus: source.menus,
        scripts,
    })
}

impl LoadedFixture {
    fn options(&self, story: i32) -> Result<PrepareOptions> {
        Ok(PrepareOptions {
            random_seed: 0x2345,
            field: Some(native_key(&self.session, 332)?),
            story,
            victory_story_flags: [true; 2],
            ..Default::default()
        })
    }

    pub fn prepare(self, story: i32) -> Result<Scenario> {
        let prepared = self
            .inputs
            .prepare(&self.menus, self.options(story)?, |sound| Ok(Some(sound)))?;
        self.activate(prepared)
    }

    #[cfg(feature = "test-support")]
    pub(super) fn with_actors(
        self,
        configure: impl FnOnce(
            &mut [(resonance_battle::Actor, resonance_battle::ActorSetup)],
        ) -> Result<()>,
    ) -> Result<Scenario> {
        let prepared = self.inputs.prepare_fixture(
            &self.menus,
            self.options(2500)?,
            |sound| Ok(Some(sound)),
            configure,
        )?;
        self.activate(prepared)
    }

    fn activate(self, prepared: crate::battle::encounter::Prepared) -> Result<Scenario> {
        let mut candidate = Candidate::new(
            prepared.results,
            prepared.core.actors(),
            self.party.clone(),
            Default::default(),
            self.session,
            self.menus,
            self.inputs.catalogue,
        )?;
        candidate.set_menu_scripts(self.scripts);
        Ok(Scenario {
            candidate,
            battle: prepared.core,
            field: self.party,
            lifecycle: prepared.lifecycle,
        })
    }
}

pub(crate) fn step(
    candidate: &mut Candidate,
    battle: &mut Battle,
) -> Result<resonance_battle::BattleFrame> {
    let cues = candidate.world_update(battle, BattleInput::default())?;
    Ok(battle.publish(cues))
}

pub(crate) fn enter_battle(candidate: &mut Candidate, battle: &mut Battle) -> Result<()> {
    for _ in 0..600 {
        let frame = step(candidate, battle)?;
        if battle.phase() == resonance_battle::BattlePhase::Combat && !frame.clock.paused() {
            return Ok(());
        }
        ensure!(!battle.is_diagnostic(), "battle entry entered diagnostics");
    }
    anyhow::bail!("battle entry did not enable actor control")
}

pub(crate) fn escape(candidate: &mut Candidate, battle: &mut Battle) -> Result<BattleOutcome> {
    // Isolate the persistent finish boundary from the authored escape timeline.
    // Actual event/once-only commit is covered by the existing Completed tests.
    battle.recognize_escape(true)?;
    ensure!(
        battle.recognize_result() == Some(BattleResult::Escaped),
        "escape not recognized"
    );
    candidate.recorded_escape = true;
    candidate.party.battles.record_escape();
    battle
        .finish_result()?
        .outcome
        .context("missing escape outcome")
}
