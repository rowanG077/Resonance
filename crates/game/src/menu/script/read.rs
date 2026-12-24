//! Both VMs borrow gameplay data and their own plain-text store for a call.
//! Drawing, rich text and mutations stay outside the reader. Cached lists last one pass
//! and are discarded before a controller changes the party.
use super::*;
use crate::menu::{Resources, stats::Projection};
use crate::menu::{equipment, items::ItemRow, strategy, techniques, unison};
use resonance_content::{font::BitmapFont, menu_data::MenuData, session::SessionData};
use resonance_events::party::Party;
use symphonia_script::stdlib::TextStore;

// The text store and the immutable game sample are disjoint. Lend the
// VM's existing arena to the query so names only need to be copied once.
pub(super) fn with_text<H: Read>(
    host: &mut H,
    f: impl FnOnce(&mut H, &mut TextStore) -> Reply,
) -> Reply {
    let store = host.text_store().ok_or("no text store")?;
    let mut texts = std::mem::take(store);
    let result = f(host, &mut texts);
    *host.text_store().unwrap() = texts;
    result
}

#[derive(Default)]
pub(super) struct Cache {
    pub catalogue: catalogue::Cache,
    pub cooking: cooking::Cache,
    pub status: status::Cache,
    pub tech: tech::Cache,
    pub ex: ex_skill::Cache,
    pub collection: collection::Cache,
    pub world_map: world_map::Cache,
    pub items: items::Cache,
    pub equipment: equip::Cache,
}

pub(super) trait Read: VmHost {
    fn context(&self) -> ui::ContextValues;
    fn link(&self, root: bool, index: i32, texts: &mut TextStore) -> Reply;
    fn cache(&mut self) -> &mut Cache;
    fn font(&self) -> Option<&BitmapFont>;
    fn library(&self) -> Option<&Library>;
    fn art(&self) -> Option<&resonance_content::menu::MenuArt>;
    fn experience(&self) -> &[u32] {
        self.session().map_or(&[], |s| s.experience.as_slice())
    }
    fn text_data(&self) -> Result<&MenuData, String> {
        self.data()
    }
    fn session(&self) -> Result<&SessionData, String>;
    fn projection(&self) -> Projection<'_>;
    fn roster(&self) -> Result<techniques::Page<'_>, String>;
    fn equipment(
        &mut self,
        require_access: bool,
    ) -> Result<(equipment::Page<'_>, &mut equip::Cache), String>;
    fn charge_read(&mut self) -> Result<(), String>;
    fn menu(&self) -> Result<&Menu, String>;
    fn party(&self) -> Result<&Party, String>;
    fn data(&self) -> Result<&MenuData, String>;
    fn service_view(&self) -> Result<ServiceView<'_>, String>;
    fn tech(&mut self) -> Result<(techniques::Page<'_>, &mut tech::Cache), String>;
    fn strategy(&self) -> Result<strategy::Page<'_>, String>;
    fn unison(&self) -> Result<unison::Page<'_>, String>;
    fn battle_items(&self) -> Option<&[ItemRow]>;
    fn access(&self) -> Option<Page>;
    fn menu_and_cache(&mut self) -> Result<(&Menu, &mut Cache), String>;

    // A plain child may share its parent's presentation, never its private reads.
    fn page(&self, page: Page) -> Result<&Menu, String> {
        let menu = self.menu()?;
        (self.access() == Some(page) && menu.page() == page)
            .then_some(menu)
            .ok_or_else(|| "page unavailable".into())
    }
    fn cached(&mut self, page: Page) -> Result<(&Menu, &mut Cache), String> {
        self.page(page)?;
        self.menu_and_cache()
    }
    fn cached_service(&mut self, service: Service) -> Result<(&Menu, &mut Cache), String> {
        self.service(service)?;
        self.menu_and_cache()
    }
    fn service(&self, service: Service) -> Result<&Menu, String>;
}

impl<'a> ServiceView<'a> {
    /// Vendors borrow the field party without an equipment draft or a menu cursor.
    pub fn vendor_equipment(self) -> Option<equipment::Page<'a>> {
        let (party, resources, unlocked) = match self {
            ServiceView::Shop(s, p) => (p, &s.resources, s.scaling_unlocked),
            ServiceView::Crafting(c, p) => (p, &c.resources, c.scaling_unlocked),
            ServiceView::Casino(_) => return None,
        };
        Some(equipment::Page {
            party,
            session: &resources.session,
            data: &resources.data,
            character: 0,
            stats: Projection::new(unlocked, &party.battles.kills),
            battle: None,
        })
    }
}

impl Host<'_> {
    fn read_resources(&self) -> Result<&Resources, String> {
        self.menu
            .resources
            .as_deref()
            .ok_or_else(|| "missing menu data".into())
    }
}

impl Read for Host<'_> {
    fn link(&self, root: bool, index: i32, texts: &mut TextStore) -> Reply {
        let parent = if root {
            Page::Main.screen()
        } else {
            self.key.as_str()
        };
        self.catalog.link_info(parent, index, texts, |key| {
            self.menu.link_enabled(key, parent == Page::Main.screen())
        })
    }
    fn context(&self) -> ui::ContextValues {
        self.context_values()
    }
    fn cache(&mut self) -> &mut Cache {
        &mut self.cache
    }
    fn font(&self) -> Option<&BitmapFont> {
        self.catalog.font.as_deref()
    }
    fn library(&self) -> Option<&Library> {
        self.catalog.library.as_ref()
    }
    fn art(&self) -> Option<&resonance_content::menu::MenuArt> {
        self.library()?.document("ui/menu.jsonc").ok()
    }
    fn session(&self) -> Result<&SessionData, String> {
        Ok(&self.read_resources()?.session)
    }
    fn text_data(&self) -> Result<&MenuData, String> {
        Ok(&self.read_resources()?.data)
    }
    fn projection(&self) -> Projection<'_> {
        self.service
            .and_then(ServiceView::vendor_equipment)
            .or_else(|| equipment::Page::for_menu(self.menu, self.combat).ok())
            .map(|p| p.stats)
            .unwrap_or_default()
    }
    fn roster(&self) -> Result<techniques::Page<'_>, String> {
        self.require_tech()?;
        Ok(self.menu.tech_page_for(self.combat))
    }
    fn equipment(
        &mut self,
        require_access: bool,
    ) -> Result<(equipment::Page<'_>, &mut equip::Cache), String> {
        if let Some(page) = self.service.and_then(ServiceView::vendor_equipment) {
            return Ok((page, &mut self.cache.equipment));
        }
        if require_access {
            self.require_service(Service::Equip)?;
        } else {
            self.live_party()?;
        }
        let page =
            equipment::Page::for_menu(self.menu, self.combat).map_err(|error| error.to_string())?;
        Ok((page, &mut self.cache.equipment))
    }
    fn charge_read(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn menu(&self) -> Result<&Menu, String> {
        Ok(self.menu)
    }
    fn party(&self) -> Result<&Party, String> {
        match self.service {
            Some(ServiceView::Shop(_, p) | ServiceView::Crafting(_, p)) => Ok(p),
            _ => self.live_party(),
        }
    }
    fn data(&self) -> Result<&MenuData, String> {
        self.party()?;
        self.text_data()
    }
    fn service_view(&self) -> Result<ServiceView<'_>, String> {
        self.service_view()
    }
    fn tech(&mut self) -> Result<(techniques::Page<'_>, &mut tech::Cache), String> {
        self.tech_page()
    }
    fn strategy(&self) -> Result<strategy::Page<'_>, String> {
        self.strategy_page()
    }
    fn unison(&self) -> Result<unison::Page<'_>, String> {
        self.unison_page()
    }
    fn battle_items(&self) -> Option<&[ItemRow]> {
        match &self.menu.scripts.battle.as_ref()?.view {
            crate::battle::command::View::Inventory(list) => Some(&list.rows),
            _ => None,
        }
    }
    fn access(&self) -> Option<Page> {
        self.access
    }
    fn service(&self, service: Service) -> Result<&Menu, String> {
        self.require_service(service)?;
        Ok(self.menu)
    }
    fn menu_and_cache(&mut self) -> Result<(&Menu, &mut Cache), String> {
        Ok((self.menu, &mut self.cache))
    }
}

pub(super) const fn bindings<H: Read>() -> NativeBindings<H> {
    let api = equip::reads(NativeBindings::new());
    let api = gameplay::reads(api);
    let api = slots::reads(api);
    let api = ui::reads(api);
    let api = items::reads(api);
    let api = status::reads(api);
    let api = rename::reads(api);
    let api = tech::reads(api);
    let api = super::unison::reads(api);
    let api = super::strategy::reads(api);
    let api = customize::reads(api);
    let api = ex_skill::reads(api);
    let api = cooking::reads(api);
    let api = grade_shop::reads(api);
    let api = catalogue::reads(api);
    let api = collection::reads(api);
    let api = manual::reads(api);
    let api = world_map::reads(api);
    let api = synopsis::reads(api);
    let api = service::reads(api);
    let api = shop::reads(api);
    let api = crafting::reads(api);
    casino::reads(api)
}
