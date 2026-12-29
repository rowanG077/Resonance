//! SymphoniaScript programs drive screens on the menu's simulation clock.
//! The renderer sees the last completed display list, never a live VM.
use super::{Input, Menu, MenuAction, Mode, Page, ServiceCue};
use crate::field::FieldInput;
use anyhow::{Context, ensure};
use resonance_content::{
    library::Library,
    menu_screen::{Access as Service, Key},
};
use std::sync::Arc;
use symphonia_script::{
    Program,
    authored::{
        AssetDeclaration, AssetReference, NativeDeclaration, SCREEN_KIND, ScreenRequest, State,
        StateScope, Type,
        Type::{Bool, I32},
    },
    stdlib::TEXT,
};
use symphonia_script_vm::{
    AuthoredBindings as NativeBindings, Host as VmHost, Memory, NativeResult, NativeValue,
    RunEvent, Vm,
};

// Declare parameter names and types once for both the compiler and the VM.
// As in the paint API, unannotated parameters are i32. Resource operands
// use the value handler so the VM retains their identity.
macro_rules! menu_api {
    (@suspends) => { false };
    (@suspends suspends) => { true };
    (@type) => { I32 };
    (@type $ty:expr) => { $ty };
    (@result) => { None };
    (@result $ty:expr) => { Some($ty) };
    (@add $api:ident [] $($args:expr),*) => { $api.named_function($($args),*) };
    (@add $api:ident [values] $($args:expr),*) => { $api.named_function_values($($args),*) };
    (@register $api:ident;
        $($(#[$suspends:ident])?
          $module:ident :: $name:ident ($($param:ident $(: $ty:expr)?),*)
          $(-> $result:expr)? => $($values:ident)? |$host:tt, $args:tt| $body:expr;)*
    ) => {{
        $(
            let $api = menu_api!(@add $api [$($values)?]
                concat!("game::", stringify!($module), "::", stringify!($name)),
                &[$(stringify!($param)),*],
                &[$(menu_api!(@type $($ty)?)),*],
                menu_api!(@result $($result)?),
                menu_api!(@suspends $($suspends)?),
                |$host, $args, _| $body
            );
        )*
        $api
    }};
    (@$($bad:tt)*) => { compile_error!("invalid menu binding") };
    ($($items:tt)*) => {
        pub(super) const fn bind(api: NativeBindings<Host<'_>>) -> NativeBindings<Host<'_>> {
            menu_api!(@register api; $($items)*)
        }
    };
}

// Shared queries have no access to the controller's mutation API.
macro_rules! menu_reads {
    (@call $reader:ident, $host:tt, $body:expr) => {{ let $host = $reader; $body }};
    (@call $reader:ident, $host:tt, $body:expr, $texts:tt) => {
        read::with_text($reader, |$host, $texts| $body)
    };
    ($($module:ident :: $name:ident ($($params:tt)*) $(-> $result:expr)?
        => $($values:ident)? |$host:tt, $args:tt $(, $texts:tt)?| $body:expr;)*) => {
        pub(in crate::menu::script) const fn reads<H: read::Read>(api: NativeBindings<H>) -> NativeBindings<H> {
            menu_api! { @register api;
                $($module::$name($($params)*) $(-> $result)? => $($values)? |reader, $args| {
                    reader.charge_read()?;
                    menu_reads!(@call reader, $host, $body $(, $texts)?)
                };)*
            }
        }
    };
}

macro_rules! record {
    ($name:expr, $($field:ident $(: $ty:expr)?),+ $(,)?) => {
        Type::Record {
            name: $name,
            fields: &[$(symphonia_script::authored::NativeField {
                name: stringify!($field), ty: menu_api!(@type $($ty)?)
            }),+],
        }
    };
}

macro_rules! variants {
    ($name:expr, $ty:ident, $($case:ident),+ $(,)?) => {
        variants!($name, $($case = $ty::$case as i32),+)
    };
    ($name:expr, $($case:ident $(($($payload:expr),* $(,)?))? = $value:expr),+ $(,)?) => {
        Type::Enum {
            name: $name,
            variants: &[$(symphonia_script::authored::NativeVariant {
                name: stringify!($case), tag: $value, payload: &[$($($payload),*)?]
            }),+],
        }
    };
}

// For menu-only enums, define the Rust discriminants and script tags together.
macro_rules! menu_enum {
    ($vis:vis $id:ident, $name:literal, $ty:ident { $($case:ident),+ $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum $ty { $($case),+ }
        $vis const $id: Type = variants!($name, $ty, $($case),+);
    };
}

type Reply = Result<NativeResult, String>;
const DONE: NativeResult = NativeResult::Continue(None);

fn scalar(value: impl Into<i32>) -> Reply {
    Ok(NativeResult::Continue(Some(value.into())))
}

mod battle;
#[cfg(test)]
mod battle_links_tests;
mod casino;
mod catalog;
mod catalogue;
mod collection;
mod controls;
mod cooking;
mod crafting;
mod customize;
mod draw;
mod editor;
mod equip;
mod ex_skill;
mod external;
mod gameplay;
use gameplay::PartyRead;
mod grade_shop;
mod items;
mod manual;
mod navigation;
mod page;
pub mod paint;
mod painting;
mod read;
mod rename;
mod runtime;
mod service;
mod shop;
mod slots;
#[cfg(test)]
mod stack_tests;
mod status;
mod strategy;
mod synopsis;
mod tech;
mod title;
mod ui;
pub use ui::UiState;
mod unison;
mod world_map;
#[cfg(test)]
pub(crate) use catalog::tests::controller as test_controller;
pub use catalog::{Catalog, check};
pub use draw::*;
pub use external::{External, ExternalStep};
pub(crate) use runtime::EditorVisit;
pub(super) use runtime::Runtime;
pub use service::ServiceView;
pub use title::TitleController;

pub fn native_declarations() -> Vec<NativeDeclaration> {
    Host::AUTHORED_NATIVES.declarations().collect()
}

pub fn native_reference() -> String {
    symphonia_script_compiler::native_reference_with_parameters(Host::AUTHORED_NATIVES.signatures())
}

#[cfg(test)]
fn field_menu(
    page: Page,
    (session, data, party): (
        Arc<resonance_content::session::SessionData>,
        resonance_content::menu_data::MenuData,
        resonance_events::party::Party,
    ),
    scripts: Option<Arc<Catalog>>,
) -> Menu {
    let mut checkpoint = crate::field::FieldCheckpoint::fixture();
    checkpoint.progress.party = party;
    let mut menu = Menu::new(page, Some(crate::Checkpoint::Field(checkpoint)), false);
    menu.resources = Some(Arc::new(super::Resources {
        session,
        data: Arc::new(data),
        files: Default::default(),
        scripts,
    }));
    menu
}

#[cfg(test)]
fn press(button: resonance_events::input::Button) -> FieldInput {
    FieldInput {
        pressed_buttons: [button].into(),
        ..Default::default()
    }
}

#[cfg(test)]
#[track_caller]
fn tap(menu: &mut Menu, button: resonance_events::input::Button, cue: Option<i16>) {
    assert_eq!(menu.step(press(button)), cue, "{button:?}");
    assert!(!menu.closed, "{:?}", menu.notice);
}

/// The active task requests one stack transition per yield.
#[derive(Default)]
enum Transition {
    #[default]
    Stay,
    Push(Key, Option<ScreenRequest>),
    Open {
        key: Key,
        /// A successful Main request replaces the character picker.
        finish_picker: bool,
    },
    Leave,
    /// Enter a validated subview, preserving the caller's VM.
    Show(Key, Option<Page>),
    /// Restore the caller. A standalone scene can provide its own parent.
    Back {
        fallback: Page,
        arrival: bool,
        handoff: bool,
    },
    Enter,
    Home,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Start,
    Inline,
    Update,
    Layout,
}

#[derive(Clone)]
struct PartySnapshot {
    party: resonance_events::party::Party,
    random: Option<resonance_events::GameplayRandom>,
    changed: bool,
}

impl PartySnapshot {
    fn restore(self, menu: &mut Menu) {
        *menu.party_mut() = self.party;
        if let Some(random) = self.random {
            menu.checkpoint
                .as_mut()
                .unwrap()
                .progress_mut()
                .gameplay_random = random;
        }
        menu.party_changed = self.changed;
    }
}

struct Host<'a> {
    access: Option<Page>,
    locals: ui::Slots,
    cache: read::Cache,
    pass: Pass,
    root: bool,
    entering: bool,
    combat: Option<super::techniques::Context<'a>>,
    slot_confirmation: Option<usize>,
    service: Option<ServiceView<'a>>,
    program: &'a Program,
    menu: &'a mut Menu,
    catalog: &'a Arc<Catalog>,
    key: &'a Key,
    frame: Frame,
    panel: bool,
    scene: Option<Scene>,
    clip_depth: u8,
    glyphs: usize,
    texts: symphonia_script::stdlib::TextStore,
    cue: Option<ServiceCue>,
    input: FieldInput,
    action: Input,
    transition: Transition,
    result: i32,
}

// A standalone stock menu can run against a separate gameplay library.
// Both VMs must resolve and check each kind in the same namespace.
#[derive(Default)]
struct Assets<'a> {
    menus: Option<&'a Library>,
    session: Option<&'a Library>,
}

impl Assets<'_> {
    fn library(&self, kind: &str) -> Result<&Library, String> {
        if kind == SCREEN_KIND {
            self.menus.or(self.session)
        } else {
            self.session.or(self.menus)
        }
        .ok_or_else(|| "no menu library".to_owned())
    }

    fn resolve(&self, declaration: &AssetDeclaration) -> Result<AssetReference, String> {
        self.library(&declaration.kind)?
            .asset_reference(&declaration.kind, &declaration.path)
            .map_err(|e| e.to_string())
    }

    fn validate(&self, reference: &AssetReference, kind: &str) -> Result<(), String> {
        self.library(kind)?
            .validate_asset_type(kind, reference)
            .map_err(|e| e.to_string())
    }
}

impl<'a> Host<'a> {
    fn string(&self, v: &NativeValue) -> Result<&'a str, String> {
        self.program
            .authored()
            .and_then(|a| a.strings.get(v.as_scalar().ok()? as usize))
            .map(String::as_str)
            .ok_or_else(|| "invalid string operand".into())
    }

    fn assets(&self) -> Assets<'_> {
        Assets {
            menus: self.catalog.library.as_ref(),
            session: self
                .menu
                .resources
                .as_ref()
                .and_then(|r| r.files.library().or(r.session.namespace.as_ref())),
        }
    }

    fn navigate(&mut self, transition: Transition) -> Result<(), String> {
        self.require_writable()?;
        if !matches!(self.transition, Transition::Stay) {
            return Err("multiple menu transitions in one pass".into());
        }
        self.transition = transition;
        Ok(())
    }

    fn require_plain_screen(&self) -> Result<(), String> {
        if self
            .program
            .authored()
            .is_some_and(|module| module.screen.is_some())
        {
            return Err("typed screens return their result from run()".into());
        }
        Ok(())
    }

    fn require_writable(&mut self) -> Result<(), String> {
        if self.menu.busy || self.pass == Pass::Layout {
            return Err("menu changes outside an input update".into());
        }
        // A task mutating gameplay before its first yield has chosen the
        // standalone lifecycle. It cannot retroactively declare a layout.
        if self.pass == Pass::Start {
            self.pass = Pass::Inline;
        }
        Ok(())
    }

    fn service_available(&self, service: Service) -> bool {
        self.menu.has_party()
            && !(self.root && self.menu.scripts.battle.is_some())
            && self.menu.supports_service(service, self.combat)
    }

    fn require_service(&self, service: Service) -> Result<(), String> {
        self.service_available(service)
            .then_some(())
            .ok_or_else(|| format!("{service:?} service unavailable on {}", self.key))
    }

    // Field scripts can edit in one pass. Battle must finish layout before
    // accepting a draft or committing its effects to the encounter.
    fn require_edit(&mut self) -> Result<(), String> {
        if self.menu.in_battle() {
            self.require_update()?;
        }
        self.require_writable()
    }

    fn stage_service(&mut self, service: Service) -> Result<(), String> {
        self.require_service(service)?;
        if self.menu.in_battle() {
            self.require_update()?;
            if self.menu.scripts.edited_service.is_some() {
                return Err("only one battle transaction per update".into());
            }
            self.menu.scripts.edited_service = Some(service);
        }
        self.stage_party()
    }

    fn stage_party(&mut self) -> Result<(), String> {
        self.require_writable()?;
        self.cache = Default::default();
        if !self.menu.has_party() {
            return Err("no menu party".into());
        }
        self.menu.stage_party();
        Ok(())
    }
}

impl Menu {
    /// A controller owns the draft during the update. A painter borrows it
    /// from the battle, so check the session and encounter independently.
    pub fn supports_service(
        &self,
        service: Service,
        combat: Option<super::techniques::Context<'_>>,
    ) -> bool {
        if self.resources.is_none() {
            return false;
        }
        if let Some(commands) = &self.scripts.battle {
            let Some(super::techniques::Context::Battle { battle, actors, .. }) = combat else {
                return false;
            };
            return !actors.is_empty()
                && commands.enables(service)
                && (battle.phase() == resonance_battle::BattlePhase::Combat
                    || matches!(service, Service::Equip | Service::Strategy));
        }
        if self.in_battle() {
            // A standalone roster has no combat simulation or cast authority.
            return matches!(service, Service::Equip | Service::Strategy);
        }
        self.field_service(service)
    }

    // Unlocks depend on the session. A module may combine any of the
    // available services, including those with no link on the main screen.
    fn field_service(&self, service: Service) -> bool {
        match service {
            Service::Script | Service::System => true,
            Service::Scene => false,
            Service::ExSkills => self.has_ex_skills(),
            Service::Unison => self.has_unison(),
            Service::Synopsis => self.has_synopsis(),
            _ => self.resources.is_some() && self.checkpoint.is_some(),
        }
    }

    pub(super) fn stage_party(&mut self) {
        if self.scripts.pending_edit.is_none() {
            self.scripts.pending_edit = Some(Box::new(PartySnapshot {
                party: self.party().clone(),
                random: self
                    .checkpoint
                    .as_ref()
                    .map(|c| c.progress().gameplay_random),
                changed: self.party_changed,
            }));
        }
    }
}

macro_rules! menu_modules {
    ($api:ident; $($module:ident),*) => {{
        $(let $api = $module::bind($api);)*
        $api
    }};
}

impl VmHost for Host<'_> {
    fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
        Some(&mut self.texts)
    }

    const AUTHORED_NATIVES: NativeBindings<Self> = {
        let api = read::bindings();
        menu_modules!(api;
            controls, page, ui, gameplay, painting, service, navigation, slots,
            items, tech, status, ex_skill, cooking, unison, strategy, rename,
            customize, catalogue, synopsis, grade_shop,
            crafting, shop, casino, title, battle, equip
        )
    };

    fn load_menu_state(&self, slot: &State) -> Result<Option<i32>, String> {
        Ok(if slot.scope == StateScope::Instance {
            self.locals.read(slot)
        } else {
            self.menu.ui.read(slot)
        })
    }

    fn call_screen(
        &mut self,
        screen: &AssetReference,
        request: ScreenRequest,
    ) -> Result<(), String> {
        let key = Key::new(&screen.key).map_err(|error| error.to_string())?;
        self.navigate(Transition::Push(key, Some(request)))
    }

    fn store_menu_state(&mut self, slot: &State, value: i32) -> Result<(), String> {
        self.store_slot(slot, value)
    }

    fn load_state(&self, name: &str) -> Result<Option<NativeValue>, String> {
        Ok(self
            .menu
            .checkpoint
            .as_ref()
            .and_then(|cp| cp.progress().script_state.get(name))
            .cloned())
    }

    fn resolve_asset(&self, declaration: &AssetDeclaration) -> Result<AssetReference, String> {
        self.assets().resolve(declaration)
    }

    fn validate_asset(&self, reference: &AssetReference, kind: &str) -> Result<(), String> {
        self.assets().validate(reference, kind)
    }
}
