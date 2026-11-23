//! Both VMs borrow gameplay data and their own plain-text store for a call.
//! Drawing, rich text and mutations stay outside the reader. Cached lists last one pass
//! and are discarded before a controller changes the party.
use super::*;
use crate::menu::{Resources, stats::Projection};
use crate::menu::{equipment, techniques};
use resonance_content::{menu_data::MenuData, session::SessionData};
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

// A query has one signature in both VMs. The controller reads the live
// transaction. Replay asks a canvas for the same value and has no implicit
// access to data from its caller. Missing scene data keeps its diagnostic.
macro_rules! scene_data {
    ($target:ident) => {
        // A renderer only supplies the resources available on its canvas.
        // Each row names the read binding, canvas getter and failure policy.
        scene_data!(@sources $target self {
            menu => menu: &Menu, "no menu" => Ok(self.menu);
            party => party: &resonance_events::party::Party, "no party" => match self.service {
                Some(ServiceView::Shop(_, p) | ServiceView::Crafting(_, p)) => Ok(p),
                _ => self.live_party(),
            };
            data => data: &MenuData, "no menu data" => {
                self.party()?;
                self.text_data()
            };
            service_view => service_view: ServiceView<'_>, "no field service" => self.service_view();
            roster => tech_page: techniques::Page<'_>, "no techniques" => {
                self.require_tech()?;
                Ok(self.menu.tech_page_for(self.combat))
            };
            strategy => strategy_page: crate::menu::strategy::Page<'_>, "no strategy" => self.strategy_page();
            unison => unison_page: crate::menu::unison::Page<'_>, "no unison" => self.unison_page();
        } {
            font: Option<&resonance_content::font::BitmapFont> => self.catalog.font.as_deref();
            art: Option<&resonance_content::menu::MenuArt> =>
                self.library()?.document("ui/menu.jsonc").ok();
            projection: Projection<'_> => self.service.and_then(ServiceView::vendor_equipment)
                .or_else(|| equipment::Page::for_menu(self.menu, self.combat).ok())
                .map(|p| p.stats).unwrap_or_default();
            battle_items: Option<&[crate::menu::items::ItemRow]> =>
                match &self.menu.scripts.battle.as_ref()?.view {
                    crate::battle::command::View::Inventory(list) => Some(&list.rows),
                    _ => None,
                };
        });

        // Queries that need more than a single borrowed canvas value give
        // their implementation in the controller, then the painter.
        scene_data!(@queries $target {
            fn cache(&mut self) -> &mut QueryCache => &mut self.cache, &mut self.cache;
            fn charge_read(&mut self) -> Reply<()> => Ok(()), self.charge();
            fn context(&self) -> ui::ContextValues =>
                self.context_values(), self.context.map(|c| c.values).unwrap_or_default();
            fn access(&self) -> Option<Page> => self.access, self.context.and_then(|c| c.access);
            fn library(&self) -> Option<&Library> => self.catalog.library.as_ref(),
                self.canvas.library().or(self.assets.session).or(self.assets.menus);
            fn session(&self) -> Reply<&SessionData> =>
                Ok(&self.read_resources()?.session), self.canvas.session().script();
            fn text_data(&self) -> Reply<&MenuData> =>
                Ok(&self.read_resources()?.data), self.data();
            fn experience(&self) -> &[u32] =>
                self.session().map_or(&[], |s| s.experience.as_slice()), self.canvas.experience();
            fn menu_and_cache(&mut self) -> Reply<(&Menu, &mut QueryCache)> =>
                Ok((self.menu, &mut self.cache)), Ok((self.canvas.menu().script()?, &mut self.cache));
            fn tech(&mut self) -> Reply<(techniques::Page<'_>, &mut tech::Cache)> =>
                self.tech_page(), Ok((self.canvas.tech_page().script()?, &mut self.cache.tech));
            fn equipment(&mut self, require_access: bool) -> Reply<(equipment::Page<'_>, &mut equip::Cache)> =>
                self.equipment_page(require_access),
                Ok((self.canvas.equipment(require_access).script()?, &mut self.cache.equipment));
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
                self.catalog.link_info(parent, index, texts, |key| self.menu.link_enabled(key, parent == main))
            }, self.context.ok_or("no menu entries")?.link(root, index, texts);
        });
    };
    (@sources $role:ident $this:ident {
        $($name:ident => $getter:ident: $ty:ty, $error:literal => $live:expr;)+
    } {
        $($optional:ident: $value:ty => $fallback:expr;)+
    }) => {
        $(scene_data!(@method $role fn $name (&$this) -> Reply<$ty> =>
            $live, $this.canvas.$getter().script(); $getter -> Result<$ty> { anyhow::bail!($error) });)+
        $(scene_data!(@method $role fn $optional (&$this) -> $value =>
            $fallback, $this.canvas.$optional(); $optional -> $value { Default::default() });)+
    };
    (@queries $role:ident {
        $(fn $name:ident $args:tt -> $ret:ty => $live:expr, $replay:expr;)+
    }) => { $(scene_data!(@method $role fn $name $args -> $ret => $live, $replay;);)+ };
    (@method canvas fn $name:ident $args:tt -> $ret:ty => $live:expr, $replay:expr;
        $($getter:ident -> $ty:ty $body:block)?) => {
        $(fn $getter(&self) -> $ty $body)?
    };
    (@method access fn $name:ident $args:tt -> $ret:ty => $live:expr, $replay:expr; $($canvas:tt)*) => {
        fn $name $args -> $ret;
    };
    (@method controller fn $name:ident $args:tt -> $ret:ty => $live:expr, $replay:expr; $($canvas:tt)*) => {
        fn $name $args -> $ret { $live }
    };
    (@method painter fn $name:ident $args:tt -> $ret:ty => $live:expr, $replay:expr; $($canvas:tt)*) => {
        fn $name $args -> $ret { $replay }
    };
}

pub(super) trait Read: VmHost {
    scene_data!(access);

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
    fn read_resources(&self) -> Reply<&Resources> {
        self.menu
            .resources
            .as_deref()
            .ok_or_else(|| "missing menu data".into())
    }
    fn equipment_page(
        &mut self,
        require_access: bool,
    ) -> Reply<(equipment::Page<'_>, &mut equip::Cache)> {
        if let Some(page) = self.service.and_then(ServiceView::vendor_equipment) {
            return Ok((page, &mut self.cache.equipment));
        }
        if require_access {
            self.require_service(Service::Equip)?;
        } else {
            self.live_party()?;
        }
        let page = equipment::Page::for_menu(self.menu, self.combat).script()?;
        Ok((page, &mut self.cache.equipment))
    }
}

impl Read for Host<'_> {
    scene_data!(controller);
}
