# Skits and portraits

A skit has a notification, a title, a sequence of timed actions and
reusable portrait artwork. Let's change the title and first spoken line
of **An Assassin** independently.
To start with a blank script and direct the cast yourself, try
[Just Like the Professor](just-like-the-professor.md).

## Change the notification title

Save this as `workshop/stranger/skits/an-assassin/skit.patch.sym`.

```text
script assets;
use assets::Skit;

pub fn patch(original: Skit) -> Skit {
    let mut skit = original;
    skit.title = "A Mysterious Stranger";
    return skit;
}
```

```sh
./resonance --no-default-mods --mod workshop/stranger --check-mods skits/an-assassin/skit.jsonc
```

Look for the new title. The original `notification` still controls when
you see it. For a first viewing, finish the Unison Attack tutorial at
Ossa Trail and step onto the Sylvarant world map. Entering the map is
the `entry` trigger. Here's how to read the other requirements.

- `party` requires Lloyd and Colette in the formation.
- `story` runs from `UnisonAttackTutorialComplete` (1403000) through
  `AifreadDepartureRumorHeard` (1502000), inclusive.
- `condition` combines four `not` checks with `all`. Sheena must be out
  of the formation and flags 201–203 must all be clear. Look up those
  numbers in `scripts/std/story.sym` under `StoryFlag`. They mark the
  defeat of the Water, Wind and Light Seal guardians.

If the button appears without a title, turn on **Customize → Skit Title**.
If the button never appears, check the conditions above and whether this
save has already seen the skit.

If another skit appears, watch it and wait for the next prompt when
control returns. The game checks `entry` again after each skit and
offers the eligible skit with the highest `order`. If you miss the
prompt, leave and re-enter the world map without reloading. For repeat
tests, reload a save from before entering the map with any competing
skits already watched.

Skits with an `exploration` trigger are checked periodically during free
movement.

## Change Lloyd's first subtitle

Open the script named by `skits/an-assassin/skit.jsonc`. Search for
`line_0000`. The `set_skit_subtitle` call uses this label to find the
text in the selected language's `messages32` table. Follow the
[door exercise](scripts.md#change-a-single-line) to make a local diff
in `workshop/stranger/localization/english/skits/an-assassin/scenario.messages.patch`.
Replace the placeholder after `-` with the complete `line_0000` declaration
from `localization/english/skits/an-assassin/scenario.messages` in your library.

```diff
--- a/localization/english/skits/an-assassin/scenario.messages
+++ b/localization/english/skits/an-assassin/scenario.messages
@@ -2 +2 @@
-<original line_0000 declaration>
+    line_0000 = u"Who was that stranger?\0";
```

```sh
./resonance --no-default-mods --mod workshop/stranger --save-directory local/modding-player
```

Select English text and play the skit. Watch the first subtitle and the
time it stays on screen. Changing the words leaves the voice, talking animation
and media waits intact. To refine the wording, edit the existing diff
and replay. Restart for edits to the title patch.

Keep the original timing instructions and voice cues in the shared script
when editing dialogue. A new skit can have its own
`skits/<name>/skit.jsonc` and scenario. Give it a way to run through a
notification or script, and select the media it needs.

## Repaint a portrait

The beginning of the script loads several poses for each character.
Follow Lloyd's neutral pose to `portraits/lloyd/neutral/portrait.jsonc`.
The imported owner uses `kind: "states"`, a 200 × 248 coordinate canvas
and `initial: "state-0005"`.

1. Prepare a visible test edit to a copy of the image referenced by
   `state-0005`. Preserve the alpha channel and use
   [KTX2 with linear transfer](interface.md#replace-pixels-while-keeping-the-layout).
2. Place the edited file at
   `workshop/stranger/portraits/lloyd/neutral/states/state-0005.ktx2`.
3. Restart, replay the skit and watch the eyes and mouth. If your change
   disappears during speech or a blink, check which other states the
   animation selects. Apply the corresponding edit to each required state.

A state is an assembled image. The `resting` file can be a base before
the eyes and mouth have been placed. Changing this shared pose affects
other skits using it too.

For your own layered portraits, a base and image patches share a canvas.
Tile positions use an eight-pixel grid. Keep each patch rectangle inside
the canvas, and use compatible formats and scales across images. Tracks
hold timed frames. A nonrepeating track holds its last frame. Consult
the [portrait reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#skit-portraits)
for full states, layers and the original request bindings.
