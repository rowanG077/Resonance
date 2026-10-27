//! Native scenarios: wait for a game event, hold input, and capture.
#[cfg(test)]
use crate::menu_fixture as replay_party_source;
mod scene;
use super::*;
use crate::Clock;
use bevy::{app::PluginsState, time::TimeUpdateStrategy};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    thread,
};

pub(crate) fn recording_scene(world: &World) -> Result<serde_json::Value> {
    scene::diagnostic(world)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointReplay {
    pub version: u32,
    steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Step {
    Hold {
        keys: Vec<Key>,
        updates: u32,
    },
    Wait {
        until: Event,
        #[serde(default)]
        keys: Vec<Key>,
        /// Send a fresh one-update key press at this interval while waiting.
        tap_every: Option<u32>,
        max_updates: u32,
    },
    /// Acknowledge revealed, finished speech through ordinary field input.
    AdvanceDialogue {
        until: Event,
        max_updates: u32,
    },
    Capture {
        name: String,
    },
    /// Request a field transition, entering at the game's own destination
    /// point; for fields no save starts in.
    Travel {
        map: u32,
    },
}

impl Step {
    /// Shared input semantics for offline recording and the live window probe.
    fn input<'a>(&'a self, world: &World, elapsed: u32) -> Result<Option<&'a [Key]>> {
        match self {
            Self::Hold { keys, updates } => Ok((elapsed < *updates).then_some(keys.as_slice())),
            Self::Wait {
                until,
                keys,
                tap_every,
                max_updates,
            } => {
                if until.matches(world)? {
                    return Ok(None);
                }
                ensure!(
                    elapsed < *max_updates,
                    "did not reach {until:?} within {max_updates} updates; scene: {:?}{}",
                    recording_scene(world),
                    menu_state(world)
                );
                Ok(Some(
                    if tap_every.is_some_and(|period| !elapsed.is_multiple_of(period)) {
                        &[]
                    } else {
                        keys
                    },
                ))
            }
            Self::AdvanceDialogue { until, max_updates } => {
                if until.matches(world)? {
                    return Ok(None);
                }
                ensure!(
                    elapsed < *max_updates,
                    "did not reach {until:?} within {max_updates} updates; scene: {:?}",
                    recording_scene(world)
                );
                let ready = elapsed.is_multiple_of(2)
                    && scene::phase(world)? == scene::Phase::Field
                    && world
                        .get_resource::<new_game::Session>()
                        .filter(|session| session.is_field() && session.ready_for_field)
                        .is_some_and(|session| {
                            let field = session.field();
                            !field.menu_is_open()
                                && !field
                                    .events
                                    .world
                                    .choices
                                    .values()
                                    .any(|choice| choice.operation.is_pending())
                                && field.dialogue.iter().any(|(slot, page)| {
                                    dialogue_can_advance(
                                        page,
                                        field.events.world.dialogue.get(slot),
                                    )
                                })
                        });
                Ok(Some(if ready { &[Key::Interact] } else { &[] }))
            }
            Self::Capture { .. } | Self::Travel { .. } => Ok(None),
        }
    }

    pub(crate) fn wait(until: Event, max_updates: u32) -> Self {
        Self::Wait {
            until,
            keys: Vec::new(),
            tap_every: None,
            max_updates,
        }
    }
    pub(crate) fn select(until: Event, key: Key) -> Self {
        Self::Wait {
            until,
            keys: vec![key],
            tap_every: Some(2),
            max_updates: 120,
        }
    }
    pub(crate) fn capture(name: impl Into<String>) -> Self {
        Self::Capture { name: name.into() }
    }
    pub(crate) fn tap(key: Key) -> [Self; 2] {
        [
            Self::Hold {
                keys: vec![key],
                updates: 1,
            },
            Self::Hold {
                keys: Vec::new(),
                updates: 1,
            },
        ]
    }
}

fn dialogue_can_advance(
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Event {
    LoadedSceneReady,
    FieldReady,
    FieldEmote {
        field: resonance_content::field::document::Key,
        actor: i32,
        emote_kind: u16,
    },
    FieldBillboard {
        field: resonance_content::field::document::Key,
        recipe: u16,
    },
    Field {
        field: resonance_content::field::document::Key,
        #[serde(default)]
        free_control: bool,
        story: Option<i32>,
        max_x: Option<f32>,
    },
    Battle {
        encounter: resonance_content::battle_rules::FormationKey,
        phase: BattleStage,
        combat_tick: Option<u32>,
    },
    Menu {
        page: MenuPage,
    },
    /// Observe completed menu transitions without restricting ordinary input.
    MenuSettled {
        page: MenuPage,
    },
    /// The active scripted screen has finished drawing.
    MenuScreen {
        screen: resonance_content::menu_screen::Key,
    },
    /// Match the script's command index against the prepared entry keys.
    MenuCommand {
        key: String,
        entry: resonance_content::menu_screen::Key,
    },
    /// Observe a value in the last completed layout of the named screen.
    MenuValue {
        screen: resonance_content::menu_screen::Key,
        key: String,
        value: i32,
    },
    MenuNotice {
        page: MenuPage,
    },
    TitleLoad,
    SavePoint,
    Dialogue {
        contains: String,
    },
    Choice {
        slot: u8,
    },
    Movie {
        resource: u32,
        #[serde(default)]
        frame: u32,
    },
    Boot {
        tick: u32,
    },
    TitleTick {
        tick: u32,
    },
    Title,
}

/// The menu position a timed-out wait reports, if a menu is open.
fn menu_state(world: &World) -> String {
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

fn current_menu(world: &World) -> Option<&resonance_game::menu::Menu> {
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

fn menu_settled(world: &World, menu: &resonance_game::menu::Menu) -> bool {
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BattleStage {
    Entry,
    Combat,
    Ending,
    Results,
    Finished,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MenuPage {
    Main,
    Items,
    Equip,
    Tech,
    Unison,
    Strategy,
    Status,
    Cooking,
    System,
    Save,
    Load,
    Customize,
    Monsters,
    Figurines,
}
impl MenuPage {
    fn page(self) -> resonance_game::menu::Page {
        use resonance_game::menu::Page;
        match self {
            Self::Main => Page::Main,
            Self::Items => Page::Items,
            Self::Equip => Page::Equip,
            Self::Tech => Page::Tech,
            Self::Unison => Page::Unison,
            Self::Strategy => Page::Strategy,
            Self::Status => Page::Status,
            Self::Cooking => Page::Cooking,
            Self::System => Page::System,
            Self::Save => Page::Slots(resonance_game::menu::Mode::Save),
            Self::Load => Page::Slots(resonance_game::menu::Mode::Load),
            Self::Customize => Page::Customize,
            Self::Monsters => Page::Monsters,
            Self::Figurines => Page::Figurines,
        }
    }
}
impl Event {
    pub(crate) fn menu_value(page: MenuPage, key: &str, value: i32) -> Self {
        Self::MenuValue {
            screen: resonance_content::menu_screen::Key::new(page.page().screen())
                .expect("valid stock menu key"),
            key: key.into(),
            value,
        }
    }

    fn matches(&self, world: &World) -> Result<bool> {
        let session = world
            .get_resource::<new_game::Session>()
            .filter(|s| s.is_field());
        Ok(match self {
            Self::FieldReady | Self::LoadedSceneReady => {
                !world.contains_resource::<new_game::scene_fade::Fade>()
                    && match scene::phase(world)? {
                        scene::Phase::Field => session.is_some_and(|session| {
                            session.ready_for_field && session.field().player_has_control()
                        }),
                        scene::Phase::World if matches!(self, Self::LoadedSceneReady) => world
                            .get_resource::<new_game::Session>()
                            .and_then(|session| session.overworld())
                            .is_some_and(|scene| scene.session.player_has_control()),
                        _ => false,
                    }
            }
            Self::FieldEmote { field, .. } | Self::FieldBillboard { field, .. } => {
                scene::phase(world)? == scene::Phase::Field
                    && session.is_some_and(|session| {
                        session.ready_for_field
                            && session.field().field == *field
                            && world
                                .get_resource::<crate::field_effects::Artwork>()
                                .is_some_and(|art| {
                                    let field = &session.field().events.world;
                                    match self {
                                        Self::FieldEmote {
                                            actor, emote_kind, ..
                                        } => field.emotes.iter().any(|(&id, emote)| {
                                            emote.actor == *actor
                                                && Some(emote.kind)
                                                    == resonance_events::emote::Kind::try_from(
                                                        i32::from(*emote_kind),
                                                    )
                                                    .ok()
                                                && art.drawn(
                                                    &crate::field_audit::Request::Emote(id),
                                                    field.tick,
                                                )
                                        }),
                                        Self::FieldBillboard { recipe, .. } => {
                                            field.billboards.iter().any(|(&id, effect)| {
                                                effect.recipe == *recipe
                                                    && art.drawn(
                                                        &crate::field_audit::Request::Billboard(id),
                                                        field.tick,
                                                    )
                                            })
                                        }
                                        _ => unreachable!(),
                                    }
                                })
                    })
            }
            Self::Field {
                field,
                free_control,
                story,
                max_x,
            } => session.is_some_and(|session| {
                session.field().field == *field
                    && session.ready_for_field
                    && !world.resource::<crate::movie::Playback>().active
                    && !world.contains_resource::<crate::battle::Owner>()
                    && (!free_control || session.field().player_has_control())
                    && story
                        .is_none_or(|story| session.field().story_progress().ok() == Some(story))
                    && max_x.is_none_or(|x| {
                        session
                            .field()
                            .events
                            .world
                            .actors
                            .get(&session.field().events.world.controlled_actor)
                            .is_some_and(|actor| actor.position[0] <= x)
                    })
            }),
            Self::Battle {
                encounter,
                phase,
                combat_tick,
            } => world
                .get_resource::<crate::battle::Owner>()
                .and_then(|owner| owner.replay_phase())
                .is_some_and(|(actual, stage, tick)| {
                    actual == encounter
                        && combat_tick.is_none_or(|expected| tick == expected)
                        && match phase {
                            BattleStage::Entry => stage == resonance_battle::BattlePhase::Entry,
                            BattleStage::Combat => stage == resonance_battle::BattlePhase::Combat,
                            BattleStage::Ending => stage == resonance_battle::BattlePhase::Ending,
                            BattleStage::Results => stage == resonance_battle::BattlePhase::Results,
                            BattleStage::Finished => {
                                stage == resonance_battle::BattlePhase::Finished
                            }
                        }
                }),
            Self::Menu { page } => native_menu(world).is_some_and(|menu| {
                menu.page() == page.page() && !menu.busy && !menu.main_animating()
            }),
            Self::MenuSettled { page } => native_menu(world)
                .is_some_and(|menu| menu.page() == page.page() && menu_settled(world, menu)),
            Self::MenuScreen { screen } => current_menu(world)
                .is_some_and(|menu| menu.script_key() == Some(screen) && menu_settled(world, menu)),
            Self::MenuCommand { key, entry } => native_menu(world).is_some_and(|menu| {
                menu.page() == resonance_game::menu::Page::Main
                    && menu.settled()
                    && menu
                        .script_frame()
                        .and_then(|frame| frame.value(key))
                        .and_then(|row| usize::try_from(row).ok())
                        .and_then(|row| menu.main_entry_key(row))
                        == Some(entry)
            }),
            Self::MenuValue { screen, key, value } => current_menu(world).is_some_and(|menu| {
                menu.script_key() == Some(screen)
                    && !menu.busy
                    && menu.script_frame().and_then(|frame| frame.value(key)) == Some(*value)
            }),
            Self::MenuNotice { page } => native_menu(world).is_some_and(|menu| {
                menu.page() == page.page() && !menu.busy && menu.notice.is_some()
            }),
            Self::TitleLoad => {
                scene::phase(world)? == scene::Phase::Title
                    && title_confirmation(world)? == Some(resonance_game::TitleAction::Load)
            }
            Self::SavePoint => session.is_some_and(|session| {
                session.field().player_has_control()
                    && session
                        .field()
                        .events
                        .world
                        .save_points
                        .iter()
                        .any(|point| {
                            point.active && crate::field_view::save_point_drawn(world, point.actor)
                        })
            }),
            Self::Dialogue { contains } => {
                let active = if let Some(battle) = world.get_resource::<crate::battle::Owner>() {
                    battle
                        .event()
                        .map(|event| (&event.dialogue, &event.events.world))
                } else {
                    session
                        .map(|session| (&session.field().dialogue, &session.field().events.world))
                };
                active.is_some_and(|(players, world)| {
                    players.iter().any(|(slot, page)| {
                        crate::field_ui::displayed_dialogue(page, world.dialogue.get(slot))
                            .is_some()
                            && page.fully_revealed()
                            && page.current().text().contains(contains)
                    })
                })
            }
            Self::Choice { slot } => {
                session.is_some_and(|session| {
                    session
                        .field()
                        .events
                        .world
                        .choices
                        .get(slot)
                        .is_some_and(|choice| choice.operation.is_pending())
                        && session.field().dialogue.values().all(|page| {
                            page.closed || page.fully_revealed() && page.accepts_input()
                        })
                })
            }
            Self::Movie { resource, frame } => {
                let movie = world.resource::<crate::movie::Playback>();
                movie.active
                    && movie.resource == Some(*resource)
                    && movie
                        .presented_frame
                        .is_some_and(|presented| presented >= *frame)
            }
            Self::Boot { tick } => world
                .resource::<crate::boot::Playback>()
                .logos
                .as_ref()
                .is_some_and(|logos| logos.active() && logos.tick >= *tick),
            Self::TitleTick { tick } => {
                scene::phase(world)? == scene::Phase::Title
                    && world.resource::<crate::Menu>().0.tick >= *tick
            }
            Self::Title => {
                scene::phase(world)? == scene::Phase::Title && title_confirmation(world)?.is_some()
            }
        })
    }
}
impl CheckpointReplay {
    pub(crate) fn new(steps: Vec<Step>) -> Self {
        Self { version: 2, steps }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 2 && !self.steps.is_empty(),
            "invalid native replay version or empty scenario"
        );
        let mut budget = 0u32;
        let mut names = BTreeSet::new();
        for step in &self.steps {
            let (keys, updates): (&[Key], u32) = match step {
                Step::Hold { keys, updates } => (keys, *updates),
                Step::Wait {
                    keys,
                    tap_every,
                    max_updates,
                    until,
                } => {
                    ensure!(
                        tap_every.is_none_or(|period| period >= 2 && period <= *max_updates),
                        "invalid replay key repeat interval"
                    );
                    if let Event::Dialogue { contains } = until {
                        ensure!(!contains.is_empty(), "dialogue condition needs text");
                    }
                    (keys, *max_updates)
                }
                Step::AdvanceDialogue { until, max_updates } => {
                    if let Event::Dialogue { contains } = until {
                        ensure!(!contains.is_empty(), "dialogue condition needs text");
                    }
                    (&[], *max_updates)
                }
                Step::Capture { name } => {
                    ensure!(
                        !name.is_empty()
                            && name.len() <= 64
                            && name
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                            && names.insert(name),
                        "invalid or duplicate capture name"
                    );
                    continue;
                }
                Step::Travel { .. } => continue,
            };
            ensure!(
                (1..=36_000).contains(&updates)
                    && keys.len() <= 10
                    && keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)),
                "invalid replay duration or duplicate keys"
            );
            budget = budget
                .checked_add(updates)
                .context("replay duration overflow")?;
        }
        ensure!(
            // Voiced story sequences can span several battles without a
            // saveable field checkpoint. Keep each wait bounded separately.
            budget <= 180_000 && (1..=512).contains(&names.len()),
            "replay exceeds recording limits"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Walk,
    Interact,
    Skit,
    Cancel,
    Menu,
    Alternate,
    PreviousPage,
    NextPage,
    PageUp,
    PageDown,
    RotateLeft,
    RotateRight,
    Start,
    Order1,
    Order2,
    Order3,
    CancelOrders,
}
impl Key {
    fn event(self, state: bevy::input::ButtonState) -> bevy::input::keyboard::KeyboardInput {
        use bevy::input::keyboard::Key as Logical;
        let (key_code, logical_key) = match self {
            Self::Left => (KeyCode::ArrowLeft, Logical::ArrowLeft),
            Self::Right => (KeyCode::ArrowRight, Logical::ArrowRight),
            Self::Up => (KeyCode::ArrowUp, Logical::ArrowUp),
            Self::Down => (KeyCode::ArrowDown, Logical::ArrowDown),
            Self::Walk => (KeyCode::ShiftLeft, Logical::Shift),
            Self::Interact => (KeyCode::Enter, Logical::Enter),
            Self::Skit => (KeyCode::KeyZ, Logical::Character("z".into())),
            Self::Cancel => (KeyCode::Escape, Logical::Escape),
            Self::Menu => (KeyCode::Tab, Logical::Tab),
            Self::Alternate => (KeyCode::KeyX, Logical::Character("x".into())),
            Self::PreviousPage => (KeyCode::KeyQ, Logical::Character("q".into())),
            Self::NextPage => (KeyCode::KeyE, Logical::Character("e".into())),
            Self::PageUp => (KeyCode::PageUp, Logical::PageUp),
            Self::PageDown => (KeyCode::PageDown, Logical::PageDown),
            Self::RotateLeft => (KeyCode::BracketLeft, Logical::Character("[".into())),
            Self::RotateRight => (KeyCode::BracketRight, Logical::Character("]".into())),
            Self::Start => (KeyCode::Home, Logical::Home),
            Self::Order1 => (KeyCode::Digit1, Logical::Character("1".into())),
            Self::Order2 => (KeyCode::Digit2, Logical::Character("2".into())),
            Self::Order3 => (KeyCode::Digit3, Logical::Character("3".into())),
            Self::CancelOrders => (KeyCode::Digit0, Logical::Character("0".into())),
        };
        bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }
}

impl Key {
    fn button(self) -> Option<GamepadButton> {
        use GamepadButton::*;
        Some(match self {
            Self::Left => DPadLeft,
            Self::Right => DPadRight,
            Self::Up => DPadUp,
            Self::Down => DPadDown,
            Self::Interact => South,
            Self::Cancel => East,
            Self::Alternate => West,
            Self::Menu => North,
            Self::PreviousPage => LeftTrigger,
            Self::NextPage => RightTrigger,
            Self::Skit => Z,
            Self::Start => Start,
            Self::Order1 => DPadLeft,
            Self::Order2 => DPadUp,
            Self::Order3 => DPadRight,
            Self::CancelOrders => DPadDown,
            _ => return None,
        })
    }
}
fn send_input(world: &mut World, held: &[Key], keys: &[Key], pad: Option<Entity>) {
    use bevy::input::{
        ButtonState,
        gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent},
    };
    let releases = held
        .iter()
        .filter(|key| !keys.contains(key))
        .map(|key| (key, ButtonState::Released));
    let presses = keys
        .iter()
        .filter(|key| !held.contains(key))
        .map(|key| (key, ButtonState::Pressed));
    for (key, state) in releases.chain(presses) {
        if let Some(pad) = pad {
            world.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                key.button().expect("validated controller key"),
                f32::from(state == ButtonState::Pressed),
            )));
        } else {
            world.write_message(key.event(state));
        }
    }
}

/// One cursor feeds raw device events immediately before each native update.
/// Recorders service capture boundaries; live probes omit those observations.
#[derive(Resource)]
pub(crate) struct ScenarioInput {
    steps: Vec<Step>,
    index: usize,
    elapsed: u32,
    updates: u32,
    consumed: u64,
    before: Option<(u32, u64)>,
    held: Vec<Key>,
    pad: Option<Entity>,
    failed: bool,
}
impl ScenarioInput {
    /// A native consumer accepted this fixed update. Overlapping ownership
    /// during a transition still acknowledges the input only once.
    pub(crate) fn acknowledge_input(&mut self) {
        if self
            .before
            .is_some_and(|(_, serial)| serial == self.consumed)
        {
            self.consumed += 1;
        }
    }

    pub(crate) fn complete(&self) -> bool {
        self.index == self.steps.len() && !self.failed
    }

    fn settle(&mut self, world: &World) -> Result<Option<Vec<Key>>> {
        while let Some(step) = self.steps.get(self.index) {
            if matches!(step, Step::Capture { .. } | Step::Travel { .. }) {
                return Ok(None);
            }
            if let Some(keys) = step.input(world, self.elapsed)? {
                return Ok(Some(keys.to_vec()));
            }
            self.index += 1;
            self.elapsed = 0;
        }
        Ok(None)
    }

    fn capture(&self) -> Option<&str> {
        match self.steps.get(self.index) {
            Some(Step::Capture { name }) => Some(name),
            _ => None,
        }
    }

    fn travel(&self) -> Option<u32> {
        match self.steps.get(self.index) {
            Some(Step::Travel { map }) => Some(*map),
            _ => None,
        }
    }
}

#[cfg(test)]
pub(crate) fn install_scenario_input(app: &mut App, mut scenario: CheckpointReplay) -> Result<()> {
    scenario.validate()?;
    scenario
        .steps
        .retain(|step| !matches!(step, Step::Capture { .. }));
    install_cursor(app, scenario.steps, None)
}

fn install_cursor(app: &mut App, steps: Vec<Step>, pad: Option<Entity>) -> Result<()> {
    use bevy::input::{
        InputSystems,
        gamepad::{gamepad_connection_system, gamepad_event_processing_system},
        keyboard::keyboard_input_system,
    };
    // Tell the selector whether this recording drives the title or only observes it.
    let has_input = steps.iter().any(|step| match step {
        Step::Hold { keys, .. } | Step::Wait { keys, .. } => !keys.is_empty(),
        Step::AdvanceDialogue { .. } => true,
        Step::Capture { .. } | Step::Travel { .. } => false,
    });
    if has_input && let Some(mut menu) = app.world_mut().get_resource_mut::<crate::Menu>() {
        menu.0.replay = true;
        let session = menu.0;
        if let Some(mut selector) = app.world_mut().get_resource_mut::<title::Selector>() {
            selector.restart(session)?;
        }
    }
    app.insert_resource(ScenarioInput {
        steps,
        index: 0,
        elapsed: 0,
        updates: 0,
        consumed: 0,
        before: None,
        held: Vec::new(),
        pad,
        failed: false,
    })
    // The same raw messages must not be read again by the render-frame systems.
    .configure_sets(
        PreUpdate,
        InputSystems.run_if(not(resource_exists::<ScenarioInput>)),
    )
    .add_systems(FixedPreUpdate, scenario_input.before(InputSystems))
    .add_systems(
        FixedPreUpdate,
        (
            keyboard_input_system,
            gamepad_connection_system,
            gamepad_event_processing_system.after(gamepad_connection_system),
        )
            .in_set(InputSystems),
    )
    .add_systems(FixedPostUpdate, scenario_consumed);
    Ok(())
}

/// Run the ordinary input cursor on the wall clock; capture steps only mark the stream.
pub(crate) fn install_benchmark_replay(
    app: &mut App,
    spec: &CheckpointReplay,
    output: &Path,
    completed: std::sync::Arc<AtomicBool>,
) -> Result<()> {
    use std::io::{BufWriter, Write};
    spec.validate()?;
    let mut markers = BufWriter::new(fs::File::create(output.join("markers.jsonl"))?);
    fs::write(output.join("replay.json"), serde_json::to_vec_pretty(spec)?)?;
    install_cursor(app, spec.steps.clone(), None)?;
    let output = output.to_owned();
    let began = Instant::now();
    let capture_workload = std::env::var_os("RESONANCE_BENCH_CAPTURE").is_some();
    // Service the boundary immediately after its acknowledged native update.
    // Last can observe one or more later catch-up ticks in the same render.
    app.add_systems(FixedPostUpdate, (move |world: &mut World| {
        let result = (|| -> Result<()> {
            let _ = settle_cursor(world);
            ensure!(!world.resource::<ScenarioInput>().failed, "benchmark replay input failed");
            while let Some(map) = world.resource::<ScenarioInput>().travel() {
                let mut session = world.resource_mut::<crate::new_game::Session>();
                let field = session.data().namespace.as_ref().context("missing replay library")?.native_key(map)?;
                let events = session.events_mut();
                let resources = events.resources().clone();
                events.world.request_destination(resonance_events::SceneDestination::Field {
                    field, position: [-100., -100., 0.], heading: 0.,
                }, &resources).map_err(anyhow::Error::msg)?;
                world.resource_mut::<ScenarioInput>().index += 1;
                let _ = settle_cursor(world);
            }
            while let Some(name) = world.resource::<ScenarioInput>().capture().map(str::to_owned) {
                let battle = world.get_resource::<crate::battle::Owner>();
                serde_json::to_writer(&mut markers, &serde_json::json!({
                    "name":name, "elapsed_seconds":crate::performance::elapsed_seconds(world).unwrap_or_else(||began.elapsed().as_secs_f64()),
                    "boundary":"fixed_post_update",
                    "updates":world.resource::<ScenarioInput>().updates,
                    "scene":recording_scene(world)?,
                    "battle":battle.and_then(|owner| owner.replay_phase())
                        .map(|(encounter, phase, tick)| serde_json::json!({
                            "encounter":encounter, "phase":format!("{phase:?}"), "combat_tick":tick,
                        })),
                    "model_particles":battle.and_then(|owner| owner.model_particle_stats()),
                    "battle_diagnostic":battle.and_then(|owner| owner.diagnostic()),
                }))?;
                markers.write_all(b"\n")?;
                // `shot*` markers add validation images at chosen points of the workload.
                if capture_workload && (name == "measure_begin" || name.starts_with("shot")) {
                    use bevy::{camera::RenderTarget, render::view::screenshot::{Screenshot, ScreenshotCaptured}};
                    let target = &world.resource::<crate::Framebuffer>().0;
                    let screenshot = match target {
                        RenderTarget::Image(image) => Screenshot::image(image.handle.clone()),
                        _ => Screenshot::primary_window(),
                    };
                    let path = if name == "measure_begin" {
                        output.join("workload.png")
                    } else {
                        output.join(format!("{name}.png"))
                    };
                    world.spawn(screenshot).observe(move |event: On<ScreenshotCaptured>| {
                        crate::screenshot::write(&event.image, &path, None).expect("benchmark validation image");
                    });
                }
                world.resource_mut::<ScenarioInput>().index += 1;
                let _ = settle_cursor(world);
            }
            if world.resource::<ScenarioInput>().complete() {
                markers.flush()?;
                let unprepared = world.resource::<loading::Resident>().unprepared_reads.load(Ordering::Relaxed);
                let diagnostics = world.resource::<crate::diagnostics::Diagnostics>().0.entries();
                fs::write(output.join("recording.json"), serde_json::to_vec_pretty(&serde_json::json!({
                    "complete":true, "valid":unprepared == 0 && diagnostics.is_empty(),
                    "source":"wall_clock_benchmark", "captures":"markers_only",
                    "updates":world.resource::<ScenarioInput>().updates,
                    "unprepared_reads":unprepared, "diagnostics":diagnostics,
                }))?)?;
                ensure!(unprepared == 0 && diagnostics.is_empty(), "benchmark replay reported diagnostics or unprepared reads");
                completed.store(true, Ordering::Release);
                world.write_message(AppExit::Success);
            }
            Ok(())
        })();
        if let Err(error) = result {
            error!("Benchmark replay: {error:#}");
            world.write_message(AppExit::error());
        }
    }).after(scenario_consumed));
    Ok(())
}

fn settle_cursor(world: &mut World) -> Option<Vec<Key>> {
    world.resource_scope(|world, mut input: Mut<ScenarioInput>| {
        while !input.failed {
            match input.settle(world) {
                Ok(keys) => return keys,
                Err(error) => {
                    if world
                        .get_resource::<crate::diagnostics::Diagnostics>()
                        .is_some_and(|diagnostics| {
                            diagnostics.0.report("native scenario", error).is_ok()
                        })
                    {
                        input.index += 1;
                        input.elapsed = 0;
                    } else {
                        input.failed = true;
                        world.write_message(AppExit::error());
                    }
                }
            }
        }
        None
    })
}

fn scenario_input(world: &mut World) {
    let next_keys = settle_cursor(world);
    world.resource_scope(|world, mut input: Mut<ScenarioInput>| {
        let phase = match scene::phase(world) {
            Ok(phase) => phase,
            Err(error) => {
                error!("Native scenario lost its input owner: {error:#}");
                input.failed = true;
                world.write_message(AppExit::error());
                return;
            }
        };
        let before = (!input.complete() && !input.failed && input.capture().is_none())
            .then(|| (world.resource::<Clock>().0.tick(), input.consumed));
        if before.is_some() && scene::shattering(world, phase) {
            // Count visible time without changing held keys or consuming an edge.
            input.before = before;
            return;
        }
        let keys = if before.is_none() {
            Vec::new()
        } else if scene::ready(world, phase) {
            next_keys.unwrap_or_default()
        } else {
            input.before = None;
            return;
        };
        send_input(world, &input.held, &keys, input.pad);
        input.held = keys;
        input.before = before;
    });
}

pub(crate) fn scenario_consumed(world: &mut World) {
    let presentation = world.resource::<Clock>().0.tick();
    let mut input = world.resource_mut::<ScenarioInput>();
    if let Some((before_presentation, before_input)) = input.before.take() {
        input.updates += u32::from(before_presentation != presentation);
        input.elapsed += u32::from(input.consumed != before_input);
    }
}

/// Recording policy is shared with the live application's diagnostic session.
#[derive(Default)]
pub struct CheckpointRecordingOptions<'a> {
    pub resolution: crate::Resolution,
    pub save_directory: Option<&'a Path>,
    /// Explicit content layers, in the same order as the game command line.
    pub mods: &'a [PathBuf],
    pub paranoid: bool,
    /// Send raw controller events through the ordinary input system.
    pub gamepad: bool,
}

impl CheckpointRecordingOptions<'_> {
    fn app(&self, root: &Path, save: Option<&Path>, output: &Path, window: bool) -> Result<App> {
        harness::app_with_target(
            root,
            output,
            SaveOptions {
                directory: Some(
                    self.save_directory
                        .map_or_else(|| output.join("slots"), Path::to_path_buf),
                ),
                load: save.map(Path::to_path_buf),
            },
            self,
            window,
        )
    }
}

pub fn record_new_game(
    root: &Path,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    record(root, None, output, spec, options)
}

pub fn record_checkpoint(
    root: &Path,
    save: &Path,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    record(root, Some(save), output, spec, options)
}

/// Start a fixture encounter through ordinary preparation and battle ownership.
pub fn record_battle(
    root: &Path,
    save: &Path,
    output: &Path,
    setup: resonance_events::battle::Setup,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    spec.validate()?;
    let mut app = options.app(root, Some(save), output, false)?;
    let mut requested = false;
    app.add_systems(Update, move |world: &mut World| {
        if requested
            || !new_game::scene_ready(world)
            || !world.contains_resource::<crate::field_audio::Control>()
        {
            return;
        }
        if let Some(mut session) = world.get_resource_mut::<new_game::Session>()
            && session.is_field()
            && session.field().player_has_control()
        {
            let result = session.events_mut().world.request_battle(setup.clone());
            requested = true;
            if let Err(error) = result {
                error!("Battle fixture failed: {error}");
                world.write_message(AppExit::error());
            }
        }
    });
    record_app(&mut app, output, spec, options.gamepad)
}

/// Record ordinary input through the player's window loop and wall clock.
pub fn record_checkpoint_window(
    root: &Path,
    save: &Path,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
    use std::sync::Arc;
    spec.validate()?;
    ensure!(
        !options.gamepad,
        "window replay currently uses keyboard input"
    );
    let mut app = options.app(root, Some(save), output, true)?;
    install_cursor(&mut app, spec.steps.clone(), None)?;
    let output = output.to_owned();
    let started = Instant::now();
    let written = Arc::new(AtomicU32::new(0));
    let finished = Arc::new(AtomicBool::new(false));
    let completed = finished.clone();
    let mut requested = 0;
    app.add_systems(Last, move |world: &mut World| {
        let result = (|| -> Result<()> {
            ensure!(started.elapsed().as_secs() < 180, "window replay timed out");
            let cursor = world.resource::<ScenarioInput>();
            ensure!(!cursor.failed, "window replay input failed");
            if let Some(name) = cursor.capture().map(str::to_owned) {
                fs::write(
                    output.join(format!("{name}.json")),
                    serde_json::to_vec_pretty(&recording_scene(world)?)?,
                )?;
                let path = output.join(format!("{name}.png"));
                let written = written.clone();
                world.spawn(Screenshot::primary_window()).observe(
                    move |event: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                        match crate::screenshot::write(&event.image, &path, None) {
                            Ok(()) => {
                                written.fetch_add(1, Ordering::Release);
                            }
                            Err(error) => {
                                error!("Window replay screenshot: {error:#}");
                                exit.write(AppExit::error());
                            }
                        }
                    },
                );
                world.resource_mut::<ScenarioInput>().index += 1;
                requested += 1;
            } else if cursor.complete() && written.load(Ordering::Acquire) == requested {
                let unprepared = world
                    .resource::<loading::Resident>()
                    .unprepared_reads
                    .load(Ordering::Relaxed);
                let diagnostics = world
                    .resource::<crate::diagnostics::Diagnostics>()
                    .0
                    .entries();
                fs::write(
                    output.join("recording.json"),
                    serde_json::to_vec_pretty(&serde_json::json!({
                        "source": "live_window", "silent": true, "complete": true,
                        "valid": unprepared == 0 && diagnostics.is_empty(),
                        "updates": cursor.updates, "captures": requested,
                        "unprepared_reads": unprepared, "diagnostics": diagnostics,
                    }))?,
                )?;
                completed.store(true, Ordering::Release);
                world.write_message(AppExit::Success);
            }
            Ok(())
        })();
        if let Err(error) = result {
            error!("Window replay: {error:#}");
            world.write_message(AppExit::error());
        }
    });
    ensure!(
        app.run() == AppExit::Success && finished.load(Ordering::Acquire),
        "window replay did not complete"
    );
    Ok(())
}

fn record(
    root: &Path,
    save: Option<&Path>,
    output: &Path,
    spec: &CheckpointReplay,
    options: CheckpointRecordingOptions<'_>,
) -> Result<()> {
    spec.validate()?;
    if options.gamepad {
        for step in &spec.steps {
            let (Step::Hold { keys, .. } | Step::Wait { keys, .. }) = step else {
                continue;
            };
            ensure!(
                keys.iter().all(|key| key.button().is_some()),
                "scenario uses a key without a controller binding"
            );
        }
    }
    let mut app = options.app(root, save, output, false)?;
    record_app(&mut app, output, spec, options.gamepad)
}

pub(crate) fn record_app(
    app: &mut App,
    output: &Path,
    spec: &CheckpointReplay,
    gamepad: bool,
) -> Result<()> {
    run_app(app, Destination::Recording(output), spec, gamepad)
}

pub(crate) fn capture_image(mut app: App, path: &Path, spec: &CheckpointReplay) -> Result<()> {
    ensure!(
        spec.steps
            .iter()
            .filter(|step| matches!(step, Step::Capture { .. }))
            .count()
            == 1,
        "single-image scenario requires one capture"
    );
    run_app(&mut app, Destination::Image(path), spec, false)
}

#[derive(Clone, Copy)]
enum Destination<'a> {
    Recording(&'a Path),
    Image(&'a Path),
}

fn run_app(
    app: &mut App,
    output: Destination<'_>,
    spec: &CheckpointReplay,
    gamepad: bool,
) -> Result<()> {
    spec.validate()?;
    let pad = gamepad.then(|| app.world_mut().spawn(Gamepad::default()).id());
    install_cursor(app, spec.steps.clone(), pad)?;
    let began = Instant::now();
    while app.plugins_state() == PluginsState::Adding {
        ensure!(
            began.elapsed().as_secs() < 60,
            "scenario renderer setup timed out"
        );
        bevy::tasks::tick_global_task_pools_on_main_thread();
        thread::sleep(std::time::Duration::from_millis(1));
    }
    app.finish();
    app.cleanup();
    // Startup creates the live scene owners. This is the only unconditional
    // zero-time update; preparation waits pump only while genuinely unready.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::ZERO,
    ));
    app.update();
    crate::playthrough::check_exit(app)?;
    let (mixer, mut audio) = resonance_playback::Offline::new();
    record_live(app, output, spec, &mixer, &mut audio, pad)
}

/// Continue an initialized application. Loading gets real preparation, never simulated disc time.
fn record_live(
    app: &mut App,
    output: Destination<'_>,
    spec: &CheckpointReplay,
    mixer: &resonance_playback::Control,
    audio: &mut impl Iterator<Item = f32>,
    pad: Option<Entity>,
) -> Result<()> {
    spec.validate()?;
    match output {
        Destination::Recording(directory) => {
            ensure!(
                !directory.join("replay.json").exists(),
                "replay output already exists"
            );
            fs::create_dir_all(directory)?;
            fs::write(
                directory.join("replay.json"),
                serde_json::to_vec_pretty(spec)?,
            )?;
        }
        Destination::Image(path) => {
            ensure!(
                !path.exists() && !path.with_extension("json").exists(),
                "capture output already exists"
            );
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
        }
    }
    let diagnostics = app
        .world()
        .resource::<crate::diagnostics::Diagnostics>()
        .0
        .clone();
    crate::audio::validate_startup(app, true, true)?;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.init_resource::<crate::field_audio::Trace>();
    let mut timed_out = false;
    wait_ready(app, &mut timed_out)?;
    // This snapshot was taken at load publication, before the Restore entry
    // was queued. Save eligibility is gameplay state, not a loading fence.
    let initial = app
        .world()
        .get_resource::<new_game::Session>()
        .and_then(|session| session.restored_checkpoint.clone());
    diagnostics.attempt("checkpoint audio attachment", attach(app, mixer))?;
    let mut wave = match output {
        Destination::Recording(directory) => Some(hound::WavWriter::create(
            directory.join("audio.partial.wav"),
            crate::field_audio::PCM_SPEC,
        )?),
        Destination::Image(_) => None,
    };
    let failure = std::sync::Arc::new(AtomicBool::new(false));
    let written = std::sync::Arc::new(AtomicU32::new(0));
    let mut frames = 0u64;
    let mut captures = Vec::new();
    let began = Instant::now();
    loop {
        let _ = settle_cursor(app.world_mut());
        let cursor = app.world().resource::<ScenarioInput>();
        if cursor.complete() || cursor.failed {
            break;
        }
        if let Some(name) = cursor.capture().map(str::to_owned) {
            wait_ready(app, &mut timed_out)?;
            let result = crate::new_game_capture::screenshot_held(
                app,
                match output {
                    Destination::Recording(directory) => directory.join(format!("{name}.png")),
                    Destination::Image(path) => path.to_owned(),
                },
                failure.clone(),
                written.clone(),
            );
            if failure.load(Ordering::Acquire) {
                result?;
                anyhow::bail!("checkpoint capture write failed");
            }
            diagnostics.attempt("checkpoint capture", result)?;
            let updates = app.world().resource::<ScenarioInput>().updates;
            if let Some(capture) = diagnostics.attempt(
                "checkpoint observation",
                observe(app.world_mut(), &name, updates, frames),
            )? {
                captures.push(capture);
            }
            app.world_mut()
                .resource_mut::<crate::movie::Playback>()
                .release_capture();
            app.world_mut().resource_mut::<ScenarioInput>().index += 1;
            continue;
        }
        if began.elapsed().as_secs() >= 600 {
            diagnostics.report("checkpoint replay", anyhow::anyhow!("scenario timed out"))?;
            break;
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP,
        ));
        app.update();
        crate::playthrough::check_exit(app)?;
        wait_ready(app, &mut timed_out)?;
        diagnostics.attempt("checkpoint audio attachment", attach(app, mixer))?;
        let updates = app.world().resource::<ScenarioInput>().updates;
        let end = u64::from(updates)
            * u64::from(crate::field_audio::PCM_SPEC.sample_rate)
            * resonance_game::clock::UPDATE_RATE_DENOMINATOR
            / resonance_game::clock::UPDATE_RATE_NUMERATOR;
        diagnostics.attempt(
            "replay movie audio",
            app.world()
                .resource::<crate::movie::Playback>()
                .wait_for_audio(end - frames),
        )?;
        for _ in frames..end {
            for _ in 0..2 {
                let sample = diagnostics
                    .attempt(
                        "checkpoint audio",
                        (|| {
                            let sample = audio.next().context("checkpoint audio stopped")?;
                            ensure!(sample.is_finite(), "nonfinite checkpoint audio");
                            Ok(sample)
                        })(),
                    )?
                    .unwrap_or(0.);
                if let Some(wave) = &mut wave {
                    wave.write_sample((sample * 32768.).round().clamp(-32768., 32767.) as i16)?;
                }
            }
        }
        frames = end;
        if let Some(control) = app.world().get_resource::<crate::field_audio::Control>() {
            diagnostics.attempt("checkpoint audio", control.check())?;
        }
    }
    let cursor = app.world().resource::<ScenarioInput>();
    let updates = cursor.updates;
    let completed_steps = cursor.index;
    ensure!(
        !failure.load(Ordering::Acquire),
        "checkpoint capture write failed"
    );
    let expected_captures = spec
        .steps
        .iter()
        .filter(|step| matches!(step, Step::Capture { .. }))
        .count();
    diagnostics.attempt(
        "checkpoint captures",
        (|| {
            ensure!(
                written.load(Ordering::Acquire) as usize == expected_captures,
                "scenario did not write every capture"
            );
            Ok(())
        })(),
    )?;
    let unprepared = app
        .world()
        .resource::<loading::Resident>()
        .unprepared_reads
        .load(Ordering::Relaxed);
    let resolution = app.world().resource::<crate::display::Display>().0;
    let final_scene =
        diagnostics.attempt("checkpoint final scene", recording_scene(app.world()))?;
    if let (Destination::Recording(directory), Some(wave)) = (output, wave) {
        finish_recording(
            directory,
            &diagnostics,
            wave,
            unprepared,
            serde_json::json!({
                "complete":completed_steps == spec.steps.len(), "completed_steps":completed_steps,
                "updates":updates, "audio_frames":frames, "audio_device":false, "keyboard_input":pad.is_none(), "gamepad_input":pad.is_some(),
                "width":resolution.width, "height":resolution.height, "unprepared_reads":unprepared,
                "output_stage":app.world().resource::<crate::display::OutputStage>(),
                "initial":initial, "captures":captures, "final_scene":final_scene,
                "save_version":resonance_formats::save::VERSION,
                "audio_commands":app.world().resource::<crate::field_audio::Trace>().0,
            }),
        )?;
    } else if let Destination::Image(path) = output {
        if unprepared != 0 {
            diagnostics.report(
                "checkpoint unprepared reads",
                anyhow::anyhow!("checkpoint replay read an unprepared asset"),
            )?;
        }
        let sidecar = path.with_extension("json");
        let mut metadata = match fs::read(&sidecar) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
            Err(error) => return Err(error.into()),
        };
        metadata["complete"] = serde_json::json!(completed_steps == spec.steps.len());
        metadata["completed_steps"] = serde_json::json!(completed_steps);
        publish_metadata(&sidecar, &diagnostics, metadata)?;
    }
    Ok(())
}

fn shop_observation(
    shop: &resonance_game::field::shop::Shop,
    party: Option<&resonance_events::party::Party>,
) -> Result<serde_json::Value> {
    let party = party.context("observed shop has no party")?;
    Ok(serde_json::json!({
        "id":shop.id, "rows":shop.rows, "closed":shop.closed,
        "ui":shop.scripts.as_ref().and_then(|scripts| scripts.frame()).map(|frame| frame.snapshot()),
        "total":shop.total(party),
        "gald":party.gald,"spent_gald":party.spent_gald,"visited":party.travel.visited_shops,
        "items":party.items
    }))
}

/// Title submenus and field menus expose the same completed script sample.
fn menu_metadata(menu: &resonance_game::menu::Menu) -> serde_json::Value {
    serde_json::json!({
        "page":format!("{:?}", menu.page()), "screen":menu.script_key(),
        "ui":menu.script_frame().map(|frame| frame.snapshot()),
        "tick":menu.tick, "notice":menu.notice, "busy":menu.busy, "closed":menu.closed,
    })
}

fn menu_observation(world: &World, menu: &resonance_game::menu::Menu) -> Result<serde_json::Value> {
    use resonance_game::menu::{Page, Slot};
    use serde_json::{json, to_value};
    use std::collections::BTreeMap;
    let mut result = menu_metadata(menu);
    result["visually_settled"] = json!(menu_settled(world, menu));
    result["character"] = json!(menu.character);
    result["checkpoint"] = to_value(&menu.checkpoint)?;
    result["at_save_point"] = json!(menu.at_save_point);
    result["rename"] = to_value(&menu.drafts().rename)?;
    result["strategy_name"] = to_value(&menu.drafts().strategy_name)?;
    result["cooked_meal"] = to_value(&menu.drafts().cooked_meal)?;
    result["customize"] = to_value(&menu.customize.draft)?;
    if let (Some(slots), Some(frame)) = (&menu.slots, menu.script_frame()) {
        // Record only the visible page, keyed by zero-based row.
        let visible = frame.slot_page.clone().map(|row| {
            let status = match slots.get(row) {
                Slot::Empty => "empty",
                Slot::Loading(_) => "loading",
                Slot::Saved { .. } => "saved",
                Slot::Invalid(_) => "invalid",
            };
            (row.to_string(), json!(status))
        });
        result["slots"] = visible.collect();
    }
    if menu.page() == Page::Main {
        let rows = 0..menu.main_entries().len();
        let commands = rows.filter_map(|row| menu.main_entry_key(row));
        result["commands"] = to_value(commands.collect::<Vec<_>>())?;
    }
    let Some(checkpoint) = &menu.checkpoint else {
        return Ok(result);
    };
    let party = &checkpoint.progress().party;
    result["party"] = to_value(party)?;
    result["synopsis_records"] = to_value(&checkpoint.progress().event_records)?;
    result["synopsis_ids"] = to_value(menu.synopsis_records())?;
    let Some(resources) = &menu.resources else {
        return Ok(result);
    };
    let data = &resources.data;
    let arte = |handle| {
        data.arte_ui_key(handle)
            .cloned()
            .context("observed arte handle is not in the menu catalogue")
    };
    let mut names = BTreeMap::new();
    let mut flags = BTreeMap::new();
    for (index, member) in party.members.iter().enumerate() {
        names.insert(&member.character, menu.character_name(index));
        let enabled = member.techniques.difference(&member.disabled_techniques);
        flags.insert(
            &member.character,
            (&member.techniques, enabled.collect::<Vec<_>>()),
        );
    }
    result["names"] = to_value(names)?;
    result["tech_flags"] = to_value(flags)?;
    let rename_gems = party.items.iter().filter_map(|(key, count)| {
        use resonance_content::menu_data::ItemView;
        (data.items.get(key)?.view == Some(ItemView::NameEditor)).then_some(u64::from(*count))
    });
    result["rename_gems"] = json!(rename_gems.sum::<u64>());
    // Record the gameplay choices by slot. Which slot is highlighted belongs to
    // the script, and can change independently of the available choices.
    match menu.page() {
        Page::Equip => {
            use resonance_game::menu::equipment::{equipment_items_for, slot_count};
            let session = &resources.session;
            let member = menu.member_index();
            let counts = (0..slot_count(session, false))
                .map(|slot| equipment_items_for(party, session, data, member, slot, false).len());
            result["equipment_counts"] = to_value(counts.collect::<Vec<_>>())?;
        }
        Page::Tech => {
            let page = menu.tech_page();
            let mut choices = Vec::new();
            let mut available = Vec::new();
            for slot in 0..page.party_count() {
                let ids = page.technique_list(slot)?;
                choices.push(ids.into_iter().map(&arte).collect::<Result<Vec<_>>>()?);
                available.push(page.shortcut_count(slot) == 4);
            }
            result["tech_choices"] = to_value(choices)?;
            result["tech_unison_available"] = to_value(available)?;
        }
        Page::Unison => {
            let page = menu.unison_page();
            let mut choices = Vec::new();
            for slot in 0..page.party_count() {
                choices.push(page.arte_ids(slot).map(&arte).collect::<Result<Vec<_>>>()?);
            }
            result["unison_choices"] = to_value(choices)?;
        }
        Page::ExSkills => {
            result["ex_compounds"] = to_value(menu.ex_compounds())?;
            result["ex_stats"] = to_value(menu.member().stats(data))?;
        }
        Page::Strategy => result["strategy_presets"] = to_value(menu.strategy_presets()?)?,
        _ => {}
    }
    if let Some(preview) = menu.preview() {
        result["preview"] = to_value(&preview.id)?;
    }
    Ok(result)
}

fn observe(
    world: &mut World,
    name: &str,
    update: u32,
    audio_frame: u64,
) -> Result<serde_json::Value> {
    let checkpoint_available = checkpoint(world).is_ok();
    let mut capture = serde_json::json!({"name":name, "update":update, "audio_frame":audio_frame,
        "checkpoint_available":checkpoint_available,
        "asset_reads":world.resource::<loading::Resident>().memory_reads.load(Ordering::Acquire),
        "scene":recording_scene(world)?, "presentation_counter":world.resource::<Clock>().0.tick(),
        "battle":world.get_resource::<crate::battle::Owner>().and_then(|owner|owner.diagnostic())});
    capture["model_preview"] = serde_json::to_value(crate::model_preview::diagnostic(world))?;
    if let Some(control) = world.get_resource::<crate::field_audio::Control>()
        && let Some(settings) = control.consumed_settings()?
    {
        capture["audio_settings"] = serde_json::json!({
            "stereo":settings.stereo,"levels":settings.levels
        });
        capture["audio_settings_applied_frame"] = serde_json::json!(settings.frame);
    }
    if let Some(session) = world
        .get_resource::<new_game::Session>()
        .filter(|s| s.is_field())
    {
        let field = session.field();
        let actor = field
            .events
            .world
            .actors
            .get(&field.events.world.controlled_actor);
        capture["active_save_point"] = serde_json::json!(
            field
                .events
                .world
                .save_points
                .iter()
                .any(|point| point.active)
        );
        capture["field"] = serde_json::json!(field.field);
        capture["story"] = serde_json::json!(field.story_progress()?);
        capture["tick"] = serde_json::json!(field.events.tick());
        capture["position"] = serde_json::json!(actor.map(|actor| actor.position));
        capture["heading"] = serde_json::json!(actor.map(|actor| actor.heading));
        capture["drawn_effects"] = world
            .get_resource::<crate::field_effects::Artwork>()
            .map_or(serde_json::Value::Null, |art| {
                art.diagnostic(&field.events.world)
            });
        capture["save_points"] = crate::field_view::save_point_diagnostic(world);
        capture["checkpoint"] = serde_json::to_value(field.checkpoint().ok())?;
        capture["restored_checkpoint"] = serde_json::to_value(&session.restored_checkpoint)?;
        capture["persistent_party"] = serde_json::to_value(&field.events.world.party)?;
        capture["skit"] = serde_json::to_value(field.active_skit.as_ref().map(|skit| {
            serde_json::json!({"id":skit.key,"title":skit.title,
                "tick":skit.events.tick(),"skippable":skit.skippable})
        }))?;
        capture["gameplay_random"] = serde_json::to_value(field.events.world.gameplay_random)?;
        capture["controlled_actor"] = serde_json::json!(field.events.world.controlled_actor);
        capture["controlled_owner"] =
            serde_json::to_value(actor.and_then(|actor| actor.character.as_ref()))?;
        capture["effect_counter"] = serde_json::json!(field.effect_clock.tick());
        capture["action_prompt"] = serde_json::to_value(field.action_prompt().map(|prompt| {
            serde_json::json!({
                "id":prompt.action as u8,"opacity":prompt.opacity,"text_opacity":prompt.text_opacity
            })
        }))?;
        capture["save_prompt"] = serde_json::to_value(field.action_prompt()
            .filter(|prompt|prompt.action==resonance_game::field::FieldAction::Save)
            .map(|prompt|serde_json::json!({"opacity":prompt.opacity,"text_opacity":prompt.text_opacity})))?;
        capture["skit_prompt"] = serde_json::to_value(field.skit_prompt())?;
        capture["shop"] = field
            .shop
            .as_ref()
            .map(|shop| shop_observation(shop, field.events.world.party.as_ref()))
            .transpose()?
            .unwrap_or(serde_json::Value::Null);
        capture["party"] = serde_json::to_value(field.events.world.party.as_ref().map(|party|serde_json::json!({
            "formation":party.formation,"field_leader":party.field_leader,"leader_locked":party.leader_locked
        })))?;
        capture["menu"] = field
            .menu
            .as_ref()
            .map(|menu| menu_observation(world, menu))
            .transpose()?
            .unwrap_or(serde_json::Value::Null);
    }
    Ok(capture)
}
fn finish_recording<W: std::io::Write + std::io::Seek>(
    output: &Path,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    wave: hound::WavWriter<W>,
    unprepared_reads: u64,
    metadata: serde_json::Value,
) -> Result<()> {
    wave.finalize()?;
    fs::rename(output.join("audio.partial.wav"), output.join("audio.wav"))?;
    if unprepared_reads != 0 {
        diagnostics.report(
            "checkpoint unprepared reads",
            anyhow::anyhow!("checkpoint replay read an unprepared asset"),
        )?;
    }
    publish_metadata(&output.join("recording.json"), diagnostics, metadata)
}

fn publish_metadata(
    path: &Path,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    mut metadata: serde_json::Value,
) -> Result<()> {
    metadata["mode"] = serde_json::json!(if diagnostics.paranoid() {
        "paranoid"
    } else {
        "tolerant"
    });
    metadata["paranoid"] = serde_json::json!(diagnostics.paranoid());
    let valid = metadata["complete"] == true && !diagnostics.has_errors();
    metadata["valid"] = serde_json::json!(valid);
    metadata["diagnostics"] = serde_json::to_value(diagnostics.entries())?;
    fs::write(path, serde_json::to_vec_pretty(&metadata)?)?;
    ensure!(
        valid,
        "scenario validation failed; diagnostics: {}",
        path.display()
    );
    Ok(())
}

pub(super) fn capture_from<'a>(
    report: &'a serde_json::Value,
    name: &str,
) -> Result<&'a serde_json::Value> {
    report["captures"]
        .as_array()
        .and_then(|captures| captures.iter().find(|capture| capture["name"] == name))
        .with_context(|| format!("missing scenario capture {name}"))
}

pub(crate) fn assert_checkpoint(
    actual: &FieldCheckpoint,
    expected: &FieldCheckpoint,
) -> Result<()> {
    ensure!(
        actual.progress.tick >= expected.progress.tick,
        "save/load moved the event clock backwards"
    );
    // Compare the published load before ordinary gameplay. Field construction
    // advances the event clock; every other saved value must survive exactly.
    let mut actual = actual.clone();
    actual.progress.tick = expected.progress.tick;
    ensure!(
        serde_json::to_value(actual)? == serde_json::to_value(expected)?,
        "save/load changed checkpoint state"
    );
    Ok(())
}

fn attach(app: &mut App, mixer: &resonance_playback::Control) -> Result<()> {
    crate::audio_output::attach_players(app.world_mut(), mixer)
}
pub(super) fn wait_ready(app: &mut App, timed_out: &mut bool) -> Result<()> {
    let diagnostics = app
        .world()
        .resource::<crate::diagnostics::Diagnostics>()
        .0
        .clone();
    let began = Instant::now();
    loop {
        let world = app.world_mut();
        let Some(phase) = diagnostics.attempt("checkpoint scene owner", scene::phase(world))?
        else {
            return Ok(());
        };
        if scene::ready(world, phase) {
            *timed_out = false;
            return Ok(());
        }
        // A timed-out scene can still receive ordinary updates and diagnostics.
        // Retry the bounded preparation wait only after readiness has recovered.
        if *timed_out {
            return Ok(());
        }
        if world
            .get_resource::<crate::battle::Owner>()
            .is_some_and(|battle| battle.failed())
        {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("battle preparation failed during checkpoint replay"),
            )?;
            return Ok(());
        }
        let battle_clock = app
            .world()
            .get_resource::<crate::battle::Owner>()
            .and_then(|battle| battle.capture_clock());
        let presentation_tick = app.world().resource::<Clock>().0.tick();
        let field_tick = (phase == scene::Phase::Field)
            .then(|| app.world().get_resource::<new_game::Session>())
            .flatten()
            .map(|s| (s.field().field.clone(), s.field().events.tick()));
        let timeout = if app.world().contains_resource::<crate::battle::Owner>() {
            120
        } else {
            60
        };
        if began.elapsed().as_secs() >= timeout {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("checkpoint scene preparation timed out"),
            )?;
            *timed_out = true;
            return Ok(());
        }
        // Rendering the same frozen scene competes with CPU preparation,
        // especially on software GPUs. Resume updates when the worker finishes
        // so normal installation, error handling and GPU warmup still run.
        if scene::preparing(app.world()) {
            thread::sleep(std::time::Duration::from_millis(1));
            continue;
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        app.update();
        crate::playthrough::check_exit(app)?;
        let world = app.world_mut();
        if world.resource::<Clock>().0.tick() != presentation_tick {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("presentation advanced during checkpoint preparation"),
            )?;
        }
        if let Some((map, tick)) = field_tick
            && let Some(session) = world.get_resource::<new_game::Session>()
            && session.is_field()
            && session.field_key() == Some(&map)
            && session.field().events.tick() != tick
        {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("field advanced during checkpoint preparation"),
            )?;
        }
        if let Some(clock) = battle_clock
            && world
                .get_resource::<crate::battle::Owner>()
                .and_then(|battle| battle.capture_clock())
                != Some(clock)
        {
            diagnostics.report(
                "checkpoint preparation",
                anyhow::anyhow!("battle advanced during checkpoint preparation"),
            )?;
        }
        thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_waits_without_updates_then_delivers_worker_result() {
        let mut app = App::new();
        let updates = std::sync::Arc::new(AtomicU32::new(0));
        let observed = updates.clone();
        let pending = loading::Pending::spawn("test replay preparation", move |_| {
            thread::sleep(std::time::Duration::from_millis(20));
            assert_eq!(observed.load(Ordering::Relaxed), 0);
            Err(anyhow::anyhow!("prepared error"))
        })
        .unwrap();
        app.insert_resource(crate::diagnostics::Diagnostics(
            resonance_content::diagnostics::Diagnostics::new(true),
        ))
        .insert_resource(crate::TitleActive)
        .insert_resource(crate::timing::Ready(false))
        .insert_resource(Clock::default())
        .insert_resource(Persistence {
            store: Store::new(std::env::temp_dir()),
        })
        .insert_resource(pending)
        .add_systems(Update, move |world: &mut World| {
            updates.fetch_add(1, Ordering::Relaxed);
            let task = world.remove_resource::<loading::Pending>().unwrap();
            let result = task
                .poll()
                .unwrap()
                .expect("worker result ready before update");
            let error = result.err().unwrap();
            assert_eq!(error.root_cause().to_string(), "prepared error");
            assert!(error.to_string().contains("test replay preparation"));
            world.resource_mut::<crate::timing::Ready>().0 = true;
        });
        let mut timed_out = false;
        wait_ready(&mut app, &mut timed_out).unwrap();
        assert!(!timed_out);
        assert!(!app.world().contains_resource::<loading::Pending>());
        assert_eq!(app.world().resource::<Clock>().0.tick(), 0);
    }

    #[test]
    fn ready_scene_does_not_run_an_extra_update() {
        let mut app = App::new();
        let mut boot = crate::boot::Playback::default();
        boot.logos = Some(crate::test_support::boot_logos());
        app.insert_resource(crate::diagnostics::Diagnostics(
            resonance_content::diagnostics::Diagnostics::new(true),
        ))
        .insert_resource(crate::timing::Ready(true))
        .insert_resource(boot)
        .insert_resource(Persistence {
            store: Store::new(std::env::temp_dir()),
        })
        .add_systems(Update, || panic!("ready scene received an extra update"));
        let mut timed_out = true;
        wait_ready(&mut app, &mut timed_out).unwrap();
        assert!(!timed_out);
        assert_eq!(
            app.world()
                .resource::<crate::boot::Playback>()
                .logos
                .as_ref()
                .unwrap()
                .tick,
            0
        );
    }

    struct Output(PathBuf);
    impl Output {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "resonance-diagnostic-recording-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn wave(&self) -> hound::WavWriter<std::io::BufWriter<fs::File>> {
            let mut wave = hound::WavWriter::create(
                self.0.join("audio.partial.wav"),
                hound::WavSpec {
                    channels: 2,
                    sample_rate: 32028,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )
            .unwrap();
            wave.write_sample(123i16).unwrap();
            wave.write_sample(-123i16).unwrap();
            wave
        }
    }
    impl Drop for Output {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn recording_publishes_artifacts_then_rejects_incomplete_or_degraded_runs() {
        for (complete, degraded) in [(true, true), (false, false), (true, false)] {
            let output = Output::new();
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(false);
            if degraded {
                diagnostics
                    .report("battle effect", anyhow::anyhow!("missing texture"))
                    .unwrap();
            }
            let result = finish_recording(
                &output.0,
                &diagnostics,
                output.wave(),
                if degraded { 2 } else { 0 },
                serde_json::json!({"complete":complete}),
            );
            let valid = complete && !degraded;
            assert_eq!(result.is_ok(), valid);
            if let Err(error) = result {
                assert!(error.to_string().contains("recording.json"));
            }
            let metadata: serde_json::Value =
                serde_json::from_slice(&fs::read(output.0.join("recording.json")).unwrap())
                    .unwrap();
            assert_eq!(metadata["complete"], complete);
            assert_eq!(metadata["mode"], "tolerant");
            assert_eq!(metadata["valid"], valid);
            assert_eq!(
                metadata["diagnostics"].as_array().unwrap().len(),
                if degraded { 2 } else { 0 }
            );
            assert!(!output.0.join("audio.partial.wav").exists());
            let samples = hound::WavReader::open(output.0.join("audio.wav"))
                .unwrap()
                .into_samples::<i16>()
                .collect::<std::result::Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(samples, [123, -123]);
        }
    }

    #[test]
    fn paranoid_recording_preserves_late_read_failure_and_no_success_manifest() {
        let output = Output::new();
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        let error = finish_recording(
            &output.0,
            &diagnostics,
            output.wave(),
            1,
            serde_json::json!({"complete":true}),
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "checkpoint replay read an unprepared asset"
        );
        assert!(!output.0.join("recording.json").exists());
        assert!(output.0.join("audio.wav").is_file());
    }

    #[test]
    fn tolerant_recording_keeps_output_write_failures_actionable() {
        let output = Output::new();
        fs::create_dir(output.0.join("recording.json")).unwrap();
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(false);
        assert!(
            finish_recording(
                &output.0,
                &diagnostics,
                output.wave(),
                0,
                serde_json::json!({"complete":true})
            )
            .is_err()
        );
        assert!(
            !diagnostics.has_errors(),
            "output errors must not be converted to recoverable diagnostics"
        );
    }

    fn checkpoint_fixture(party: resonance_events::party::Party) -> FieldCheckpoint {
        use resonance_events::{SavedProgress, camera::CameraSettings};
        FieldCheckpoint {
            field: resonance_content::field::document::Key::new("fields/test/checkpoint").unwrap(),
            new_game_plus: false,
            position: [0.; 3],
            heading: 0.,
            played_ticks: 100,
            allow_incomplete_scripts: false,
            camera: Some(CameraSettings {
                axes: [true; 3],
                fixed_position: [0.; 3],
                angles: [0.; 3],
                offset: [0.; 3],
                distance: 1000.,
                fov_degrees: 27.,
                position_bounds: [[-1000., 1000.]; 3],
                target_bounds: [[-1000., 1000.]; 3],
                position_rate: 1.,
                target_rate: 1.,
                fog: None,
            }),
            progress: SavedProgress {
                script_assets: vec![],
                script_globals: vec![0; 256],
                script_state: Default::default(),
                event_flags: Default::default(),
                event_records: Default::default(),
                random_state: 1,
                gameplay_random: Default::default(),
                tick: 100,
                party,
            },
        }
    }

    #[test]
    fn checkpoint_comparison_at_publication_preserves_all_state_except_setup_tick() {
        let expected = checkpoint_fixture(replay_party_source::fixture().2);
        let mut advanced = expected.clone();
        advanced.progress.tick += 1;
        assert_checkpoint(&advanced, &expected).unwrap();
        let corruptions: [fn(&mut FieldCheckpoint); 9] = [
            |s| {
                s.progress.event_records.insert(
                    1,
                    resonance_events::EventRecord {
                        value: 1,
                        extra: 0,
                        tick: 100,
                        level: None,
                        recorded_at: None,
                    },
                );
            },
            |s| s.progress.random_state ^= 1,
            |s| {
                s.progress.gameplay_random.next_u32();
            },
            |s| s.progress.party.gald += 1,
            |s| s.position[0] += 1.,
            |s| s.camera.as_mut().unwrap().distance += 1.,
            |s| s.progress.tick -= 1,
            |s| s.played_ticks -= 1,
            |s| s.played_ticks += 1,
        ];
        for corrupt in corruptions {
            let mut actual = expected.clone();
            corrupt(&mut actual);
            assert!(assert_checkpoint(&actual, &expected).is_err());
        }
    }

    #[test]
    fn menu_waits_and_diagnostics_use_the_last_layout_of_the_active_screen() -> Result<()> {
        use resonance_game::menu::{Menu, Page, Resources, script::Catalog};
        use std::sync::Arc;
        let (session, data, party) = replay_party_source::fixture();
        let checkpoint = SceneCheckpoint::Field(checkpoint_fixture(party));
        let mut menu = Menu::new(Page::Items, Some(checkpoint), false);
        menu.resources = Some(Arc::new(Resources {
            session,
            data: Arc::new(data),
            files: default(),
            scripts: Some(Catalog::stock()?),
        }));
        menu.prime_page()?;
        let mut world = World::new();
        world.insert_resource(Clock::default());
        world.insert_resource(title::TitleMenu(menu));
        let list = Event::menu_value(MenuPage::Items, "menu::items_state::focus", 1);
        let target = Event::menu_value(MenuPage::Items, "menu::items_state::focus", 2);
        assert!(list.matches(&world)?);
        assert!(!target.matches(&world)?);
        assert!(!Event::menu_value(MenuPage::Items, "missing", 0).matches(&world)?);
        assert!(!Event::menu_value(MenuPage::Main, "menu::items_state::focus", 1).matches(&world)?);
        let sample = menu_observation(&world, current_menu(&world).unwrap())?;
        assert_eq!(sample["ui"]["menu::items_state::focus"], 1);

        world
            .resource_mut::<title::TitleMenu>()
            .0
            .ui
            .set("menu::items_state::focus", 2);
        assert!(
            list.matches(&world)?,
            "a pending edit must not change a completed frame"
        );
        world.resource_mut::<title::TitleMenu>().0.prime_page()?;
        assert!(!list.matches(&world)?);
        assert!(target.matches(&world)?);
        assert!(menu_state(&world).contains("menu::items_state::focus"));
        Ok(())
    }

    #[test]
    fn menu_command_matches_the_published_row_by_entry_key() -> Result<()> {
        use resonance_game::menu::{Menu, Page};
        let mut menu = Menu::new(Page::Main, None, false);
        menu.ui.set("menu::main_state::selected", 1);
        menu.prime_page()?;
        let command = |row| Event::MenuCommand {
            key: "menu::main_state::selected".into(),
            entry: menu.main_entry_key(row).unwrap().clone(),
        };
        let (first, second) = (command(0), command(1));
        let mut world = World::new();
        world.insert_resource(title::TitleMenu(menu));
        assert!(!first.matches(&world)?);
        assert!(second.matches(&world)?);
        Ok(())
    }

    #[test]
    fn scenario_has_one_ordered_input_and_capture_language() {
        let mut replay: CheckpointReplay = serde_json::from_value(serde_json::json!({
            "version":2,"steps":[
                {"do":"wait","until":{"kind":"field","field":"fields/test/checkpoint","free_control":true},"max_updates":120},
                {"do":"hold","keys":["menu"],"updates":1},
                {"do":"wait","until":{"kind":"menu","page":"main"},"max_updates":60},
                {"do":"wait","until":{"kind":"menu_settled","page":"main"},"max_updates":60},
                {"do":"wait","until":{"kind":"menu_command","key":"menu::main_state::selected","entry":"menus/test/log"},"max_updates":60},
                {"do":"wait","until":{"kind":"menu_screen","screen":"menus/test/log"},"max_updates":60},
                {"do":"capture","name":"main"}
            ]
        })).unwrap();
        replay.validate().unwrap();
        replay.steps.push(Step::Capture {
            name: "main".into(),
        });
        assert!(replay.validate().is_err());
        assert!(
            serde_json::from_value::<CheckpointReplay>(serde_json::json!({
                "version":2,"steps":[],"presentation_advances":{"1":80}
            }))
            .is_err()
        );
    }

    #[test]
    fn title_waits_probe_the_script_without_advancing_or_opening_a_slot() -> Result<()> {
        let selector = title::selector_tests::selector(Some(
            r#"
            script menu;
            use game::paint;
            use game::title;
            use game::title::Destination;
            use game::ui;
            use game::ui::Action;
            pub task run() {
                paint::frame(24.0, 32.0, 180.0, 90.0, false, false, paint::WindowStyle::Normal);
                await ui::next_tick();
                if ui::action() == Action::Confirm { title::launch(Destination::Load); }
            }
            "#,
        ))?;
        let mut world = World::new();
        world.insert_resource(crate::TitleActive);
        world.insert_resource(crate::Menu(default()));
        world.insert_resource(selector);
        assert!(Event::Title.matches(&world)?);
        assert!(Event::TitleLoad.matches(&world)?);
        let state = &world.resource::<crate::Menu>().0;
        assert_eq!(state.tick, 0);
        assert!(world.resource::<title::Selector>().ui().is_empty());
        assert!(world.resource::<title::Selector>().draws());
        assert!(!world.contains_resource::<title::TitleMenu>());
        Ok(())
    }

    #[test]
    fn title_selection_resets_only_for_scenarios_with_input() {
        for (steps, selected) in [
            (Step::tap(Key::Interact).to_vec(), 0),
            (vec![Step::select(Event::TitleLoad, Key::Down)], 0),
            (
                vec![Step::AdvanceDialogue {
                    until: Event::FieldReady,
                    max_updates: 120,
                }],
                0,
            ),
            (
                vec![
                    Step::wait(Event::TitleTick { tick: 1000 }, 1001),
                    Step::capture("title"),
                ],
                1,
            ),
        ] {
            let mut app = App::new();
            let session = resonance_game::TitleSession {
                has_saves: true,
                ..default()
            };
            app.insert_resource(crate::Menu(session));
            app.insert_resource(title::selector_tests::prepared(None, None, session, &[]).unwrap());
            install_cursor(&mut app, steps, None).unwrap();
            let ui = app.world().resource::<title::Selector>().ui();
            assert_eq!(ui.get("menu::title_state::selected", -1), selected);
        }
    }

    #[test]
    fn dialogue_counts_toward_the_total_replay_budget() {
        let mut replay = CheckpointReplay::new(vec![Step::wait(Event::Title, 36_000); 4]);
        replay.steps.push(Step::AdvanceDialogue {
            until: Event::Title,
            max_updates: 36_000,
        });
        replay.steps.push(Step::Capture {
            name: "complete".into(),
        });
        replay.validate().unwrap(); // Exactly 180,000 updates.
        replay.steps.push(Step::Hold {
            keys: vec![],
            updates: 1,
        });
        assert!(
            replay
                .validate()
                .unwrap_err()
                .to_string()
                .contains("recording limits")
        );
    }

    #[test]
    fn new_game_scenario_uses_the_same_events_and_controller_keys() {
        for scenario in [
            include_str!("../../examples/scenarios/new-game.json"),
            include_str!("../../examples/scenarios/field-route.json"),
            include_str!("../../examples/scenarios/field-menus.json"),
            include_str!("../../examples/scenarios/title-menus.json"),
        ] {
            let spec: CheckpointReplay = serde_json::from_str(scenario).unwrap();
            spec.validate().unwrap();
            for step in spec.steps {
                if let Step::Hold { keys, .. } | Step::Wait { keys, .. } = step {
                    assert!(keys.into_iter().all(|key| key.button().is_some()));
                }
            }
        }
    }

    #[test]
    fn replay_input_releases_old_buttons_without_repeating_held_keys() {
        use bevy::input::{ButtonState, gamepad::RawGamepadEvent, keyboard::KeyboardInput};
        let mut world = World::new();
        world.init_resource::<Messages<KeyboardInput>>();
        world.init_resource::<Messages<RawGamepadEvent>>();
        send_input(
            &mut world,
            &[Key::Up, Key::Interact],
            &[Key::Down, Key::Interact],
            None,
        );
        let events: Vec<_> = world
            .resource_mut::<Messages<KeyboardInput>>()
            .drain()
            .map(|event| (event.key_code, event.state))
            .collect();
        assert_eq!(
            events,
            [
                (KeyCode::ArrowUp, ButtonState::Released),
                (KeyCode::ArrowDown, ButtonState::Pressed)
            ]
        );
        let pad = world.spawn(Gamepad::default()).id();
        send_input(
            &mut world,
            &[Key::Up, Key::Interact],
            &[Key::Down, Key::Interact],
            Some(pad),
        );
        let events: Vec<_> = world
            .resource_mut::<Messages<RawGamepadEvent>>()
            .drain()
            .map(|event| match event {
                RawGamepadEvent::Button(event) => (event.gamepad, event.button, event.value),
                _ => panic!("unexpected controller event"),
            })
            .collect();
        assert_eq!(
            events,
            [
                (pad, GamepadButton::DPadUp, 0.),
                (pad, GamepadButton::DPadDown, 1.)
            ]
        );
        assert!(world.resource::<Messages<KeyboardInput>>().is_empty());
    }

    #[test]
    fn benchmark_markers_observe_each_native_boundary_during_render_catch_up() {
        let output = Output::new();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
            .insert_resource(Time::<Fixed>::from_duration(
                resonance_game::clock::UPDATE_STEP,
            ))
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                std::time::Duration::ZERO,
            ))
            .init_resource::<Clock>()
            .insert_resource(crate::TitleActive)
            .insert_resource(crate::Menu(Default::default()))
            .insert_resource(crate::timing::Ready(true))
            .add_systems(
                FixedUpdate,
                |mut clock: ResMut<Clock>,
                 mut menu: ResMut<crate::Menu>,
                 mut input: ResMut<ScenarioInput>| {
                    clock.0.advance();
                    menu.0.tick += 1;
                    input.acknowledge_input();
                },
            );
        let hold = |updates| Step::Hold {
            keys: vec![],
            updates,
        };
        let spec = CheckpointReplay::new(vec![
            hold(2),
            Step::capture("first"),
            hold(2),
            Step::capture("second"),
            hold(100),
        ]);
        install_benchmark_replay(
            &mut app,
            &spec,
            &output.0,
            std::sync::Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        app.update();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP * 8,
        ));
        app.update();
        assert_eq!(app.world().resource::<crate::Menu>().0.tick, 8);
        assert_eq!(app.world().resource::<ScenarioInput>().updates, 8);
        drop(app); // Flush the marker writer without completing the scenario.
        let markers: Vec<serde_json::Value> = fs::read_to_string(output.0.join("markers.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(markers.len(), 2);
        for (marker, tick) in markers.iter().zip([2, 4]) {
            assert_eq!(marker["updates"], tick);
            assert_eq!(marker["scene"]["title"]["tick"], tick);
            assert_eq!(marker["boundary"], "fixed_post_update");
        }
    }

    #[test]
    fn scenario_input_is_consumed_once_per_native_update_at_irregular_render_rates() {
        #[derive(Resource, Default)]
        struct Consumed(Vec<([f32; 2], bool, bool)>);
        #[derive(Resource, Default)]
        struct WorldConsumed(Vec<([f32; 2], bool, bool)>);
        fn fixture(gamepad: bool) -> App {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
                .insert_resource(Time::<Fixed>::from_duration(
                    resonance_game::clock::UPDATE_STEP,
                ))
                .insert_resource(TimeUpdateStrategy::ManualDuration(
                    std::time::Duration::ZERO,
                ))
                .init_resource::<Clock>()
                .init_resource::<crate::PendingInput>()
                .init_resource::<crate::field_view::Controls>()
                .init_resource::<Consumed>()
                .init_resource::<WorldConsumed>()
                .insert_resource(crate::TitleActive)
                .insert_resource(crate::Menu(Default::default()))
                .insert_resource(crate::timing::Ready(false))
                .add_systems(
                    FixedPreUpdate,
                    (crate::gather_input, crate::field_view::gather_controls)
                        .after(bevy::input::InputSystems),
                )
                .add_systems(
                    FixedUpdate,
                    |ready: Res<crate::timing::Ready>,
                     mut clock: ResMut<Clock>,
                     mut title: ResMut<crate::Menu>,
                     mut pending: ResMut<crate::PendingInput>,
                     mut field: ResMut<crate::field_view::Controls>,
                     mut scenario: ResMut<ScenarioInput>,
                     mut travel: ResMut<crate::overworld::Controls>,
                     mut world_consumed: ResMut<WorldConsumed>,
                     mut consumed: ResMut<Consumed>| {
                        if !ready.0 {
                            return;
                        }
                        clock.0.advance();
                        title.0.tick += 1;
                        let title = pending.consume(clock.0);
                        let field = field.consume();
                        let travel = travel.consume();
                        world_consumed.0.push((
                            travel.travel.stick,
                            travel.confirm,
                            travel.travel.throttle,
                        ));
                        scenario.acknowledge_input();
                        consumed.0.push((
                            field.direction,
                            field.pressed(resonance_events::input::Button::Accept),
                            title.accept,
                        ));
                    },
                );
            crate::overworld::install_controls(&mut app);
            let spec = CheckpointReplay::new(vec![
                Step::Hold {
                    keys: vec![Key::Up, Key::Interact],
                    updates: 1,
                },
                Step::Hold {
                    keys: vec![Key::Up],
                    updates: 1,
                },
                Step::Hold {
                    keys: vec![Key::Down],
                    updates: 1,
                },
                Step::Hold {
                    keys: vec![],
                    updates: 1,
                },
                Step::Wait {
                    until: Event::TitleTick { tick: 6 },
                    keys: vec![Key::Interact],
                    tap_every: Some(2),
                    max_updates: 2,
                },
                Step::capture("complete"),
            ]);
            if gamepad {
                let pad = app.world_mut().spawn(Gamepad::default()).id();
                install_cursor(
                    &mut app,
                    spec.steps
                        .into_iter()
                        .filter(|step| !matches!(step, Step::Capture { .. }))
                        .collect(),
                    Some(pad),
                )
                .unwrap();
            } else {
                install_scenario_input(&mut app, spec).unwrap();
            }
            app.update();
            app.insert_resource(TimeUpdateStrategy::ManualDuration(
                resonance_game::clock::UPDATE_STEP * 3,
            ));
            app.update();
            assert!(app.world().resource::<Consumed>().0.is_empty());
            assert_eq!(app.world().resource::<ScenarioInput>().updates, 0);
            app.world_mut().resource_mut::<crate::timing::Ready>().0 = true;
            app
        }
        let step = resonance_game::clock::UPDATE_STEP;
        let irregular = [
            step / 2,
            std::time::Duration::ZERO,
            step - step / 2,
            step * 3,
            std::time::Duration::ZERO,
            step * 3,
        ];
        let mut regular = fixture(false);
        let mut uneven = fixture(false);
        let mut controller = fixture(true);
        for duration in [step; 7] {
            regular.insert_resource(TimeUpdateStrategy::ManualDuration(duration));
            regular.update();
        }
        for app in [&mut uneven, &mut controller] {
            for duration in irregular {
                app.insert_resource(TimeUpdateStrategy::ManualDuration(duration));
                app.update();
            }
            assert!(app.world().resource::<ScenarioInput>().complete());
            assert_eq!(app.world().resource::<ScenarioInput>().updates, 6);
        }
        let expected = vec![
            ([0., 1.], true, true),
            ([0., 1.], false, false),
            ([0., -1.], false, false),
            ([0., 0.], false, false),
            ([0., 0.], true, true),
            ([0., 0.], false, false),
            ([0., 0.], false, false),
        ];
        assert_eq!(regular.world().resource::<Consumed>().0, expected);
        assert_eq!(uneven.world().resource::<Consumed>().0, expected);
        assert_eq!(controller.world().resource::<Consumed>().0, expected);
        for app in [&regular, &uneven, &controller] {
            assert_eq!(
                app.world().resource::<WorldConsumed>().0,
                expected,
                "world stick, pressed confirm and held throttle must follow native input even across catch-up ticks"
            );
        }
    }

    #[test]
    fn scenario_wait_repeats_input_and_checks_its_event_at_the_deadline() {
        let mut world = World::new();
        world.insert_resource(crate::TitleActive);
        world.insert_resource(crate::Menu(Default::default()));
        let step = Step::Wait {
            until: Event::TitleTick { tick: 10 },
            keys: vec![Key::Interact],
            tap_every: Some(2),
            max_updates: 4,
        };
        assert_eq!(step.input(&world, 0).unwrap(), Some(&[Key::Interact][..]));
        assert_eq!(step.input(&world, 1).unwrap(), Some(&[][..]));
        assert_eq!(step.input(&world, 2).unwrap(), Some(&[Key::Interact][..]));
        assert!(
            step.input(&world, 4).is_err(),
            "an unmet event must time out"
        );
        world.resource_mut::<crate::Menu>().0.tick = 10;
        assert!(
            step.input(&world, 4).unwrap().is_none(),
            "an event reached on the last permitted update succeeds"
        );
    }

    #[test]
    fn dialogue_advance_waits_for_reveal_and_natural_voice_completion() {
        use resonance_events::dialogue::{ResolvedMessage, TextToken};
        let mut world = resonance_events::GameWorld::default();
        world
            .show_notice(
                ResolvedMessage {
                    tokens: vec![
                        TextToken::Control {
                            opcode: 9,
                            value: 7,
                        },
                        TextToken::Text {
                            text: "Spoken".into(),
                        },
                    ],
                },
                0,
            )
            .unwrap();
        let request = world.dialogue[&0].clone();
        let mut page = resonance_game::dialogue::DialoguePlayer::new(&request, 1)
            .unwrap()
            .with_voice_durations(std::sync::Arc::new([(7, 80)].into()));
        assert!(!dialogue_can_advance(&page, Some(&request)));
        for _ in 0..30 {
            page.step(false, false).unwrap();
        }
        assert!(page.fully_revealed());
        assert!(!page.voice_finished());
        assert!(!dialogue_can_advance(&page, Some(&request)));
        for _ in 0..80 {
            page.step(false, false).unwrap();
        }
        assert!(dialogue_can_advance(&page, Some(&request)));
        assert!(!dialogue_can_advance(&page, None));
        page.persistent = true;
        assert!(!dialogue_can_advance(&page, Some(&request)));
        page.persistent = false;
        page.step(true, false).unwrap();
        assert!(!dialogue_can_advance(&page, Some(&request)));
    }

    #[test]
    fn dialogue_advance_observes_events_and_the_shared_update_budget() {
        let mut replay: CheckpointReplay = serde_json::from_value(serde_json::json!({
            "version":2,"steps":[
                {"do":"advance_dialogue","until":{"kind":"title_tick","tick":10},"max_updates":4},
                {"do":"capture","name":"complete"}
            ]
        }))
        .unwrap();
        replay.validate().unwrap();
        let mut world = World::new();
        world.insert_resource(crate::TitleActive);
        world.insert_resource(crate::Menu(Default::default()));
        assert_eq!(replay.steps[0].input(&world, 0).unwrap(), Some(&[][..]));
        assert!(replay.steps[0].input(&world, 4).is_err());
        world.resource_mut::<crate::Menu>().0.tick = 10;
        assert!(replay.steps[0].input(&world, 4).unwrap().is_none());
        replay.steps[0] = Step::AdvanceDialogue {
            until: Event::Dialogue {
                contains: String::new(),
            },
            max_updates: 4,
        };
        assert!(replay.validate().is_err());
        replay.steps[0] = Step::AdvanceDialogue {
            until: Event::Title,
            max_updates: 36_001,
        };
        assert!(
            replay
                .validate()
                .unwrap_err()
                .to_string()
                .contains("duration")
        );
    }
}
