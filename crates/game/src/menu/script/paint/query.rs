//! Each query declares both sides of the binding. Record fields are named on
//! the Rust side too, so script field order never depends on a hand-written
//! list of registers in the renderer.
use super::super::{WriteSlots, write_field};
use super::{MenuScene, NativeBindings, Painter, ScriptResult, TextStore, Type};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    menu_data::{MenuSpan, MenuText},
    menu_screen::Access as Service,
};

const SOURCE: Type = variants!(
    "game::view::RichSource",
    GroupPrompt = 0,
    Manual(Type::I32, Type::I32, Type::I32) = 1,
    Synopsis(Type::I32, Type::I32) = 2
);

/// The script names the source. The scene resolves it against the same
/// learned topics and journal rows as the controller.
pub enum RichText {
    GroupPrompt,
    Manual(usize, usize, usize),
    Synopsis(usize, usize),
}

impl RichText {
    fn resolve(self, scene: MenuScene<'_>) -> Result<&MenuText> {
        match self {
            Self::GroupPrompt => scene.data()?.item_group_prompt(),
            Self::Manual(chapter, topic, paragraph) => {
                let (_, mut topics) = scene
                    .menu()?
                    .learned_chapters()
                    .nth(chapter)
                    .context("unknown manual chapter")?;
                topics
                    .nth(topic)
                    .context("unknown manual topic")?
                    .paragraphs
                    .get(paragraph)
                    .context("unknown manual paragraph")
            }
            Self::Synopsis(row, line) => {
                let (entry, record) = scene.menu()?.synopsis_entry_at(row)?;
                Ok(entry
                    .lines(record.value)
                    .get(line)
                    .context("unknown synopsis line")?
                    .text())
            }
        }
    }
}

/// The two handle spaces share the VM text budget. Rich runs borrow the
/// original spans from the scene for this paint pass, including controller icons.
pub struct Text<'b> {
    pub owner: MenuScene<'b>,
    pub strings: TextStore,
    pub rich: Vec<&'b MenuText>,
}

impl<'b> Text<'b> {
    pub fn new(owner: MenuScene<'b>) -> Self {
        Self {
            owner,
            strings: TextStore::default(),
            rich: Vec::new(),
        }
    }

    pub fn text(&self, index: i32) -> Result<&str> {
        self.strings.text(index).runtime()
    }
    pub fn string(&mut self, text: impl Into<String>) -> Result<i32> {
        self.strings.insert(text).runtime()
    }
    pub fn rich(&mut self, text: &'b MenuText) -> Result<i32> {
        let bytes: usize = text
            .lines
            .iter()
            .flatten()
            .map(|span| match span {
                MenuSpan::Text { text, .. } => text.len().max(1),
                MenuSpan::Button { .. } => 1,
            })
            .sum();
        self.strings.account(bytes + text.lines.len()).runtime()?;
        let handle = !(self.rich.len() as i32);
        self.rich.push(text);
        Ok(handle)
    }
    pub fn fragment(&mut self, label: i32, index: i32, tags: i32) -> Result<Fragment> {
        // The initial run has no tag. The script supplies the vocabulary
        // for subsequent {tag} runs in the order it wants to index them.
        let mut parts = self.text(label)?.split('{');
        let mut runs = std::iter::once(("", parts.next().unwrap_or_default()))
            .chain(parts.filter_map(|part| part.split_once('}')));
        let (tag, text) = runs
            .nth(index.try_into()?)
            .context("missing text fragment")?;
        let token = self
            .text(tags)?
            .split_whitespace()
            .position(|name| name == tag);
        Ok(Fragment {
            count: index + 1 + runs.count() as i32,
            token: token.map_or(-1, |n| n as i32),
            text: self.string(text.to_owned())?,
        })
    }
    pub fn item_text(&mut self, id: i32) -> Result<ItemText> {
        let data = self.owner.data()?;
        let id = id.try_into()?;
        let item = data.item_ui(id).context("unknown item UI handle")?;
        let text = data.item_ui_text(id)?;
        let caption = data
            .items_text()?
            .item_categories
            .get(item.category.index())
            .context("unknown item category caption")?;
        Ok(ItemText {
            caption: self.string(caption)?,
            description: self.rich(&text.description)?,
            details: self.rich(&text.details)?,
            trailing_blank: text.description.lines.last().is_some_and(|line| {
                line.iter().all(
                    |span| matches!(span, MenuSpan::Text { text, .. } if text.trim().is_empty()),
                )
            }),
        })
    }
    pub fn ex_description(&mut self, skill: i32) -> Result<ExDescription> {
        use resonance_content::menu_data::ExTendency;
        let menu = self.owner.menu()?;
        ensure!(
            menu.supports_service(Service::ExSkills, None),
            "EX Skills unavailable"
        );
        let data = self.owner.data()?;
        let id = menu
            .ex_skill_key(skill)
            .context("invalid EX skill handle")?;
        let captions = data.ex_skill_text()?;
        let text = captions
            .skills
            .get(id)
            .context("EX skill caption was not prepared")?;
        let skill = data.ex_skills.skills.get(id).context("invalid EX skill")?;
        text.description.validate()?;
        let activation = captions
            .activation_labels
            .get(&skill.activation)
            .context("EX activation label was not prepared")?;
        Ok(ExDescription {
            name: self.string(&text.name)?,
            activation: self.string(activation)?,
            tendency: match skill.tendency {
                None => 0,
                Some(ExTendency::Technical) => 1,
                Some(ExTendency::Strike) => 2,
            },
            description: self.rich(&text.description)?,
        })
    }
    pub fn rich_text(&mut self, source: RichText) -> Result<i32> {
        self.rich(source.resolve(self.owner)?)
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
                impl WriteSlots for $ty {
                    const WIDTH: usize = Self::TYPE.slots();
                    fn write(self, dest: &mut &mut [i32]) {
                        $(write_field::<{ queries!(@ty $kind).slots() }, _>(self.$field, dest);)+
                    }
                }
        )?)*

        /// Each drawing surface supplies only the resources available in its scene.
        pub trait View {
            $(fn $name(&mut self, $($arg: queries!(@arg $arg)),*) -> anyhow::Result<queries!(@rust $ty)> {
                let _ = ($($arg,)*);
                anyhow::bail!("{} is unavailable on this canvas", stringify!($name))
            })*
            fn rich_text(&mut self, source: RichText) -> anyhow::Result<i32> {
                anyhow::bail!(match source {
                    RichText::GroupPrompt => "no inventory",
                    RichText::Manual(..) => "no manual",
                    RichText::Synopsis(..) => "no synopsis",
                })
            }
        }

        pub(super) const fn bindings<'a>(
            api: NativeBindings<Painter<'a>>,
        ) -> NativeBindings<Painter<'a>> {
            menu_calls! { update api;
                $(view::$name($($arg: (queries!(@param $arg $(: $param)?))),*) -> queries!(@ty $ty) => |h| {
                    h.charge()?;
                    h.canvas.$name($($arg),*)
                        .map(WriteSlots::result)
                        .map_err(|error| format!("{}: {error:#}", stringify!($name)))
                };)*
                view::rich_text(source: [SOURCE]) -> super::RICH_TEXT => |h| {
                    h.charge()?;
                    let source = match *source {
                        [0, ..] => RichText::GroupPrompt,
                        [1, chapter, topic, paragraph] =>
                            RichText::Manual(chapter as usize, topic as usize, paragraph as usize),
                        [2, row, line, _] => RichText::Synopsis(row as usize, line as usize),
                        _ => return Err("invalid rich text source".into()),
                    };
                    super::super::scalar(h.canvas.rich_text(source).script()?)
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
