//! A captured battle and its party always use a single resource namespace.
//! Both CPU integration replays and result transactions build on this source.
use anyhow::{Context, Result};
use resonance_battle::{
    ActionId, ActionKey, ActionRequest, ActorId, Battle, BattleFrame, BattleInput,
};
use resonance_content::{
    characters::Key as CharacterKey, diagnostics::Diagnostics, library::Library, prepared::Files,
    session::SessionData,
};
use resonance_events::{
    battle::{DefeatPolicy, Setup},
    party::Party,
};
use resonance_game::battle::encounter::{Assets, PrepareOptions, Prepared};
use std::sync::Arc;

#[path = "../../../resonance-events/tests/common/formation.rs"]
mod formation;

pub struct Source {
    pub files: Files,
    pub session: Arc<SessionData>,
    pub story: i32,
    pub colette_state: i32,
}

impl Source {
    pub fn load() -> Result<Self> {
        let library = match std::env::var_os("RESONANCE_TEST_OVERLAY") {
            Some(path) => Library::open_paths(&super::asset_root(), &[path.into()])?,
            None => super::try_library()?,
        };
        Self::from_library(&library)
    }

    pub fn from_library(library: &Library) -> Result<Self> {
        Self::open(library, Diagnostics::new(true))
    }

    pub fn open(library: &Library, diagnostics: Diagnostics) -> Result<Self> {
        let files = resonance_content::preparation::capture(library, &[], || false, diagnostics)?;
        let session = Arc::new(SessionData::load(&files)?);
        Ok(Self {
            files,
            session,
            story: 2500,
            colette_state: 0,
        })
    }

    pub fn party_without_skills(&self, formation: &[u8], controls: [u8; 4]) -> Result<Party> {
        let mut party = self.party(formation)?;
        party.settings.battle_controls = controls;
        clear_skills(&mut party);
        Ok(party)
    }

    pub fn prepare(&self, party: &Party) -> Result<(Assets, Prepared)> {
        self.prepare_formation(party, 2)
    }

    pub fn prepare_formation(&self, party: &Party, formation: u16) -> Result<(Assets, Prepared)> {
        party.validate(&self.session)?;
        self.prepare_with(party, formation, DefeatPolicy::GameOver, self.options()?)
    }

    pub fn prepare_with(
        &self,
        party: &Party,
        formation: u16,
        defeat: DefeatPolicy,
        options: PrepareOptions,
    ) -> Result<(Assets, Prepared)> {
        let inputs = self.capture_for(party, formation, defeat)?;
        let (assets, prepared, _) = inputs.prepare_named(options)?;
        Ok((assets, prepared))
    }

    pub fn party(&self, formation: &[u8]) -> Result<Party> {
        fixture_party(&self.session, formation)
    }

    pub fn options(&self) -> Result<PrepareOptions> {
        Ok(PrepareOptions {
            story: self.story,
            colette_state: self.colette_state,
            ..fixture_options(namespace(&self.files)?, 0x2345)?
        })
    }

    pub fn capture(&self, party: &Party, encounter: u16) -> Result<Assets> {
        self.capture_for(party, encounter, DefeatPolicy::ResumeEvent)
    }

    pub fn scripts(&self) -> Result<Arc<resonance_game::menu::script::Catalog>> {
        Ok(Arc::new(resonance_game::menu::script::Catalog::prepare(
            &self.files,
        )?))
    }

    pub fn capture_for(
        &self,
        party: &Party,
        formation: u16,
        defeat: DefeatPolicy,
    ) -> Result<Assets> {
        let setup = opening_setup(&self.files, formation, defeat)?;
        capture_fixture(&self.files, &self.session, party, setup)
    }
}

pub fn namespace(files: &Files) -> Result<&Library> {
    files.library().context("missing fixture namespace")
}

pub fn formation_index(party: &Party, slot: usize) -> Result<usize> {
    let owner = party
        .formation
        .get(slot)
        .with_context(|| format!("missing party slot {slot}"))?;
    party.member_index(owner).map_err(anyhow::Error::msg)
}

pub fn formation_keys(session: &SessionData, ids: &[u8]) -> Result<Vec<CharacterKey>> {
    let library = &session.namespace;
    ids.iter()
        .map(|&id| library.native_key(id.into()))
        .collect()
}

pub fn fixture_party(session: &SessionData, formation: &[u8]) -> Result<Party> {
    let mut party = Party::new(session, Default::default())?;
    party.formation = formation_keys(session, formation)?;
    party.field_leader = party.formation.first().cloned();
    Ok(party)
}

/// Leave only the explicit skills selected by each replay. Level changes
/// may grant techniques, so clear them after any scripted progression.
pub fn clear_skills(party: &mut Party) {
    for member in &mut party.members {
        member.training.techniques.clear();
        member.disabled_techniques.clear();
        member.training.arte_bindings.clear();
        member.training.ex_skills = Default::default();
        member.training.compound_ex_skills.clear();
        member.training.recent_compound_ex_skills.clear();
    }
}

pub fn opening_setup(files: &Files, formation: u16, defeat: DefeatPolicy) -> Result<Setup> {
    formation::native_formation(namespace(files)?, formation.into(), 13, defeat)
}

pub fn fixture_options(library: &Library, random_seed: u64) -> Result<PrepareOptions> {
    Ok(PrepareOptions {
        random_seed,
        field: Some(library.native_key(332)?),
        story: 2500,
        ..Default::default()
    })
}

pub fn capture_fixture(
    files: &Files,
    session: &SessionData,
    party: &Party,
    setup: Setup,
) -> Result<Assets> {
    Assets::capture(
        &mut namespace(files)?.prepare(files.diagnostics().clone(), &|| false),
        session,
        party.clone(),
        setup,
    )
}

/// Observe readiness after a complete tick. Model-driven attacks and detached
/// scripted fights can advance the appropriate clocks while waiting for input.
pub fn await_combat(
    battle: &mut Battle,
    limit: u16,
    mut step: impl FnMut(&mut Battle) -> Result<BattleFrame>,
    ready: impl Fn(&Battle, &BattleFrame) -> bool,
) -> Result<()> {
    for _ in 0..limit {
        let frame = step(battle)?;
        if battle.phase() == resonance_battle::BattlePhase::Combat
            && !frame.clock.paused()
            && ready(battle, &frame)
        {
            return Ok(());
        }
    }
    anyhow::bail!("prepared encounter did not enter running combat in {limit} ticks")
}

pub fn enter_combat(battle: &mut Battle, limit: u16) -> Result<()> {
    await_combat(
        battle,
        limit,
        |battle| battle.step(Default::default()),
        |_, _| true,
    )
}

pub fn enter_battle(battle: &mut Battle) -> Result<()> {
    await_combat(
        battle,
        600,
        |battle| battle.step(Default::default()),
        |battle, _| !battle.is_paused(),
    )
}

pub fn enter_animated(battle: &mut Battle) -> Result<()> {
    await_combat(
        battle,
        600,
        |battle| step_and_animate(battle, Default::default(), true),
        |battle, _| !battle.is_paused(),
    )
}

pub fn step_and_animate(
    battle: &mut Battle,
    input: BattleInput,
    settle: bool,
) -> Result<BattleFrame> {
    let mut frame = battle.step(input)?;
    let clock = frame.clock;
    battle.advance_models(&mut frame, clock, settle)?;
    Ok(frame)
}

pub fn request(actor: ActorId, action: ActionKey, target: ActorId) -> BattleInput {
    ActionRequest {
        actor,
        action,
        target,
    }
    .into()
}

pub fn begin_action(
    battle: &mut Battle,
    actor: ActorId,
    action: ActionKey,
    target: ActorId,
) -> Result<(ActionId, BattleFrame)> {
    let frame = battle.step(request(actor, action, target))?;
    let handle = frame
        .actions
        .iter()
        .find(|(id, owner, _)| *owner == actor && battle.action_definition(*id) == Some(action))
        .with_context(|| format!("{action:?} did not start for {actor:?}"))?
        .0;
    Ok((handle, frame))
}

pub fn technique(
    library: &Library,
    key: &resonance_content::arte::document::Key,
) -> Result<resonance_battle::TechniqueId> {
    let catalogue = library.catalogue::<resonance_content::arte::document::Entry>()?;
    Ok(resonance_battle::TechniqueId(
        catalogue.resolve(key)?.try_into()?,
    ))
}
