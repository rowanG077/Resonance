//! The active screen lends exactly one source of gameplay data. An editor in
//! combat uses the battle's committed roster. A vendor keeps the event party,
//! and a battle inventory never lends it to a script.
use super::super::{Frame, Menu, Page, Service, ServiceView};
use crate::{
    field::Service as FieldService,
    menu::{Resources, Roster, items::ItemRow},
};
use anyhow::{Context, Result, ensure};
use resonance_content::menu_data::MenuData;
use resonance_events::party::Party;

#[derive(Clone, Copy)]
pub enum BattlePage<'a> {
    Editor(&'a Menu, Roster<'a>),
    Items(&'a [ItemRow], &'a MenuData),
}

impl BattlePage<'_> {
    pub fn kind(self) -> Page {
        match self {
            Self::Editor(menu, _) => menu.page(),
            Self::Items(..) => Page::Items,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub enum MenuScene<'a> {
    #[default]
    Empty,
    Menu(&'a Menu),
    Battle(BattlePage<'a>),
    Service(&'a FieldService, &'a Party),
}

impl<'a> MenuScene<'a> {
    /// An editor opened over a shop owns the cursor and roster until it closes.
    pub fn live(field: &'a crate::Live) -> Self {
        if let Some(menu) = &field.menu {
            return Self::Menu(menu);
        }
        match (&field.service, &field.events.world.party) {
            (Some(service), Some(party)) => Self::Service(service, party),
            _ => Self::Empty,
        }
    }

    pub fn is_battle(self) -> bool {
        matches!(self, Self::Battle(_))
    }

    pub fn player_menu(self) -> Option<&'a Menu> {
        match self {
            Self::Menu(menu) | Self::Battle(BattlePage::Editor(menu, _)) => Some(menu),
            _ => None,
        }
    }

    pub fn menu(self) -> Result<&'a Menu> {
        self.player_menu().context("no player menu")
    }

    pub fn script(self) -> Option<&'a Frame> {
        match self {
            Self::Service(service, _) => service.scripts()?.frame(),
            _ => self.player_menu()?.script_frame(),
        }
    }

    pub fn service(self) -> Option<ServiceView<'a>> {
        match self {
            Self::Service(FieldService::Shop(s), p) => Some(ServiceView::Shop(s, p)),
            Self::Service(FieldService::Crafting(c), p) => Some(ServiceView::Crafting(c, p)),
            Self::Service(FieldService::Casino(c), _) => Some(ServiceView::Casino(c)),
            _ => None,
        }
    }

    pub fn resources(self) -> Result<&'a Resources> {
        match self {
            Self::Service(FieldService::Shop(s), _) => Ok(&s.resources),
            Self::Service(FieldService::Crafting(c), _) => Ok(&c.resources),
            _ => self
                .menu()?
                .resources
                .as_deref()
                .context("missing menu data"),
        }
    }

    pub fn party(self) -> Result<&'a Party> {
        match self {
            Self::Service(_, p) => Ok(p),
            Self::Battle(BattlePage::Editor(_, roster)) => Ok(roster.party),
            Self::Empty => anyhow::bail!("no party"),
            _ => Ok(&self.menu()?.progress().context("missing party")?.party),
        }
    }

    pub fn data(self) -> Result<&'a MenuData> {
        match self {
            Self::Battle(BattlePage::Items(_, data)) => Ok(data),
            Self::Empty => anyhow::bail!("no menu data"),
            _ => Ok(&self.resources()?.session.rules),
        }
    }

    pub fn roster(self, service: Option<Service>) -> Result<Roster<'a>> {
        let menu = self.menu()?;
        let roster = if let Self::Battle(BattlePage::Editor(_, roster)) = self {
            roster
        } else {
            ensure!(
                menu.checkpoint.is_some() && menu.resources.is_some(),
                "missing field roster"
            );
            menu.roster()
        };
        if let Some(service) = service {
            ensure!(
                menu.supports_service(service, roster.combat),
                "{service:?} service unavailable"
            );
        }
        Ok(roster)
    }

    /// The equipped slots and stats are visible even when editing is locked.
    pub fn equipment(self, require_access: bool) -> Result<Roster<'a>> {
        if let Some(page) = self.service().and_then(ServiceView::vendor_equipment) {
            return Ok(page);
        }
        self.roster(require_access.then_some(Service::Equip))
    }
}
