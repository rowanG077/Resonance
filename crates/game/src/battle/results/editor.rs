//! Run the same menu programs as the field against the suspended encounter.
//! The editor owns its coroutine and layout. The candidate owns the roster.
use super::super::command::TechTarget;
use super::*;
use crate::menu::{
    Input, Menu, Page, Resources,
    script::{Catalog, Frame},
    techniques,
};
use resonance_content::{menu_screen::Access as Service, prepared::Files};

/// Result of a validated cast. Only enemy casts still need a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::battle) enum Cast {
    Enemy(TechTarget),
    Ally,
    SelfTarget,
}

/// Only script admission, input and layout failures are recoverable.
/// Combat validation and transaction failures must still stop the encounter.
#[derive(Debug)]
pub(in crate::battle) struct EditorFault;
impl std::fmt::Display for EditorFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("battle menu script failed")
    }
}

impl Setup {
    pub(super) fn menu_stats<'a>(
        &'a self,
        party: &'a Party,
        ledger: &'a resonance_battle::Ledger,
    ) -> crate::menu::stats::Projection<'a> {
        crate::menu::stats::Projection::new(self.devils_arms_unlocked, &party.battles.kills)
            .with_battle(&self.actors, ledger)
    }

    fn menu_context<'a>(
        &'a self,
        committed: &'a Party,
        actors: &'a [(ActorId, CharacterKey)],
        battle: &'a Battle,
        connected: &'a [bool; 4],
    ) -> techniques::Context<'a> {
        techniques::Context::Battle {
            battle,
            actors,
            connected,
            committed,
            stats: self.menu_stats(committed, battle.ledger()),
        }
    }
}

impl Candidate {
    pub fn editor_roster<'a>(
        &'a self,
        connected: &'a [bool; 4],
        battle: &'a Battle,
    ) -> Result<techniques::Page<'a>> {
        let menu = self.editor().context("missing battle editor")?;
        Ok(techniques::Page {
            party: self.menu_party(),
            session: &self.session,
            data: &self.menus,
            binding: &menu.drafts().arte_binding,
            context: self
                .setup
                .menu_context(&self.party, &self.menu_actors, battle, connected),
        })
    }

    pub fn command_script(&self) -> Option<&Frame> {
        self.script.frame()
    }

    /// A script-only child of the strip owns the whole menu surface. Stock
    /// editors have their own admission and keep the strip underneath.
    pub fn linked_menu(&self) -> Option<&Menu> {
        self.editor().filter(|menu| menu.page() == Page::Main)
    }

    pub fn replaces_command_page(&self) -> bool {
        self.script.replaces_page() || self.linked_menu().is_some() || self.awaiting_editor()
    }

    pub fn awaiting_editor(&self) -> bool {
        self.editor().is_some_and(Menu::awaiting_battle_editor)
    }
    pub fn disable_command_script(&mut self) {
        self.script.closing = true;
    }

    pub fn editor(&self) -> Option<&Menu> {
        let menu = &self.script.screen.as_ref()?.0;
        menu.battle_child_active().then_some(menu)
    }

    pub(in crate::battle) fn menu_resources(&self) -> Arc<Resources> {
        Arc::new(Resources {
            scripts: self.script.catalog.clone(),
            session: self.session.clone(),
            data: self.menus.clone(),
            files: Arc::new(Files::default()),
        })
    }

    pub fn set_menu_scripts(&mut self, catalog: Arc<Catalog>) {
        self.script.catalog = Some(catalog);
    }

    pub fn editor_frame(&self) -> Option<&Frame> {
        self.editor()?.script_frame()
    }

    pub(in crate::battle) fn start_editor(
        &mut self,
        page: Page,
        battle: &Battle,
        connected: [bool; 4],
    ) -> Result<EditorVisit> {
        let combat = battle.phase() == BattlePhase::Combat;
        let allowed = match page {
            Page::Tech => combat,
            Page::Unison => combat && self.setup.story >= crate::menu::unison::UNLOCK_STORY as u32,
            Page::Equip | Page::Strategy | Page::Main => true,
            _ => anyhow::bail!("unsupported battle editor {}", page.screen()),
        };
        let requested = self.awaiting_editor();
        ensure!(
            allowed || requested,
            "unavailable battle editor {}",
            page.screen()
        );
        self.begin_menu(battle)?;
        let party = self.menu_party.as_mut().context("missing battle roster")?;
        match page {
            Page::Equip | Page::Main => {
                party.formation = self
                    .menu_actors
                    .iter()
                    .map(|(_, member)| member.clone())
                    .collect();
            }
            Page::Unison => crate::menu::unison::validate_formation(party)?,
            Page::Tech => techniques::validate_formation(party)?,
            _ => {}
        }
        let script = &mut self.script;
        let menu = &mut script.screen.as_mut().context("missing battle screen")?.0;
        // Tech and Unison retain reserves in the draft, but an explicit
        // member request must select an actor in this battle.
        let members = if matches!(page, Page::Tech | Page::Unison) {
            self.menu_actors.len()
        } else {
            party.formation.len()
        };
        if requested && (!allowed || menu.character >= members) {
            menu.reject_battle_editor().context(EditorFault)?;
            return Ok(EditorVisit {
                closed: true,
                ..Default::default()
            });
        }
        script.equipment_pending = page == Page::Equip;
        script.strategy_pending = page == Page::Strategy;
        if page == Page::Main {
            ensure!(menu.battle_child_active(), "missing battle strip child");
        } else {
            menu.enter_battle_page(page).context(EditorFault)?;
        }
        self.editor_tick(page, battle, &connected, None)
    }

    pub fn editor_character(&self) -> Option<usize> {
        self.editor().map(|menu| menu.character)
    }

    pub(in crate::battle) fn leave_editor(&mut self) {
        self.menu_party = None;
        self.script.equipment_pending = false;
        self.script.strategy_pending = false;
        if let Some(screen) = &mut self.script.screen {
            screen.0.leave_battle_page();
        }
    }

    /// Resolve transactions only after a complete input and layout pass,
    /// while combat is still paused.
    pub(in crate::battle) fn advance_editor(
        &mut self,
        page: Page,
        battle: &mut Battle,
        connected: &[bool; 4],
        issuer: ActorId,
        input: (crate::field::FieldInput, Input),
    ) -> Result<(EditorVisit, Option<Cast>)> {
        let mut visit = self.editor_tick(page, battle, connected, Some(input))?;
        let cast = match visit.edit.take() {
            Some(techniques::Edit::BattleCast {
                member,
                technique,
                target,
            }) => {
                let cast = self.try_cast(battle, issuer, member, &technique, target)?;
                if cast.is_some() {
                    visit.closed = true;
                } else {
                    visit.cue = Some(symphonia_constants::ServiceCue::Error);
                }
                cast
            }
            Some(edit) => {
                self.apply_tech_effect(battle, edit)?;
                None
            }
            None => None,
        };
        // The operation determines the commit boundary, regardless of which
        // controller requested it. Loadouts remain drafts until normal exit.
        if visit.changed {
            if visit.service == Some(Service::Equip) {
                self.script.equipment_pending = true;
            } else {
                self.script.strategy_pending |= visit.service == Some(Service::Strategy);
                self.publish_menu_edits();
            }
        }
        if visit.closed && self.script.equipment_pending {
            self.finish_equipment(battle)?;
        }
        Ok((visit, cast))
    }

    fn editor_tick(
        &mut self,
        page: Page,
        battle: &Battle,
        connected: &[bool; 4],
        input: Option<(crate::field::FieldInput, Input)>,
    ) -> Result<EditorVisit> {
        let screen = self
            .script
            .screen
            .as_mut()
            .context("missing battle editor")?;
        if self.setup.story < crate::menu::unison::UNLOCK_STORY as u32 {
            screen.restrict_unison();
        }
        let menu = &mut screen.0;
        ensure!(
            menu.page() == page,
            "wrong battle editor for {}",
            page.screen()
        );
        let combat = self
            .setup
            .menu_context(&self.party, &self.menu_actors, battle, connected);
        menu.battle_editor_tick(&mut self.menu_party, input, Some(combat))
            .context(EditorFault)
    }
}
