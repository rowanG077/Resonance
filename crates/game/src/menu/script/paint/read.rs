//! Both VMs borrow gameplay data and their own plain-text store for a call.
//! Drawing, rich text and mutations stay outside the reader. Cached lists last one pass
//! and are discarded before a controller changes the party.
use super::super::*;
use super::{BattlePage, MenuScene, Painter};
use crate::menu::{Resources, stats::Projection};
use crate::menu::{Roster, techniques};
use resonance_content::{menu_data::MenuData, session::SessionData};
use symphonia_script::stdlib::TextStore;

// The text store and the immutable game sample are disjoint. Lend the
// VM's existing arena to the query so names only need to be copied once.
pub(in crate::menu::script) fn with_text<H: Read>(
    host: &mut H,
    f: impl FnOnce(&mut H, &mut TextStore) -> Reply,
) -> Reply {
    let store = host.text_store().ok_or("no text store")?;
    let mut texts = std::mem::take(store);
    let result = f(host, &mut texts);
    *host.text_store().unwrap() = texts;
    result
}

// A controller reads the live transaction. A painter sees only the scene
// the renderer lent it. Neither can fall back to another screen's state.
macro_rules! readers {
    ({
        $(fn $query:ident $args:tt -> $ret:ty => $controller:expr, $paint:expr;)+
    } $($common:item)*) => {
        pub(in crate::menu::script) trait Read: VmHost {
            $(fn $query $args -> $ret;)+
            $($common)*
        }
        impl Read for Host<'_> {
            $(fn $query $args -> $ret { $controller })+
        }
        impl Read for Painter<'_> {
            $(fn $query $args -> $ret { $paint })+
        }
    };
}

readers! {
    {
        fn menu(&self) -> Reply<&Menu> => Ok(self.menu), self.canvas.scene().menu().script();
        fn party(&self) -> Reply<&resonance_events::party::Party> => match self.service {
            Some(ServiceView::Shop(_, p) | ServiceView::Crafting(_, p)) => Ok(p),
            _ => self.live_party(),
        }, self.canvas.scene().party().script();
        fn data(&self) -> Reply<&MenuData> => {
            self.party()?;
            self.text_data()
        }, self.canvas.scene().data().script();
        fn service_view(&self) -> Reply<ServiceView<'_>> => self.service_view(),
            self.canvas.scene().service().ok_or_else(|| "no active field service".into());
        fn roster(&self, service:Service) -> Reply<Roster<'_>> => {
            self.check_roster(service)?;
            Ok(self.menu.roster_for(self.combat))
        }, self.canvas.scene().roster(Some(service)).script();
        fn font(&self) -> Option<&resonance_content::font::BitmapFont> =>
            self.catalog.font.as_deref(), self.canvas.font();
        fn art(&self) -> Option<&resonance_content::menu::MenuArt> =>
            self.library()?.document("ui/menu.jsonc").ok(), self.canvas.art();
        fn projection(&self) -> Projection<'_> =>
            self.service.and_then(ServiceView::vendor_equipment)
                .or_else(|| self.menu.equipment_roster(self.combat).ok())
                .map(Roster::stats).unwrap_or_default(),
            self.canvas.scene().equipment(false).map(Roster::stats).unwrap_or_default();
        fn battle_items(&self) -> Option<&[crate::menu::items::ItemRow]> =>
            match &self.menu.scripts.battle.as_ref()?.view {
                crate::battle::command::View::Inventory(list, _) => Some(list),
                _ => None,
            },
            match self.canvas.scene() {
                MenuScene::Battle(BattlePage::Items(rows, _)) => Some(rows),
                _ => None,
            };
        fn cache(&mut self) -> &mut QueryCache => &mut self.cache, &mut self.cache;
        fn charge_read(&mut self) -> Reply<()> => Ok(()), self.charge();
        fn context(&self) -> ui::ContextValues =>
            self.context_values(), self.context.map(|c| c.values).unwrap_or_default();
        fn access(&self) -> Option<Page> => self.access, self.context.and_then(|c| c.access);
        fn library(&self) -> Option<&Library> => self.catalog.library.as_ref(),
            self.canvas.library().or(self.assets.session).or(self.assets.menus);
        fn session(&self) -> Reply<&SessionData> =>
            Ok(&self.read_resources()?.session), Ok(&self.canvas.scene().resources().script()?.session);
        fn text_data(&self) -> Reply<&MenuData> =>
            Ok(&self.read_resources()?.session.rules), self.data();
        fn menu_and_cache(&mut self) -> Reply<(&Menu, &mut QueryCache)> =>
            Ok((self.menu, &mut self.cache)), Ok((self.canvas.scene().menu().script()?, &mut self.cache));
        fn tech(&mut self) -> Reply<(Roster<'_>, &mut tech::Cache)> => {
            self.check_roster(Service::Tech)?;
            Ok((self.menu.roster_for(self.combat), &mut self.cache.tech))
        }, Ok((self.canvas.scene().roster(Some(Service::Tech)).script()?, &mut self.cache.tech));
        fn equipment(&mut self, require_access: bool)
            -> Reply<(Roster<'_>, &mut equip::Cache)> => {
            if let Some(page) = self.service.and_then(ServiceView::vendor_equipment) {
                return Ok((page, &mut self.cache.equipment));
            }
            if require_access {
                self.require_service(Service::Equip)?;
            } else {
                self.live_party()?;
            }
            let page = self.menu.equipment_roster(self.combat)?;
            Ok((page, &mut self.cache.equipment))
        }, Ok((self.canvas.scene().equipment(require_access).script()?, &mut self.cache.equipment));
        fn service(&self, service: Service) -> Reply<&Menu> => {
            self.require_service(service)?;
            Ok(self.menu)
        }, {
            let menu = self.menu()?;
            reject!(!menu.has_party() || !menu.supports_service(service, None),
                "unavailable menu service");
            Ok(menu)
        };
        fn link(&self, root: bool, index: i32, texts: &mut TextStore) -> Reply => {
            let main = Page::Main.screen();
            let parent = if root { main } else { self.key.as_str() };
            let link = catalog::Link::find(self.catalog.links(parent), index)?;
            link.info(self.menu.link_enabled(link, parent == main), texts)
        }, self.context.ok_or("no menu entries")?.link(root, index, texts);
    }

    // A plain child may share its parent's presentation, never its private reads.
    fn page(&self, page: Page) -> Reply<&Menu> {
        let menu = self.menu()?;
        (self.access() == Some(page) && menu.page() == page)
            .then_some(menu)
            .ok_or_else(|| "page unavailable".into())
    }
    fn cached(&mut self, page: Page) -> Reply<(&Menu, &mut QueryCache)> {
        self.page(page)?;
        self.menu_and_cache()
    }
    fn cached_service(&mut self, service: Service) -> Reply<(&Menu, &mut QueryCache)> {
        self.service(service)?;
        self.menu_and_cache()
    }
}

impl<'a> ServiceView<'a> {
    /// Vendors borrow the field party without an equipment draft or a menu cursor.
    pub fn vendor_equipment(self) -> Option<Roster<'a>> {
        let (party, resources, unlocked) = match self {
            ServiceView::Shop(s, p) => (p, &s.resources, s.scaling_unlocked),
            ServiceView::Crafting(c, p) => (p, &c.resources, c.scaling_unlocked),
            ServiceView::Casino(_) => return None,
        };
        Some(Roster::formation(party, &resources.session, unlocked))
    }
}

impl Menu {
    fn equipment_roster<'a>(&'a self, combat: Option<techniques::Combat<'a>>) -> Reply<Roster<'a>> {
        self.resources.as_ref().ok_or("missing equipment data")?;
        reject!(!self.has_party(), "missing equipment party");
        Ok(self.roster_for(combat))
    }
}

impl Host<'_> {
    fn check_roster(&self, service: Service) -> Reply<()> {
        self.require_service(service)?;
        let party = self.menu.party();
        match service {
            Service::Strategy
                if !(1..=8).contains(&party.formation.len())
                    || party.formation.iter().any(|id| party.member(id).is_none()) =>
            {
                Err("invalid Strategy formation".into())
            }
            Service::Unison if self.menu.in_battle() && self.combat.is_none() => {
                Err("missing battle Unison context".into())
            }
            Service::Tech if self.menu.in_battle() != self.combat.is_some() => {
                Err("missing battle Tech context".into())
            }
            _ => Ok(()),
        }
    }

    fn read_resources(&self) -> Reply<&Resources> {
        self.menu
            .resources
            .as_deref()
            .ok_or_else(|| "missing menu data".into())
    }
}
