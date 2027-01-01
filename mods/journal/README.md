# Sidequests

Open **Synopsis** in the field or overworld menu. Use **Up** or **Down**
to choose **Synopsis** or **Sidequests** and press **Confirm** to open it.
The chooser starts on the first available row. Before the first synopsis
record, that's **Sidequests**. Closing either screen returns to the same
row. Press **Cancel** in the chooser to return to the main menu.

In **Sidequests**, the first page shows each quest's current milestone.
Press **Up** or **Down** to select a quest, **Confirm** to switch between
progress and field notes, and **Cancel** or **Menu** to return to the
chooser. The list wraps at both ends. Field notes include location hints
and can reveal later encounters.

Press **Start** to pin the selected quest or remove its pin. **Confirm**
applies the change and **Cancel** returns to the same quest and page.
Pins survive closing and reopening the menu in this session. They leave
the game save unchanged.

Use a [current Steam import](../../crates/importer/README.md#rebuild-the-library)
and run this from the checkout.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/journal
```

The chooser dims the main menu and keeps the party panel visible.
You can enable [Animated Party](../animated-party) in either order.

## What counts as progress

Opening the [screen](scripts/journal/sidequests.sym) reads the current
checkpoint, so saves from the same build work immediately. Nothing is written
to the save and no events or rewards are triggered. The task keeps
`selected` and `notes` in local variables across `await ui::next_tick()`.
Closing Sidequests resets both.

| Quest | What the journal reads |
| --- | --- |
| Sword Dancer | The latest of the three victory flags (146–148) gives the count. The third marks completion. The field notes also check story progress for the Ossa Trail and Gaoracchia time limits. Party requirements still apply. |
| Rebuilding Luin | The rebuilding stage (global 46) tracks Pietro's pledge, the fund and restoration. The amount credited (global 47) determines how much the next goal needs. Leaving town applies one funded goal. The journal marks the city complete at `CityRebuilt` (400000). Expansion and statues are optional. |
| [The Glass Choir](../martel-chamber) | A third row appears when the save contains any of the named flags `martel-chamber/visited`, `west`, `east`, `orb-waiting` or `lock` under the same prefix. The two seals and waiting orb show intermediate progress. Defeating the Glass Golem sets `lock` and completes the quest. |

The two base quests appear as **Undiscovered** until the first victory
or Pietro's pledge. Entries describe recorded milestones. A lead in the
notes does not guarantee that the encounter is available on every route.
The optional entry reads saved flags even if you have since disabled
The Glass Choir.

## Call the pin prompt from another mod

With Sidequests enabled, import the public `Pin` screen and its types
from [`journal::quests`](scripts/journal/quests.sym). The
[pin screen](menus/journal/pin/screen.jsonc) can also be called directly
by a field task.

```text
script field;
use game::ui;
use journal::quests::PinRequest;
use journal::quests::PinResult;
use journal::quests::QuestId;
use journal::quests::Pin;

pub task ask_about_luin(pinned: bool) -> PinResult {
    let request = PinRequest { quest: QuestId::Luin, pinned: pinned };
    return await ui::open(Pin, request);
}
```

The [prompt](scripts/journal/pin.sym) returns `PinResult::Changed(value)`
or `PinResult::Cancelled`. The caller decides where to store the answer.
Opening the prompt alone leaves the journal's pins unchanged. The journal
uses `await ui::push(Pin, request)` and keeps the accepted answer in a
`session` array indexed by quest ID.

## Edit and check

The [chooser](menus/journal/screen.jsonc) takes the existing **Synopsis**
slot on Main (order 50). A [patch](menus/synopsis/screen.patch.sym)
moves the stock Synopsis link under `menus/journal` at order 50.
[Sidequests](menus/journal/sidequests/screen.jsonc) follows at order 55.
The [controller](scripts/journal/index.sym) draws each caption by passing
`ui::link(index).label` to `pixels::label`. It opens the selected
screen with `ui::activate`.
The stock Synopsis editor keeps its original controls and availability checks.
The [chooser painter](scripts/journal/paint/index.sym) dims Main across the
whole viewport. Sidequests and the pin prompt share a [painter](scripts/journal/paint/background.sym)
that draws the same field backdrop as Synopsis, including the widescreen margins.

The [English message tables](localization/english/scripts/journal)
contain the titles, summaries, hints and pin prompt. For a translation,
mirror the files under your language directory and keep the parameter names and
types. The Synopsis row uses the game's translated caption. Translate the
other two captions under `localization/<language>/menus/journal/`.

| Caption | File | Translation key |
| --- | --- | --- |
| Synopsis on Main | `screen.jsonc` | `/entries/menus~1main/label` |
| Sidequests in the chooser | `sidequests/screen.jsonc` | `/entries/menus~1journal/label` |

Run `resonance --check-mods` to check all three screens together with
the installed menu scripts for the party panel, layout and background.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/journal --check-mods
RESONANCE_TEST_ASSETS="$PWD/local/steam-assets" \
  cargo test -p resonance-game --test menus -- --ignored menu_mods::
```

The [integration test](../../crates/game/tests/menus/menu_mods.rs) opens the
chooser with the journal alone and with Animated Party in both load orders.
It checks each victory count, credited Gald, the optional chamber row,
cursor wrapping, field notes, pinning and cancellation, return to Main and
an unchanged checkpoint.
