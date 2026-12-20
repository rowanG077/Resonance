//! Shared CPU encounters, from an in-memory roster or a captured installation.
//! Both sources admit a real candidate, battle and lifecycle with a separate
//! field snapshot for checking persistence at the return boundary.
use super::{
    Presentation,
    command::Input,
    encounter::{Assets, PrepareOptions},
    lifecycle,
    results::{Candidate, Setup},
};
use crate::common::battle::{self as source, fixture_party};
pub(super) use crate::common::battle::{Source, fixture_options, formation_keys};
use crate::menu::MenuAction;
use anyhow::{Context, Result};
use resonance_battle::{
    Actor, ActorId, Battle, BattleFrame, BattleInput, BattleResult, ButtonInput, TechniqueId,
    item::Release,
};
use resonance_content::{
    Required, arte::document::Entry as ArteEntry, diagnostics::Diagnostics, items::Key as ItemKey,
    library::Library, session::SessionData,
};
use resonance_events::party::Party;
use std::sync::Arc;

mod native;
pub(super) use native::*;

/// The field is the suspended caller. Only the candidate and battle may
/// change during a visit. Every scenario has both menu and simulation input.
pub(super) struct Scenario {
    pub battle: Battle,
    pub field: Party,
    pub lifecycle: lifecycle::Lifecycle,
}

impl Scenario {
    /// Native and cooked cases admit the same field snapshot, then take
    /// separate candidate and field observations throughout the encounter.
    fn admit(
        session: Arc<SessionData>,
        field: Party,
        setup: Setup,
        battle: Battle,
        mut lifecycle: lifecycle::Lifecycle,
    ) -> Result<Self> {
        let candidate = Candidate::new(
            setup,
            battle.actors(),
            field.clone(),
            Default::default(),
            session,
        )?;
        lifecycle.admit(candidate);
        Ok(Self {
            battle,
            field,
            lifecycle,
        })
    }

    pub(super) fn live(&self) -> &Candidate {
        self.lifecycle.candidate().expect("encounter is not active")
    }

    pub(super) fn active(formation: &[u8], encounter: u16) -> Result<Self> {
        Installed::new(formation, encounter, &[])?.enter()
    }

    pub(super) fn reload(formation: &[u8], encounter: u16, saved: Party) -> Result<Self> {
        let mut installed = Installed::new(formation, encounter, &[])?;
        installed.party = saved;
        installed.start()
    }

    /// Each row drives an operation and compares its result, with the input
    /// and one-based row retained in failures. No expected values are inferred.
    #[track_caller]
    pub(super) fn check_steps<I: std::fmt::Debug, O: std::fmt::Debug + PartialEq>(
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

    pub(super) fn visit(
        &mut self,
        input: lifecycle::Input,
        display: &mut impl Presentation,
    ) -> Result<BattleFrame> {
        self.lifecycle.step(&mut self.battle, input, display)
    }

    pub(super) fn enable_commands(&mut self, enabled: u8) {
        self.lifecycle.enable_commands(enabled);
    }

    pub(super) fn victory(&mut self) -> Result<()> {
        assert_eq!(self.battle.recognize_result(), Some(BattleResult::Victory));
        self.battle.retire_combat()?;
        Ok(())
    }

    pub(super) fn actor(&self, id: ActorId) -> &Actor {
        &self.battle.actors()[id]
    }

    pub(super) fn cast_request(
        &self,
        actor: ActorId,
        technique: TechniqueId,
    ) -> Result<BattleInput> {
        let target = self.battle.target(actor).context("missing opponent")?;
        let action = self
            .battle
            .prepared_technique(actor, technique)
            .context("missing prepared technique")?
            .action;
        Ok(source::request(actor, action, target))
    }

    /// Drive the simulation without menu or lifecycle processing.
    pub(super) fn world(&mut self, input: BattleInput) -> Result<BattleFrame> {
        let cues = self
            .lifecycle
            .live_mut()
            .world_update(&mut self.battle, input)?;
        Ok(self.battle.publish(cues))
    }

    pub(super) fn step(&mut self) -> Result<BattleFrame> {
        self.world(BattleInput::default())
    }

    pub(super) fn enter(&mut self) -> Result<()> {
        let candidate = self.lifecycle.live_mut();
        source::await_combat(
            &mut self.battle,
            600,
            |battle| {
                let cues = candidate.world_update(battle, Default::default())?;
                (!battle.is_diagnostic()).require("battle entry entered diagnostics")?;
                Ok(battle.publish(cues))
            },
            |_, _| true,
        )
    }

    pub(super) fn use_item(&mut self, user: ActorId, item: u16) -> Result<()> {
        self.release(use_on_self(user, item))
    }

    pub(super) fn release(&mut self, request: Release) -> Result<()> {
        self.battle.queue_item(request)?;
        self.finish_release(300)
    }

    pub(super) fn finish_release(&mut self, limit: u16) -> Result<()> {
        for _ in 0..limit {
            self.step()?;
            if self.battle.pending_item().is_none() {
                return Ok(());
            }
        }
        anyhow::bail!("queued item did not complete")
    }
}

pub(super) fn native_key<T: resonance_content::resources::Resource>(
    session: &SessionData,
    selector: u32,
) -> Result<resonance_content::resources::Key<T>> {
    session.namespace.native_key::<T>(selector)
}

pub(super) fn native_handle<T: resonance_content::resources::Resource>(
    session: &SessionData,
    selector: u32,
) -> Result<u16> {
    Ok(u16::try_from(
        session
            .catalogue::<T>()?
            .resolve(&native_key(session, selector)?)?,
    )?)
}

pub(super) fn technique(data: &SessionData, original: u32) -> Result<TechniqueId> {
    Ok(TechniqueId(native_handle::<ArteEntry>(data, original)?))
}

pub(super) fn native_member(party: &Party, data: &SessionData, owner: u32) -> Result<usize> {
    party
        .member_index(&native_key(data, owner)?)
        .map_err(anyhow::Error::msg)
}

pub(super) fn native_item(session: &SessionData, original: u16) -> Result<ItemKey> {
    native_key::<resonance_content::items::Entry>(session, u32::from(original))
}

pub(super) fn native_item_id(session: &SessionData, original: u16) -> Result<u16> {
    Ok(native_item_with_id(session, original)?.1)
}

pub(super) fn native_item_with_id(session: &SessionData, original: u16) -> Result<(ItemKey, u16)> {
    let key = native_item(session, original)?;
    let handle = session.rules.item_ui_handle(&key)?;
    Ok((key, handle))
}

pub(super) fn use_on_self(user: ActorId, item: u16) -> Release {
    Release {
        user,
        target: user,
        item,
    }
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

impl Input {
    pub(super) fn open() -> Self {
        Self {
            open: edge(),
            ..Default::default()
        }
    }

    pub(super) fn confirm() -> Self {
        Self {
            confirm_a: edge(),
            ..Default::default()
        }
    }

    pub(super) fn cancel() -> Self {
        Self {
            cancel_b: edge(),
            ..Default::default()
        }
    }

    pub(super) fn shared(action: MenuAction) -> Self {
        Self {
            shared_menu: Some(action),
            ..Default::default()
        }
    }

    pub(super) fn step(step: i8) -> Self {
        Self {
            step,
            ..Default::default()
        }
    }
}

impl lifecycle::Input {
    pub(super) fn with_pause(paused: bool) -> Self {
        Self {
            battle: BattleInput {
                paused,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub(super) fn with_confirm(confirm: bool) -> Self {
        Self {
            confirm,
            ..Default::default()
        }
    }
}

pub(super) fn edge() -> ButtonInput {
    ButtonInput {
        held: true,
        pressed: true,
        released: false,
    }
}

pub(super) struct LoadedFixture {
    pub inputs: Assets,
    pub source: Source,
    party: Party,
    // Keep an overlay alive through preparation, including lazy file reads.
    overlay: Option<tempfile::TempDir>,
}

/// Installed-scene tests require the caller's exact asset set. Cases with a
/// conventional local cook use asset_root instead.
pub(super) fn installed_assets() -> Result<Library> {
    crate::common::required_root()?;
    crate::common::try_library()
}

pub(super) fn asset_root(default: &str) -> std::path::PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../local")
                .join(default)
        })
}

/// A mutable party bound to a cooked encounter. Ordinary test cases prepare
/// directly from stock assets. Only edits to resources need an overlay.
pub(super) struct Installed {
    pub party: Party,
    pub source: Source,
    encounter: u16,
}

impl Installed {
    pub fn new(formation: &[u8], encounter: u16, techniques: &[(u8, u16)]) -> Result<Self> {
        Self::open(formation, encounter, techniques, Diagnostics::default())
    }

    pub fn open(
        formation: &[u8],
        encounter: u16,
        techniques: &[(u8, u16)],
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        let source = Source::open(&crate::common::try_library()?, diagnostics)?;
        let session = source.session.as_ref();
        let mut party = source.party(formation)?;
        party.settings.battle_controls = [0; 4];
        for slot in 0..party.formation.len() {
            let index = source::formation_index(&party, slot)?;
            party
                .raise_level(session, index, 30, None, || 7)
                .map_err(anyhow::Error::msg)?;
        }
        source::clear_skills(&mut party);
        for (id, count) in [(1, 2), (37, 4)] {
            give_item(&mut party, session, id, count)?;
        }
        for &(character, technique) in techniques {
            let index = native_member(&party, session, u32::from(character))?;
            party.members[index]
                .training
                .techniques
                .insert(native_key(session, u32::from(technique))?);
        }
        Ok(Self {
            party,
            source,
            encounter,
        })
    }

    pub fn enter(self) -> Result<Scenario> {
        let mut scene = self.start()?;
        scene.enter()?;
        Ok(scene)
    }

    pub fn start(self) -> Result<Scenario> {
        self.capture()?.prepare()
    }

    pub fn capture(mut self) -> Result<LoadedFixture> {
        self.party.bind_rules(&self.source.session);
        self.party.validate(&self.source.session)?;
        Ok(LoadedFixture {
            inputs: self.source.capture(&self.party, self.encounter)?,
            party: self.party,
            source: self.source,
            overlay: None,
        })
    }
}

/// A fault-injection case owns a separate mod layer until its last lazy read.
pub(super) fn load_fixture(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    diagnostics: Diagnostics,
    configure: impl FnOnce(
        &mut Party,
        &SessionData,
        &mut resonance_content::library::Snapshot,
        &std::path::Path,
    ) -> Result<()>,
) -> Result<LoadedFixture> {
    let mut installed = Installed::open(formation, encounter, techniques, diagnostics.clone())?;
    let modification = tempfile::tempdir()?;
    configure(
        &mut installed.party,
        &installed.source.session,
        &mut installed
            .source
            .session
            .namespace
            .prepare(diagnostics.clone(), &|| false),
        modification.path(),
    )?;
    if modification
        .path()
        .read_dir()?
        .next()
        .transpose()?
        .is_some()
    {
        let library = crate::common::mod_library("battle fixture edits", modification.path())?;
        installed.source = Source::open(&library, diagnostics)?;
    }
    let mut ready = installed.capture()?;
    ready.overlay = Some(modification);
    Ok(ready)
}

impl LoadedFixture {
    pub fn prepare(self) -> Result<Scenario> {
        self.activate(|assets, options| assets.prepare(options, |sound| Ok(Some(sound))))
    }

    #[cfg(feature = "test-support")]
    pub(super) fn with_actors(
        self,
        configure: impl FnOnce(&mut [resonance_battle::ParticipantMut<'_>]) -> Result<()>,
    ) -> Result<Scenario> {
        self.activate(|assets, options| {
            assets.prepare_fixture(options, |sound| Ok(Some(sound)), configure)
        })
    }

    fn activate(
        self,
        prepare: impl FnOnce(&Assets, PrepareOptions) -> Result<crate::battle::encounter::Prepared>,
    ) -> Result<Scenario> {
        let scripts = self.source.scripts()?;
        let mut options = self.source.options()?;
        options.event_flags.extend([27, 28]);
        let prepared = prepare(&self.inputs, options)?;
        let mut scene = Scenario::admit(
            self.source.session,
            self.party,
            prepared.results,
            prepared.core,
            prepared.lifecycle,
        )?;
        scene.lifecycle.live_mut().set_menu_scripts(scripts);
        Ok(scene)
    }
}
