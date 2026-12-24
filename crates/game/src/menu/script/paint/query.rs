//! Each query declares both sides of the binding. Record fields are named on
//! the Rust side too, so script field order never depends on a hand-written
//! list of registers in the renderer.
use super::{NativeBindings, NativeResult, Painter, Type};

const SOURCE: Type = variants!(
    "game::view::RichSource",
    GroupPrompt = 0,
    Manual(Type::I32, Type::I32, Type::I32) = 1,
    Synopsis(Type::I32, Type::I32) = 2
);

// Nested records and fixed arrays have the same declaration order as scalar fields.
trait Write: Sized {
    fn result(self, slots: usize) -> NativeResult {
        let mut words = Vec::with_capacity(slots);
        self.write(&mut words);
        NativeResult::Values(words)
    }

    fn write(self, words: &mut Vec<i32>);
}
impl Write for i32 {
    fn result(self, _: usize) -> NativeResult {
        NativeResult::Continue(Some(self))
    }

    fn write(self, words: &mut Vec<i32>) {
        words.push(self);
    }
}
impl Write for bool {
    fn write(self, words: &mut Vec<i32>) {
        words.push(self.into());
    }
}
impl Write for f32 {
    fn write(self, words: &mut Vec<i32>) {
        words.push(self.to_bits() as i32);
    }
}
impl<T: Write, const N: usize> Write for [T; N] {
    fn write(self, words: &mut Vec<i32>) {
        for element in self {
            element.write(words);
        }
    }
}

macro_rules! queries {
    (@param $arg:ident) => { Type::I32 };
    (@param $arg:ident : $ty:ident) => { queries!(@ty $ty) };
    (@ty Text) => { super::TEXT };
    (@ty RichText) => { super::RICH_TEXT };
    (@ty Sprite) => { super::art::SPRITE };
    (@ty I32) => { Type::I32 };
    (@ty F32) => { Type::F32 };
    (@ty Bool) => { Type::Bool };
    (@ty BattlePage) => { super::super::battle::PAGE };
    (@ty [$ty:tt; $n:literal]) => { Type::Array { element: &queries!(@ty $ty), len: $n } };
    (@ty $ty:ident) => { $ty::TYPE };
    (@rust Bool) => { bool };
    (@rust F32) => { f32 };
    (@rust I32) => { i32 };
    (@rust Text) => { i32 };
    (@rust RichText) => { i32 };
    (@rust BattlePage) => { i32 };
    (@rust [$ty:tt; $n:literal]) => { [queries!(@rust $ty); $n] };
    (@rust $ty:ident) => { $ty };
    (@arg $arg:ident) => { i32 };
    ($($name:ident($($arg:ident $(: $param:ident)?),*): $ty:ident
        $({ $($field:ident: $kind:tt),+ $(,)? })? ;)*) => {
        $($(
                #[derive(Clone, Copy, Default)]
                pub struct $ty { $(pub $field: queries!(@rust $kind)),+ }
                impl $ty {
                    const TYPE: Type = record!(concat!("game::view::", stringify!($ty)),
                        $($field: queries!(@ty $kind)),+);
                }
                impl Write for $ty {
                    fn write(self, words: &mut Vec<i32>) { $(self.$field.write(words);)+ }
                }
        )?)*

        /// Each drawing surface supplies only the resources available in its scene.
        pub trait View {
            $(fn $name(&mut self, $($arg: queries!(@arg $arg)),*) -> anyhow::Result<queries!(@rust $ty)> {
                let _ = ($($arg,)*);
                anyhow::bail!("{} is unavailable on this canvas", stringify!($name))
            })*
            fn group_prompt(&mut self) -> anyhow::Result<i32> { anyhow::bail!("no inventory") }
            fn manual_paragraph(&mut self, _: i32, _: i32, _: i32) -> anyhow::Result<i32> { anyhow::bail!("no manual") }
            fn synopsis_text(&mut self, _: i32, _: i32) -> anyhow::Result<i32> { anyhow::bail!("no synopsis") }
        }

        pub(super) const fn bindings<'a>(
            api: NativeBindings<Painter<'a>>,
        ) -> NativeBindings<Painter<'a>> {
            menu_api! { @register api;
                $(view::$name($($arg: queries!(@param $arg $(: $param)?)),*) -> queries!(@ty $ty) => |h, args| {
                    h.charge()?;
                    let &[$($arg),*] = args else { return Err("invalid view arguments".into()) };
                    h.canvas.$name($($arg),*)
                        .map(|v| v.result(queries!(@ty $ty).slots()))
                        .map_err(|error| format!("{}: {error:#}", stringify!($name)))
                };)*
                view::rich_text(source: SOURCE) -> super::RICH_TEXT => |h, args| {
                    h.charge()?;
                    let text = match *args {
                        [0, ..] => h.canvas.group_prompt(),
                        [1, chapter, topic, paragraph] => h.canvas.manual_paragraph(chapter, topic, paragraph),
                        [2, row, line, _] => h.canvas.synopsis_text(row, line),
                        _ => return Err("invalid rich text source".into()),
                    };
                    super::super::scalar(text.map_err(|error| error.to_string())?)
                };
            }
        }
    };
}

queries! {
    battle_commands(): BattleCommands {
        page: BattlePage, enabled: I32, controller: I32, escape_requested: Bool, pending: Bool, fraction: F32,
        formation_age: I32, formation_remaining: I32, formation_reversed: Bool
    };
    battle_art(): BattleArt {
        names: [Text; 6], cancel_escape: Text, player_format: Text, user: Text, target: Text,
        formation_default: Text, formation_reverse: Text,
        shadow: I32, text: I32, pending_item: I32, player_colors: [I32; 2],
        user_colors: [I32; 2], target_colors: [I32; 2], plate_colors: [I32; 4],
        shade: F32, pulse: F32, bob: F32, tilt: F32, small_bob: F32,
        strategy_rotation: F32, lift: F32, label_bob: F32, item_sway: F32, escape_rotation: F32,
        cursor_bob: F32, selector_bob: F32
    };
    battle_atlas(): BattleAtlas {
        icons: [[[I32; 4]; 5]; 6], faces: [[I32; 4]; 9], background: [I32; 4], shadow: [I32; 4],
        disabled: [I32; 4], plate: [I32; 4], cursor: [I32; 4], cursor_shadow: [I32; 4]
    };
    battle_actor(slot): BattleActor { name: Text, eligible: Bool };
    battle_item(): BattleItem { name: Text, face: I32 };
    ex_description(skill): ExDescription {
        name: Text, activation: Text, tendency: I32, description: RichText
    };
    frame(): Frame {
        tick: I32, opacity: I32, battle: Bool, inventory_layer: Bool, busy: Bool,
        background: I32, foreground: I32, opaque: Bool, left: F32, right: F32,
        panel: Bool, panel_cursor: Bool, system: Bool
    };
    fragment(text: Text, index, tags: Text): Fragment { token: I32, text: Text, count: I32 };
    palette(index): Color { r: F32, g: F32, b: F32, a: F32 };
    sprite_size(kind: Sprite, id): SpriteSize {
        width: I32, height: I32, display_width: I32, display_height: I32
    };
    scene_actor(formation): SceneActor { present: Bool, x: I32, y: I32, tick: I32, period: I32 };
    item_text(item_id): ItemText { caption: Text, description: RichText, details: RichText, trailing_blank: Bool };
    popup_message(width): Text;
    title_slot(slot): TitleSlot {
        count: I32, row: I32, top: F32, images: [I32; 2], sizes: [[F32; 2]; 2]
    };
}
