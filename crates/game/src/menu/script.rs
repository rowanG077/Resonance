//! SymphoniaScript programs drive screens on the menu's simulation clock.
//! The renderer sees the last completed display list, never a live VM.
use super::{Input, Menu, MenuAction, Mode, Page, ServiceCue};
use crate::field::FieldInput;
use anyhow::{Context, ensure};
use resonance_content::{
    library::Library,
    menu_screen::{Access as Service, Key},
};
use resonance_events::ScriptResult;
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

// A rejected gameplay choice returns false. Malformed input instead ends
// the pass before any further writes or drawing, with a specific diagnostic.
// The VM supplies the operation name and source location.
macro_rules! reject {
    ($condition:expr) => {
        if $condition {
            return $crate::menu::script::scalar(false);
        }
    };
    ($condition:expr, $message:expr) => {
        if $condition {
            return Err($message.into());
        }
    };
}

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
// An optional host binding such as |menu = page(Page::Items)| runs the named
// admission method first. A chained projection (service_view().shop()) checks
// each boundary in order. Only the final borrow is visible to the handler.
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
    (@invoke [packed] update $reader:ident $args:ident
        |$host:tt, $packet:tt| { $($body:tt)* }; $($decl:tt)*) => {{
        let ($host, $packet) = ($reader, $args);
        $($body)*
    }};
    (@invoke $kind:tt $mode:ident $reader:ident $args:ident
        |$host:tt $(= $($query:ident $params:tt).+)? $(, $texts:tt)?|
        { $($body:tt)* } $(-> $module:ident::$reply:ident $fields:tt)?;
        $($param:ident $(: $ty:tt $(::$part:ident)?)?),*) => {{
        let rest = &mut &$args[..];
        $(let $param = menu_calls!(@take rest $kind $($ty $(::$part)?)?);)*
        debug_assert!(rest.is_empty());
        menu_calls!(@charge $mode $reader);
        menu_calls!(@borrow $reader |sample $(, $texts)?| {
            let $host = sample $( $(.$query $params?)+ )?;
            let output = {
                // Check early replies (empty or missing rows) against the same layout.
                $(type $reply = [i32; menu_record!(@type $module::$reply $fields).slots()];)?
                $($body)*
                $(menu_record!(@write $reply $fields))?
            };
            $crate::menu::script::IntoReply::reply(output)
        })
    }};
    (@charge update $reader:ident) => {};
    (@charge read $reader:ident) => { $reader.charge_read()? };
    (@borrow $reader:ident |$sample:ident| $body:block) => {{
        let $sample = $reader;
        $body
    }};
    (@borrow $reader:ident |$sample:ident, $texts:tt| $body:block) => {
        read::with_text($reader, |$sample, $texts| $body)
    };
    ($mode:ident $api:ident;
        $($(#[$suspends:ident])?
          $module:ident :: $name:ident ($($param:ident $(: $ty:tt $(::$part:ident)?)?),*)
          $(-> $result:expr)? => $($values:ident)?
          |$host:tt $(= $($query:ident $params:tt).+)? $(, $texts:tt)?| $body:tt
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
                    |$host $(= $($query $params).+)? $(, $texts)?| $body
                    $(-> $module::$reply $fields)?;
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

// A scalar occupies the same word whether returned directly or nested.
macro_rules! scalar_slots {
    ($($ty:ty => $encode:expr),+ $(,)?) => {
        $(impl WriteSlots for $ty {
            fn write(self, dest: &mut &mut [i32]) {
                *dest.split_off_first_mut().unwrap() = ($encode)(self);
            }
            fn result(self) -> NativeResult { NativeResult::Continue(Some(($encode)(self))) }
        })+
    };
}
scalar_slots! {
    bool => i32::from, i8 => i32::from, i16 => i32::from,
    u8 => i32::from, u16 => i32::from, i32 => i32::from,
    f32 => |v: f32| v.to_bits() as i32,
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
    mut f: impl FnMut(T) -> Reply<U>,
) -> Result<[U; N], String> {
    let mut output = [U::default(); N];
    for (slot, value) in output.iter_mut().zip(input) {
        *slot = f(value)?;
    }
    Ok(output)
}

// A failed lookup must leave the pass cache empty so a later valid query
// can retry it. Entries borrow the same immutable sample until an edit.
fn cached<K: Ord, V>(
    map: &mut std::collections::BTreeMap<K, V>,
    key: K,
    load: impl FnOnce() -> Reply<V>,
) -> Reply<&V> {
    use std::collections::btree_map::Entry;
    Ok(match map.entry(key) {
        Entry::Occupied(e) => e.into_mut(),
        Entry::Vacant(e) => e.insert(load()?),
    })
}

// A missing row is always -1, even when the key is outside a battle roster.
fn index_of<T: PartialEq>(rows: &[T], key: &T) -> i32 {
    rows.iter()
        .position(|item| item == key)
        .map_or(-1, |i| i as i32)
}

fn indexed<const N: usize, T: Copy + Default>(
    f: impl FnMut(usize) -> Reply<T>,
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
    ($vis:vis $id:ident = $module:ident::$name:ident as $ty:ident { $($case:ident),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        $vis enum $ty { $($case),+ }
        impl $ty {
            $vis const ALL: [Self; [$(Self::$case),+].len()] = [$(Self::$case),+];
        }
        impl TryFrom<i32> for $ty {
            type Error = ();
            fn try_from(tag: i32) -> Result<Self, ()> {
                Self::ALL.get(tag as usize).copied().ok_or(())
            }
        }
        $vis const $id: Type = variants!(
            concat!("game::", stringify!($module), "::", stringify!($name)), $ty, $($case),+
        );
    };
}

type Reply<T = NativeResult> = Result<T, String>;
const DONE: NativeResult = NativeResult::Continue(None);

// Ordinary services produce Rust values. Only early exits, suspension,
// resources and externally dispatched operations need to name VM outcomes.
trait IntoReply {
    fn reply(self) -> Reply;
}
impl IntoReply for () {
    fn reply(self) -> Reply {
        Ok(DONE)
    }
}
impl IntoReply for Reply {
    fn reply(self) -> Reply {
        self
    }
}
impl<T: WriteSlots> IntoReply for T {
    fn reply(self) -> Reply {
        Ok(self.result())
    }
}

fn scalar(value: impl Into<i32>) -> Reply {
    Ok(NativeResult::Continue(Some(value.into())))
}

// Both embedded VMs use the same library resolution and expose their
// declarations directly from the handlers used at runtime.
macro_rules! menu_vm {
    ($host:ident |$h:ident| { ui: $ui:expr, assets: $assets:expr, texts: $texts:expr }
     $($methods:item)*) => {
        pub fn native_declarations() -> Vec<NativeDeclaration> {
            $host::AUTHORED_NATIVES.declarations().collect()
        }
        pub fn native_reference() -> String {
            symphonia_script::compiler::native_reference_with_parameters($host::AUTHORED_NATIVES.signatures())
        }

        impl VmHost for $host<'_> {
            fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
                let $h = self;
                $texts
            }
            fn load_menu_state(&self, slot: &State) -> Reply<Option<i32>> {
                let $h = self;
                Ok($ui.read(slot))
            }
            fn resolve_asset(&self, decl: &AssetDeclaration) -> Reply<AssetReference> {
                let $h = self;
                $assets.resolve(decl)
            }
            fn validate_asset(&self, value: &AssetReference, kind: &str) -> Reply<()> {
                let $h = self;
                $assets.validate(value, kind)
            }
            $($methods)*
        }
    };
}

// Each row names the expected diagnostic and supplies a typed script fixture.
// Keep setup errors separate from the failure the test is exercising.
#[cfg(test)]
macro_rules! script_faults {
    (|$case:pat_param, $why:ident| $verify:block $($message:expr => $input:expr;)+) => {{
        for ($case, $why) in [$(($input, $message)),+] {
            let check = (|| -> anyhow::Result<()> { $verify Ok(()) })();
            anyhow::Context::with_context(check, || format!("preparing case for {:?}", $why))?;
        }
    }};
}

// The fixture describes a screen and its modules by resource key. Exercise
// discovery through real paths in the same namespace as non-menu resources.
#[cfg(test)]
macro_rules! menu_pack {
    (@row screen $key:expr, $controller:expr $(,$paint:expr)?) => {
        (concat!("menus/", $key, "/screen.jsonc"), concat!(
            r#"{"module":""#, $controller, '"', $(r#","paint":""#, $paint, '"',)? '}'
        ))
    };
    (@row manifest $key:expr, $doc:expr) => {
        (concat!("menus/", $key, "/screen.jsonc"), $doc)
    };
    (@row script $module:expr, $source:expr) => {
        (concat!("scripts/", $module, ".sym"), $source)
    };
    (@row file $path:expr, $source:expr) => { ($path, $source) };
    ($($kind:ident $key:expr => $body:expr $(, $paint:expr)?;)+) => {
        [$(menu_pack!(@row $kind $key, $body $(, $paint)?)),+]
    };
}

use paint::read;
// Each shared service declares its pass cache next to the read binding.
// Both VMs install these queries first, in exactly the same order. Only
// a controller installs the additional operations that can change the game.
macro_rules! menu_hosts {
    (shared { $($module:ident $(: $cache:ident)?),+ $(,)? }
     controller { $($update:ident),+ $(,)? }
    ) => {
        $(mod $module;)+

        #[derive(Default)]
        struct QueryCache { $($($cache: $module::Cache,)?)+ }

        const fn queries<H: read::Read>() -> NativeBindings<H> {
            let api = NativeBindings::new();
            $(let api = $module::reads(api);)+
            api
        }
        const fn controller_bindings<'a>() -> NativeBindings<Host<'a>> {
            let api = queries();
            $(let api = $update::bind(api);)+
            api
        }
    };
}

menu_hosts! {
    shared {
        equip: equipment, gameplay, slots, ui, items: items, status: status, rename,
        tech: tech, unison, strategy, customize, ex_skill: ex, cooking: cooking,
        grade_shop, catalogue: catalogue, collection: collection, manual,
        world_map: world_map, synopsis, service, shop, crafting, casino
    }
    controller {
        controls, page, ui, gameplay, painting, service, navigation, slots,
        items, tech, status, ex_skill, cooking, unison, strategy, rename,
        customize, catalogue, synopsis, grade_shop, crafting, shop, casino, title, battle, equip
    }
}

pub(crate) mod battle;
#[cfg(test)]
mod battle_links_tests;
mod catalog;
pub(super) mod controls;
mod draw;
mod editor;
mod external;
mod navigation;
mod page;
pub mod paint;
mod painting;
mod runtime;
#[cfg(test)]
mod stack_tests;
mod title;
#[cfg(test)]
pub(crate) use catalog::tests::controller as test_controller;
pub use catalog::{Catalog, InstalledScreen, check};
pub use draw::*;
pub use external::External;
use gameplay::game_key;
pub(super) use runtime::Runtime;
use runtime::Tick;
pub use runtime::Visit;
pub use service::ServiceView;
pub use ui::UiState;

#[cfg(test)]
pub(super) use crate::menu_fixture::{tap as press, with_scripts as field_menu};

#[cfg(test)]
#[track_caller]
fn tap(menu: &mut Menu, button: resonance_events::input::Button) -> Option<i16> {
    let cue = menu.step(press(button));
    assert!(
        !menu.closed,
        "{button:?} returned {cue:?}: {:?}",
        menu.notice
    );
    cue
}

#[cfg(test)]
impl Menu {
    #[track_caller]
    fn expect_fault(&mut self, reason: &str) {
        let error = self
            .take_failure()
            .unwrap_or_else(|| panic!("expected menu failure containing {reason:?}"));
        assert!(
            format!("{error:#}").contains(reason),
            "expected {reason:?} in {error:#}"
        );
    }

    fn settle_for(&mut self, ticks: usize) {
        for _ in 0..ticks {
            assert_eq!(self.step(Default::default()), None);
        }
    }
}

// A root replaces the scene. Activated entries resume without a reply, and
// an explicit push suspends the caller until its result is available.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entry {
    Root(catalog::Caller),
    Push,
    Activate,
    /// A successful Main request replaces the character picker.
    Picker,
    /// The caller already validated a scene subview, a destination before a
    /// slide, or an editor on the battle command strip.
    Subview(Option<Page>),
    Pending(Page),
    Battle(Page),
}

/// The active task requests one stack transition per yield.
#[derive(Default)]
enum Transition {
    #[default]
    Stay,
    Visit(Key, Entry, Option<ScreenRequest>),
    Leave,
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
    effects: &'a mut Visit,
    before: &'a mut Option<Box<PartySnapshot>>,
    access: Option<Page>,
    cache: QueryCache,
    pass: Pass,
    root: bool,
    entering: bool,
    combat: Option<super::techniques::Combat<'a>>,
    slot_confirmation: Option<usize>,
    service: Option<ServiceView<'a>>,
    screen: &'a InstalledScreen,
    menu: &'a mut Menu,
    catalog: &'a Catalog,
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
    fn library(&self, kind: &str) -> Reply<&Library> {
        if kind == SCREEN_KIND {
            self.menus.or(self.session)
        } else {
            self.session.or(self.menus)
        }
        .ok_or_else(|| "no menu library".to_owned())
    }

    fn resolve(&self, declaration: &AssetDeclaration) -> Reply<AssetReference> {
        self.library(&declaration.kind)?
            .asset_reference(&declaration.kind, &declaration.path)
            .script()
    }

    fn validate(&self, reference: &AssetReference, kind: &str) -> Reply<()> {
        self.library(kind)?
            .validate_asset_type(kind, reference)
            .script()
    }
}

fn literal(program: &Program, index: i32) -> Reply<&str> {
    let source = program
        .authored()
        .and_then(|a| a.strings.get(index as usize));
    source
        .map(String::as_str)
        .ok_or_else(|| "invalid string operand".into())
}

impl<'a> Host<'a> {
    fn string(&self, value: &NativeValue) -> Reply<&'a str> {
        literal(
            &self.screen.program,
            value.as_scalar().map_err(|_| "invalid string operand")?,
        )
    }

    fn assets(&self) -> Assets<'_> {
        Assets {
            menus: self.catalog.library.as_ref(),
            session: self
                .menu
                .resources
                .as_ref()
                .map(|r| r.files.library().unwrap_or(&r.session.namespace)),
        }
    }

    fn navigate(&mut self, transition: Transition) -> Reply<()> {
        self.writable()?;
        reject!(
            !matches!(self.transition, Transition::Stay),
            "multiple menu transitions in one pass"
        );
        self.transition = transition;
        Ok(())
    }

    fn require_plain_screen(&self) -> Reply<()> {
        reject!(
            catalog::interface(&self.screen.program).is_some(),
            "typed screens return their result from run()"
        );
        Ok(())
    }

    fn writable(&mut self) -> Reply<&mut Self> {
        reject!(
            self.menu.busy || self.pass == Pass::Layout,
            "menu changes outside an input update"
        );
        // A task mutating gameplay before its first yield has chosen the
        // standalone lifecycle. It cannot retroactively declare a layout.
        if self.pass == Pass::Start {
            self.pass = Pass::Inline;
        }
        Ok(self)
    }

    fn service_available(&self, service: Service) -> bool {
        self.menu.has_party()
            && !(self.root && self.menu.scripts.battle.is_some())
            && self.menu.supports_service(service, self.combat)
    }

    fn require_service(&self, service: Service) -> Reply<()> {
        self.service_available(service)
            .then_some(())
            .ok_or_else(|| format!("{service:?} service unavailable on {}", self.key))
    }

    // Field scripts can edit in one pass. Battle must finish layout before
    // accepting a draft or committing its effects to the encounter.
    fn editing(&mut self) -> Reply<&mut Self> {
        if self.menu.in_battle() {
            self.updating()?;
        }
        self.writable()
    }

    fn stage_service(&mut self, service: Service) -> Reply<&mut Menu> {
        self.require_service(service)?;
        if self.menu.in_battle() {
            self.updating()?;
            reject!(
                self.effects.service.is_some(),
                "only one battle transaction per update"
            );
            self.effects.service = Some(service);
        }
        self.stage_party()
    }

    fn stage_party(&mut self) -> Reply<&mut Menu> {
        self.writable()?;
        self.cache = Default::default();
        reject!(!self.menu.has_party(), "no menu party");
        self.before.get_or_insert_with(|| {
            Box::new(PartySnapshot {
                party: self.menu.party().clone(),
                random: self.menu.progress().map(|p| p.gameplay_random),
                changed: self.menu.party_changed,
            })
        });
        Ok(self.menu)
    }
}

impl Menu {
    /// A controller owns the draft during the update. A painter borrows it
    /// from the battle, so check the session and encounter independently.
    pub fn supports_service(
        &self,
        service: Service,
        combat: Option<super::techniques::Combat<'_>>,
    ) -> bool {
        if self.resources.is_none() {
            return false;
        }
        if let Some(commands) = &self.scripts.battle {
            let Some(super::techniques::Combat { battle, actors, .. }) = combat else {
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
}

menu_vm! { Host |h| { ui: h.frame.ui, assets: h.assets(), texts: Some(&mut h.texts) }
    const AUTHORED_NATIVES: NativeBindings<Self> = controller_bindings();

    fn call_screen(&mut self, screen: &AssetReference, request: ScreenRequest) -> Reply<()> {
        let key = Key::new(&screen.key).script()?;
        self.navigate(Transition::Visit(key, Entry::Push, Some(request)))
    }

    fn store_menu_state(&mut self, slot: &State, value: i32) -> Reply<()> {
        self.store_slot(slot, value)
    }

    fn load_state(&self, name: &str) -> Reply<Option<NativeValue>> {
        let saved = self.menu.progress();
        Ok(saved.and_then(|p| p.script_state.get(name)).cloned())
    }
}
