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
use symphonia_script::vm::{
    AuthoredBindings as NativeBindings, Host as VmHost, Memory, NativeResult, NativeValue,
    RunEvent, Vm,
};
use symphonia_script::{
    Program,
    authored::{
        AssetDeclaration, AssetReference, NativeDeclaration, SCREEN_KIND, ScreenRequest, State,
        StateScope, Type,
        Type::{Bool, I32},
    },
    stdlib::TEXT,
};

// Declare parameter names and types once for both the compiler and the VM.
// As in the paint API, unannotated parameters are i32. Resource operands
// use the value handler so the VM retains their identity.
macro_rules! menu_api {
    ($($items:tt)*) => {
        pub(super) const fn bind(api: NativeBindings<Host<'_>>) -> NativeBindings<Host<'_>> {
            menu_calls!(update api; $($items)*)
        }
    };
}

// The VM validates each argument against its declared type. Bind it here in
// declaration order, so handlers never count preceding fields or enum padding.
// usize denotes a script i32 used for indexing (negative indices miss). Brackets
// borrow all the slots of one compound operand, including any resource keys.
macro_rules! menu_calls {
    (@suspends) => { false };
    (@suspends suspends) => { true };
    (@result) => { None };
    (@result $ty:expr) => { Some($ty) };
    (@add $api:ident [] $($args:expr),*) => { $api.named_function($($args),*) };
    (@add $api:ident [values] $($args:expr),*) => { $api.named_function_values($($args),*) };
    (@add $api:ident [packed] $($args:expr),*) => { $api.named_function($($args),*) };
    (@type usize) => { I32 };
    (@type Bits) => { Type::F32 };
    (@type ($ty:expr)) => { $ty };
    (@type [$ty:path; $size:expr]) => { const { array(&$ty, $size) } };
    (@type [$ty:path]) => { $ty };
    (@type) => { I32 };
    (@type $ty:expr) => { $ty };
    (@take $rest:ident $kind:tt [$ty:path]) => { $rest.split_off(..$ty.slots()).unwrap() };
    (@take $rest:ident [] Bits) => { menu_calls!(@take $rest []) };
    (@take $rest:ident [] ($ty:expr)) => { menu_calls!(@take $rest [] $ty) };
    (@take $rest:ident [] usize) => { menu_calls!(@take $rest []) as usize };
    (@take $rest:ident [] Bool) => { menu_calls!(@take $rest []) != 0 };
    (@take $rest:ident [] F32) => { f32::from_bits(menu_calls!(@take $rest []) as u32) };
    (@take $rest:ident [] $($ty:expr)?) => {{
        $(const { assert!($ty.slots() == 1) };)?
        *$rest.split_off_first().unwrap()
    }};
    (@take $rest:ident [values]) => { $rest.split_off_first().unwrap().as_scalar()? };
    (@take $rest:ident [values] $ty:expr) => {{
        const { assert!($ty.slots() == 1) };
        $rest.split_off_first().unwrap()
    }};
    // A render command whose destination is itself a flat buffer can take
    // the validated packet directly, without unpacking and rebuilding it.
    (@invoke [packed] update $reader:ident $args:ident |$host:tt, $packet:tt| { $($body:tt)* }; $($decl:tt)*) => {{
        let ($host, $packet) = ($reader, $args);
        $($body)*
    }};
    (@invoke $kind:tt $mode:ident $reader:ident $args:ident |$host:tt $(, $texts:tt)?|
        { $($body:tt)* } $(-> $module:ident::$reply:ident $fields:tt)?;
        $($param:ident $(: $ty:tt $(::$part:ident)?)?),*) => {{
        let rest = &mut &$args[..];
        $(let $param = menu_calls!(@take rest $kind $($ty $(::$part)?)?);)*
        debug_assert!(rest.is_empty());
        menu_calls!(@call $mode $reader, $host $(, $texts)?, {
            // The same layout checks early replies (empty or missing rows).
            $(type $reply = [i32; menu_record!(@type $module::$reply $fields).slots()];)?
            $($body)*
            $(menu_record!(@write $reply $fields))?
        })
    }};
    (@call update $reader:ident, $host:tt, { $($body:tt)* }) => {{
        let $host = $reader;
        $($body)*
    }};
    (@call read $reader:ident, $host:tt, { $($body:tt)* }) => {{
        $reader.charge_read()?;
        let $host = $reader;
        $($body)*
    }};
    (@call read $reader:ident, $host:tt, $texts:tt, $body:block) => {{
        $reader.charge_read()?;
        read::with_text($reader, |$host, $texts| $body)
    }};
    ($mode:ident $api:ident;
        $($(#[$suspends:ident])?
          $module:ident :: $name:ident ($($param:ident $(: $ty:tt $(::$part:ident)?)?),*)
          $(-> $result:expr)? => $($values:ident)? |$host:tt $(, $texts:tt)?| $body:tt
          $(-> $reply:ident $fields:tt)?;)*
    ) => {{
        $(
            let $api = menu_calls!(@add $api [$($values)?]
                concat!("game::", stringify!($module), "::", stringify!($name)),
                &[$(stringify!($param)),*],
                &[$(menu_calls!(@type $($ty $(::$part)?)?)),*],
                menu_calls!(@result $($result)? $(menu_record!(@type $module::$reply $fields))?),
                menu_calls!(@suspends $($suspends)?),
                |reader, args, _| menu_calls!(@invoke [$($values)?] $mode reader args
                    |$host $(, $texts)?| $body $(-> $module::$reply $fields)?;
                    $($param $(: $ty $(::$part)?)?),*)
            );
        )*
        $api
    }};
}

// Shared queries have no access to the controller's mutation API.
macro_rules! menu_reads {
    ($($items:tt)*) => {
        pub(in crate::menu::script) const fn reads<H: read::Read>(api: NativeBindings<H>) -> NativeBindings<H> {
            menu_calls!(read api; $($items)*)
        }
    };
}

// Paint and gameplay use the same fixed layouts. Every field has a
// compile-time width, including nested records and arrays.
trait WriteSlots: Sized {
    const WIDTH: usize = 1;

    fn write(self, dest: &mut &mut [i32]);

    fn result(self) -> NativeResult {
        let mut words = vec![0; Self::WIDTH];
        self.write(&mut words.as_mut_slice());
        NativeResult::Values(words)
    }
}

impl WriteSlots for i32 {
    fn result(self) -> NativeResult {
        NativeResult::Continue(Some(self))
    }

    fn write(self, dest: &mut &mut [i32]) {
        *dest.split_off_first_mut().unwrap() = self;
    }
}

macro_rules! integer_slots {
    ($($ty:ty),+) => {
        $(impl WriteSlots for $ty {
            fn write(self, dest: &mut &mut [i32]) { i32::from(self).write(dest); }
        })+
    };
}
integer_slots!(bool, u8, u16, i8, i16);

impl WriteSlots for f32 {
    fn write(self, dest: &mut &mut [i32]) {
        (self.to_bits() as i32).write(dest);
    }
}

impl<T: WriteSlots, const N: usize> WriteSlots for [T; N] {
    const WIDTH: usize = T::WIDTH * N;
    fn write(self, dest: &mut &mut [i32]) {
        for element in self {
            element.write(dest);
        }
    }
}

fn write_field<const N: usize, T: WriteSlots>(value: T, dest: &mut &mut [i32]) {
    const { assert!(N == T::WIDTH, "wrong menu result field width") }
    value.write(dest);
}

// Declare each field with the expression that supplies it. Inline replies
// write directly into the VM result. A reused or nested record gets a
// fixed-size constructor so embedding it needs no intermediate allocation.
macro_rules! menu_record {
    (@value $field:ident) => { $field };
    (@value $field:ident = $value:expr) => { $value };
    (@type $module:ident::$name:ident {
        $($field:ident $(: $ty:tt $(::$part:ident)?)? $(= $value:expr)?),+ $(,)?
    }) => {
        const { record!(concat!("game::", stringify!($module), "::", stringify!($name)),
            $($field: menu_calls!(@type $($ty $(::$part)?)?)),+) }
    };
    (@fill $words:ident {
        $($field:ident $(: $ty:tt $(::$part:ident)?)? $(= $value:expr)?),+ $(,)?
    }) => {{
        let mut tail = $words.as_mut_slice();
        $( $crate::menu::script::write_field::<{menu_calls!(@type $($ty $(::$part)?)?).slots()}, _>(
            menu_record!(@value $field $(= $value)?), &mut tail
        );)+
    }};
    (@write $name:ident $fields:tt) => {{
        let mut words = vec![0; <$name as $crate::menu::script::WriteSlots>::WIDTH];
        menu_record!(@fill words $fields);
        $crate::menu::script::values(words)
    }};
    ($vis:vis $kind:ident = $module:ident::$name:ident;
        fn $function:ident($($args:tt)*) { $($setup:tt)* } -> $fields:tt
    ) => {
        $vis const $kind: Type = menu_record!(@type $module::$name $fields);
        $vis fn $function($($args)*) -> Result<[i32; $kind.slots()], String> {
            $($setup)*
            let mut words = [0; $kind.slots()];
            menu_record!(@fill words $fields);
            Ok(words)
        }
    };
}

fn map_array<T, U: Copy + Default, const N: usize>(
    input: [T; N],
    mut f: impl FnMut(T) -> Result<U, String>,
) -> Result<[U; N], String> {
    let mut output = [U::default(); N];
    for (slot, value) in output.iter_mut().zip(input) {
        *slot = f(value)?;
    }
    Ok(output)
}

fn indexed<const N: usize, T: Copy + Default>(
    f: impl FnMut(usize) -> Result<T, String>,
) -> Result<[T; N], String> {
    map_array(std::array::from_fn(|i| i), f)
}

fn values(words: impl Into<Vec<i32>>) -> Reply {
    Ok(NativeResult::Values(words.into()))
}

const fn array(element: &'static Type, len: usize) -> Type {
    assert!(len <= u16::MAX as usize);
    Type::Array {
        element,
        len: len as u16,
    }
}

macro_rules! record {
    ($name:expr, $($field:ident $(: $ty:expr)?),+ $(,)?) => {
        Type::Record {
            name: $name,
            fields: &[$(symphonia_script::authored::NativeField {
                name: stringify!($field), ty: menu_calls!(@type $($ty)?)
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

// Preserve registration order for each VM, including shared reads.
macro_rules! menu_modules {
    ($api:ident.$method:ident; $($module:ident),*) => {{
        $(let $api = $crate::menu::script::$module::$method($api);)*
        $api
    }};
}

// Errors cross the VM boundary as strings. Convert only on failure, leaving
// the VM to attach the native name and script location.
trait ScriptResult<T> {
    fn script(self) -> Result<T, String>;
}

impl<T, E: std::fmt::Display> ScriptResult<T> for Result<T, E> {
    fn script(self) -> Result<T, String> {
        self.map_err(|error| error.to_string())
    }
}

mod battle;
#[cfg(test)]
mod battle_links_tests;
mod casino;
mod catalog;
mod catalogue;
mod collection;
pub(super) mod controls;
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
        impl Into<Arc<resonance_content::menu_data::MenuData>>,
        resonance_events::party::Party,
    ),
    scripts: Option<Arc<Catalog>>,
) -> Menu {
    let mut checkpoint = crate::field::FieldCheckpoint::fixture();
    checkpoint.progress.party = party;
    let mut menu = Menu::new(page, Some(crate::Checkpoint::Field(checkpoint)), false);
    menu.resources = Some(Arc::new(super::Resources {
        session,
        data: data.into(),
        files: Default::default(),
        scripts,
    }));
    menu
}

#[cfg(test)]
pub(super) fn press(button: resonance_events::input::Button) -> FieldInput {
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
            .script()
    }

    fn validate(&self, reference: &AssetReference, kind: &str) -> Result<(), String> {
        self.library(kind)?
            .validate_asset_type(kind, reference)
            .script()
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

impl VmHost for Host<'_> {
    fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
        Some(&mut self.texts)
    }

    const AUTHORED_NATIVES: NativeBindings<Self> = {
        let api = read::bindings();
        menu_modules!(api.bind;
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
        let key = Key::new(&screen.key).script()?;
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
