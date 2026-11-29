//! Evaluate scenario conditions against the last published native frame.
use super::*;

pub(super) fn dialogue_ready(world: &World) -> bool {
    let Some(owner) = world
        .get_resource::<new_game::Session>()
        .filter(|s| s.is_field() && s.ready_for_field)
    else {
        return false;
    };
    let field = owner.field();
    let scene = &field.events.world;
    !field.menu_is_open()
        && !scene.choices.values().any(|c| c.operation.is_pending())
        && field
            .dialogue
            .iter()
            .any(|(slot, page)| dialogue_can_advance(page, scene.dialogue.get(slot)))
}

pub(super) fn dialogue_can_advance(
    page: &resonance_game::dialogue::DialoguePlayer,
    request: Option<&resonance_events::dialogue::Dialogue>,
) -> bool {
    crate::field_ui::displayed_dialogue(page, request).is_some()
        && !page.closed
        && !page.persistent
        && page.fully_revealed()
        && page.accepts_input()
        && page.voice_finished()
}

/// The menu position a timed-out wait reports, if a menu is open.
pub(super) fn menu_state(world: &World) -> String {
    let Some(menu) = current_menu(world) else {
        return String::new();
    };
    let mut state = format!("; menu: page {:?}, busy {}", menu.page(), menu.busy);
    if let Some(key) = menu.script_key() {
        state += &format!(", screen {}", key.as_str());
    }
    if let Some(frame) = menu.script_frame() {
        state += &format!(", ui {:?}", frame.snapshot());
    }
    state
}

pub(super) fn current_menu(world: &World) -> Option<&resonance_game::menu::Menu> {
    world
        .get_resource::<title::TitleMenu>()
        .map(|menu| &menu.0)
        .or_else(|| world.get_resource::<new_game::Session>()?.menu())
}

/// A custom child can suspend its parent on the same underlying native page.
/// The parent's focus should not satisfy a replay wait until it returns.
fn native_menu(world: &World) -> Option<&resonance_game::menu::Menu> {
    current_menu(world).filter(|menu| {
        menu.script_key()
            .is_some_and(|key| key.as_str() == menu.page().screen())
    })
}

/// Probe the active selector's confirmation policy without advancing the live
/// VM or dispatching a session request, sound, or save operation.
fn title_confirmation(world: &World) -> Result<Option<resonance_game::TitleAction>> {
    let mut selector = world
        .get_resource::<title::Selector>()
        .context("missing title selector")?
        .clone();
    let mut state = world.resource::<crate::Menu>().0;
    let confirm = resonance_game::MenuInput {
        reveal: true,
        accept: true,
        ..default()
    };
    Ok(selector
        .step(&mut state, confirm, confirm, confirm, default())?
        .0)
}

fn dialogue_visible(
    world: &World,
    field: Option<&resonance_game::field::FieldSession>,
    contains: &str,
) -> bool {
    let active = if let Some(battle) = world.get_resource::<crate::battle::Owner>() {
        battle
            .event()
            .map(|event| (&event.dialogue, &event.events.world))
    } else {
        field.map(|s| (&s.dialogue, &s.events.world))
    };
    active.is_some_and(|(players, world)| {
        players.iter().any(|(slot, page)| {
            crate::field_ui::displayed_dialogue(page, world.dialogue.get(slot)).is_some()
                && page.fully_revealed()
                && page.current().text().contains(contains)
        })
    })
}

pub(super) fn menu_settled(world: &World, menu: &resonance_game::menu::Menu) -> bool {
    let tick = world.resource::<Clock>().0.tick();
    if world.contains_resource::<title::TitleMenu>() {
        world
            .get_resource::<crate::field_ui::MenuOverlay>()
            .is_some_and(|art| art.menu_settled(menu, tick))
    } else {
        world
            .get_resource::<crate::field_ui::Artwork>()
            .or_else(|| crate::overworld::menu_artwork(world))
            .is_some_and(|art| art.menu_settled(menu, tick))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "resonance_battle::BattlePhase", rename_all = "snake_case")]
enum BattleStage {
    Entry,
    Combat,
    Ending,
    Results,
    Finished,
}
macro_rules! menu_pages {
    ($($page:ident),+) => {
        #[derive(Debug, Clone, Copy, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum MenuPage { $($page,)+ Save, Load }
        impl MenuPage {
            fn page(self) -> resonance_game::menu::Page {
                use resonance_game::menu::{Page, Mode};
                match self {
                    $(Self::$page => Page::$page,)+
                    Self::Save => Page::Slots(Mode::Save),
                    Self::Load => Page::Slots(Mode::Load),
                }
            }
        }
    };
}
menu_pages!(
    Main, Items, Equip, Tech, Unison, Strategy, Status, Cooking, System, Customize, Monsters,
    Figurines
);

impl Event {
    pub(crate) fn menu_value(page: MenuPage, key: &str, value: i32) -> Self {
        Self::MenuValue {
            screen: resonance_content::menu_screen::Key::new(page.page().screen())
                .expect("valid stock menu key"),
            key: key.into(),
            value,
        }
    }
}

// Keep each serialized condition alongside the observation that satisfies it.
macro_rules! events {
    (|$world:ident, $field:ident, $ready:ident, $drawn:ident, $controlled:ident|
      $($(#[$doc:meta])* $event:ident $({$($(#[$attrs:meta])* $key:ident: $ty:ty),+})?
        => $check:expr,)+) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
        pub(crate) enum Event {
            $($(#[$doc])* $event $({$($(#[$attrs])* $key: $ty,)+})?,)+
        }
        impl Event {
            pub(super) fn matches(&self, $world: &World) -> Result<bool> {
                let owner = $world.get_resource::<new_game::Session>();
                let session = owner.filter(|s| s.is_field());
                let $field = session.map(new_game::Session::field);
                let $ready = session.filter(|s| s.ready_for_field).map(new_game::Session::field);
                // A live request alone does not prove that the effect reached this frame.
                let $drawn = |key: &FieldKey| -> Result<_> {
                    if scene::phase($world)? != scene::Phase::Field {
                        return Ok(None);
                    }
                    Ok($ready.filter(|s| &s.field == key)
                        .map(|s| &s.events.world)
                        .zip($world.get_resource::<crate::field_effects::Artwork>()))
                };
                let $controlled = |allow_world: bool| -> Result<bool> {
                    Ok(!$world.contains_resource::<new_game::scene_fade::Fade>()
                        && match scene::phase($world)? {
                            scene::Phase::Field => $ready.is_some_and(|s| s.player_has_control()),
                            scene::Phase::World if allow_world => owner
                                .and_then(new_game::Session::overworld)
                                .is_some_and(|scene| scene.session.player_has_control()),
                            _ => false,
                        })
                };
                Ok(match self { $(Self::$event $({$($key,)+})? => $check,)+ })
            }
        }
    };
}

use crate::field_audit::Request;
use resonance_content::{
    battle_rules::FormationKey, field::document::Key as FieldKey, menu_screen::Key as ScreenKey,
};
events! {
    |world, field, ready, drawn, controlled|
    LoadedSceneReady => controlled(true)?,
    FieldReady => controlled(false)?,
    FieldEmote { field: FieldKey, actor: i32, emote_kind: u16 } => {
        let kind = resonance_events::emote::Kind::try_from(i32::from(*emote_kind)).ok();
        drawn(field)?.is_some_and(|(scene, art)| {
            scene.emotes.iter().any(|(&id, emote)| {
                emote.actor == *actor && Some(emote.kind) == kind
                    && art.drawn(&Request::Emote(id), scene.tick)
            })
        })
    },
    FieldBillboard { field: FieldKey, recipe: u16 } => drawn(field)?.is_some_and(|(scene, art)| {
        scene.billboards.iter().any(|(&id, effect)| {
            effect.recipe == *recipe && art.drawn(&Request::Billboard(id), scene.tick)
        })
    }),
    Field {
        field: FieldKey, #[serde(default)] free_control: bool, story: Option<i32>, max_x: Option<f32>
    } => ready.is_some_and(|s| {
        let scene = &s.events.world;
        s.field == *field
            && !world.resource::<crate::movie::Playback>().active
            && !world.contains_resource::<crate::battle::Owner>()
            && (!free_control || s.player_has_control())
            && story.is_none_or(|story| s.story_progress().ok() == Some(story))
            && max_x.is_none_or(|x| scene.actors.get(&scene.controlled_actor)
                .is_some_and(|actor| actor.position[0] <= x))
    }),
    Battle {
        encounter: FormationKey,
        #[serde(with = "BattleStage")] phase: resonance_battle::BattlePhase,
        combat_tick: Option<u32>
    } => world.get_resource::<crate::battle::Owner>()
        .and_then(|owner| owner.replay_phase())
        .is_some_and(|(actual, stage, tick)| {
            actual == encounter && combat_tick.is_none_or(|expected| tick == expected)
                && stage == *phase
        }),
    Menu { page: MenuPage } => native_menu(world).is_some_and(|menu| {
        menu.page() == page.page() && !menu.busy && !menu.main_animating()
    }),
    /// Observe completed menu transitions without restricting ordinary input.
    MenuSettled { page: MenuPage } => native_menu(world)
        .is_some_and(|menu| menu.page() == page.page() && menu_settled(world, menu)),
    /// The active scripted screen has finished drawing.
    MenuScreen { screen: ScreenKey } => current_menu(world)
        .is_some_and(|menu| menu.script_key() == Some(screen) && menu_settled(world, menu)),
    /// Match the script's command index against the prepared entry keys.
    MenuCommand { key: String, entry: ScreenKey } => native_menu(world).is_some_and(|menu| {
        menu.page() == resonance_game::menu::Page::Main && menu.settled()
            && menu.script_frame().and_then(|frame| frame.value(key))
                .and_then(|row| usize::try_from(row).ok())
                .and_then(|row| menu.main_entry_key(row)) == Some(entry)
    }),
    /// Observe a value in the last completed layout of the named screen.
    MenuValue { screen: ScreenKey, key: String, value: i32 } => current_menu(world)
        .is_some_and(|menu| {
            menu.script_key() == Some(screen) && !menu.busy
                && menu.script_frame().and_then(|frame| frame.value(key)) == Some(*value)
        }),
    MenuNotice { page: MenuPage } => native_menu(world).is_some_and(|menu| {
        menu.page() == page.page() && !menu.busy && menu.notice.is_some()
    }),
    TitleLoad => scene::phase(world)? == scene::Phase::Title
        && title_confirmation(world)? == Some(resonance_game::TitleAction::Load),
    SavePoint => field.is_some_and(|s| {
        s.player_has_control() && s.events.world.save_points.iter().any(|point| {
            point.active && crate::field_view::save_point_drawn(world, point.actor)
        })
    }),
    Dialogue { contains: String } => dialogue_visible(world, field, contains),
    Choice { slot: u8 } => field.is_some_and(|s| {
        s.events.world.choices.get(slot).is_some_and(|choice| choice.operation.is_pending())
            && s.dialogue.values().all(|page| {
                page.closed || page.fully_revealed() && page.accepts_input()
            })
    }),
    Movie { resource: u32, #[serde(default)] frame: u32 } => {
        let movie = world.resource::<crate::movie::Playback>();
        movie.active && movie.resource == Some(*resource)
            && movie.presented_frame.is_some_and(|presented| presented >= *frame)
    },
    Boot { tick: u32 } => world.resource::<crate::boot::Playback>().logos.as_ref()
        .is_some_and(|logos| logos.active() && logos.tick >= *tick),
    TitleTick { tick: u32 } => scene::phase(world)? == scene::Phase::Title
        && world.resource::<crate::Menu>().0.tick >= *tick,
    Title => scene::phase(world)? == scene::Phase::Title && title_confirmation(world)?.is_some(),
}
