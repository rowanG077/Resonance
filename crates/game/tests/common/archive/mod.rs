//! Project script state onto the wire format of the retired controllers.
//! Keep page order, defaults for unvisited screens and enum spellings stable
//! so the original per-tick digests still cover every cursor and animation.

mod collection;
mod cooking;
mod customize;
mod equipment;
mod ex_skills;
mod figurines;
mod grade_shop;
mod inventory;
mod manual;
mod monsters;
mod rename;
mod slots;
mod status;
mod strategy;
mod synopsis;
mod tech;
mod unison;
mod world_map;

use resonance_game::menu::{Menu, Page, script::Frame};
use serde_json::{Value, json};

// Before the first visit a view has no frame. Once it does, every
// archived field must be present in that frame's instance state.
fn view<'a>(frame: Option<&'a Frame>, name: &'static str) -> impl Fn(&str) -> i32 + 'a {
    move |field| {
        frame.map_or(0, |f| {
            f.instance_value(&format!("menu::{name}_state::view.{field}"))
                .unwrap()
        })
    }
}

// The retired controllers initialized the destination while its caller
// was still closing. Ignore stale UI values during that transition.
fn page_state(m: &Menu, page: Page) -> (bool, impl Fn(&str, i32) -> i32 + '_) {
    let entering = m.entering_page() == Some(page);
    let read = move |key: &str, initial| {
        if entering {
            initial
        } else {
            m.ui.get(key, initial)
        }
    };
    (entering, read)
}

// The archived format includes inactive screens. Each replay keeps its
// last observations outside the runtime, including each final update.
#[derive(Clone, Default)]
pub(super) struct History {
    rename: resonance_game::menu::rename::Rename,
    slots: std::collections::BTreeMap<String, i32>,
    manual: Option<Frame>,
    collection: Option<Frame>,
    monsters: Option<Frame>,
    figurines: Option<Frame>,
    synopsis: Option<Frame>,
}

impl History {
    pub(super) fn observe(&mut self, state: &resonance_game::menu::script::UiState) {
        for (name, value) in state.snapshot() {
            self.slots.insert(name.to_owned(), value);
        }
    }
}

pub(super) fn snapshot(m: &Menu, history: &mut History) -> Value {
    match m.page() {
        Page::Manual => history.manual = Some(m.script_frame().unwrap().clone()),
        Page::Collection => history.collection = Some(m.script_frame().unwrap().clone()),
        Page::Monsters => history.monsters = Some(m.script_frame().unwrap().clone()),
        Page::Figurines => history.figurines = Some(m.script_frame().unwrap().clone()),
        Page::Synopsis => history.synopsis = Some(m.script_frame().unwrap().clone()),
        _ => {}
    }
    history.observe(&m.ui);
    let mut snapshot = m.clone();
    if m.page() == Page::Rename || m.ui.get("menu::rename_state::view.pending", 0) != 0 {
        history.rename.clone_from(&m.drafts().rename);
    }
    for (name, &value) in &history.slots {
        if m.ui.value(name).is_none() {
            snapshot.ui.set_instance(name, value);
        }
    }
    let m = &snapshot;
    let read = |key| m.ui.get(key, 0);
    let swap = m.ui.get("menu::main_state::swap", -1);
    let slots = slots::snapshot(m);
    let items = inventory::snapshot(m);
    // The retired character picker stored the selected Main command in its page.
    let page = match m.page() {
        Page::Character => format!("Character({:?})", crate::common::selected_main_page(m)),
        page => format!("{page:?}"),
    };
    let mut state = json!({
        "controller": [page, format!("{:?}", m.command()),
            slots["focus"], items["focus"]],
        "menu": [m.tick, read("menu::main_state::selected"), m.character, read("menu::main_state::first"),
            (swap >= 0).then_some(swap), read("menu::main_state::statistics") != 0,
            read("menu::item_state::statistics") != 0, m.busy, m.closed],
        "transition": [read("menu::main_state::fade"), m.foreground_fade(), m.background_fade(),
            m.main_animating(), read("menu::system_state::opacity"), read("menu::system_state::closing") != 0],
        "slots": slots["slots"],
        "inventory": items["inventory"],
        "target": items["target"],
        "grade_shop": grade_shop::snapshot(m),
        "pages": [status::snapshot(m), equipment::snapshot(m), tech::snapshot(m),
            ex_skills::snapshot(m), unison::snapshot(m), strategy::snapshot(m),
            rename::snapshot(m, &history.rename), synopsis::snapshot(m, history.synopsis.as_ref()), cooking::snapshot(m),
            customize::snapshot(m)],
        "books": [collection::snapshot(history.collection.as_ref()), world_map::snapshot(m),
            monsters::snapshot(history.monsters.as_ref()), figurines::snapshot(history.figurines.as_ref()),
            manual::snapshot(history.manual.as_ref())],
    });
    state.sort_all_objects();
    state
}
