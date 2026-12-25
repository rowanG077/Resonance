# Skits and portraits

A skit combines a sequence of timed actions with reusable portrait
artwork. Let's change the notification title and first spoken line of
**An Assassin** independently.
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

## Choose when a skit appears

To try the same prompt in [Moonlit Pass](fields.md), copy
`skits/an-assassin/skit.jsonc` into a separate mod at the same path.
In `notification`, replace `"location": "sylvarant"` with
`"location": {"field": "fields/moonlit-pass"}`. Enable Moonlit Pass
and your new mod together. The story and party requirements still apply.

| Inside `notification` | Choices |
| --- | --- |
| `trigger` | `entry` for arrival or `exploration` for periodic checks during free movement |
| `location` | A `field` key, a `fields` array of keys, `"any_field"`, `"overworld"`, `"sylvarant"` or `"tethe_alla"`. Omit for anywhere. |
| `condition` | Combine `all`, `any` and `not` with checks such as `flag`, `viewed`, `member`, `item` and `title`. |

Use `range` with a `min`, a `max` or both to test story progress,
level, time or affinity rank. For `affinity_rank`, list the comparison
group in `among`, including each character exactly once. Ranks start
at 1. The earlier name wins ties.

A notification needs a nonempty `title` of up to 80 characters. The
skit's key breaks ties in `order`. Set `replay_order` separately to
include it in the Katz' Village replay list. Skipping requires both
`allow_skip` (true by default) and a playback request that permits it.

Return to `workshop/stranger` for the subtitle edit.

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

Keep the timing instructions, voice cues and `media.speed` when editing
[translated lines](localization.md#translate-dialogue). Even a
[silent voice](audio.md#replace-one-voice) can time a wait.
To add a skit, give it a `skits/<name>/skit.jsonc`,
a scenario and a notification or script that starts it.
`bindings/skits.jsonc` maps original request numbers to skit keys.
New notifications need no entry there.

## Repaint a portrait

The beginning of the script loads several poses for each character.
Follow Lloyd's neutral pose to `portraits/lloyd/neutral/portrait.jsonc`.
The imported portrait uses `kind: "states"`, a 200 × 248 coordinate canvas
and `initial: "state-0005"`.

1. Prepare a visible test edit to a copy of the image referenced by
   `state-0005`. Preserve the alpha channel and use
   [KTX2 with linear transfer](interface.md#replace-pixels-while-keeping-the-layout).
2. Place the edited file at
   `workshop/stranger/portraits/lloyd/neutral/states/state-0005.ktx2`.
3. Restart, replay the skit and watch the eyes and mouth. If your change
   disappears during speech or a blink, check which other states the
   animation selects. Apply the corresponding edit to each required state.

A state is an assembled image. Start with `initial` to see the face
as it first appears. The `resting` file can be a base before the eyes
and mouth have been placed. Changing this shared pose affects other
skits using it too. A repaint needs no metadata or binding edits.

### Trace the original expression

If a new face keeps the old mouth, check **both** the image and timeline
in [`create_portrait`](just-like-the-professor.md#make-the-first-exchange-play).
Follow the requests through these files under `bindings/`.

| File | What to look for |
| --- | --- |
| `portraits.jsonc` | Lloyd's selector `851968` names `portraits/lloyd/neutral`. |
| `portrait-tracks.jsonc` | Timeline `851968` uses recipe `0`. It controls eye, mouth and body frames. |
| `portrait-copies.jsonc` | Known combinations use the matching full state. Other tile copies still use the original cutouts. |

Check the script's talking and expression commands as well. A pose's
filename alone won't tell you which animation is playing.

## Animate a portrait

For your own pose, choose one representation in
`portraits/<character>/<pose>/portrait.jsonc`.

- **`states`** uses a canvas `size`, an `initial` name and a `states` map
  from names to complete KTX2 files. A frame can select a whole image
  with `"action": {"state": "eyes-closed"}`.
- **`layered`** names a `base` from the `images` map. Each entry gives
  an `image` path and coordinate `size`. Use a new pose key for this
  format. Poses with original copy bindings require full states.

For example, a layered pose at `portraits/scout/neutral/portrait.jsonc`
can define a blink with two patches for the eyes.

```json
{
  "kind": "layered",
  "base": "face",
  "images": {
    "face": {"image": "portraits/scout/neutral/face.ktx2", "size": [200, 248]},
    "open": {"image": "portraits/scout/neutral/open.ktx2", "size": [80, 24]},
    "closed": {"image": "portraits/scout/neutral/closed.ktx2", "size": [80, 24]}
  },
  "tracks": {
    "blink": {
      "repeat": true,
      "frames": [
        {"duration_ticks": 180, "action": {"layer": {"image": "open", "position": [64, 128]}}},
        {"duration_ticks": 8, "action": {"layer": {"image": "closed", "position": [64, 128]}}}
      ]
    }
  }
}
```

Use multiples of eight for layer sizes and positions. Check the whole
rectangle against the base canvas. At `[64, 128]` on a 200 × 248 canvas,
the patch can be at most 136 × 120. Keep the same texture format and
whole-number resolution scale across the base and patches.

Frames run in order. Each needs a positive `duration_ticks`. Omit
`action` to keep the canvas unchanged. With `repeat` off, the last
frame stays visible. End a one-shot blink on open eyes.

### Try the blink

Put the portrait and its three KTX2 files in `workshop/stranger`.
In your title patch, add `skit.script = "skits/an-assassin/blink.sym";`
before `return skit;`. Save this short test as
`workshop/stranger/skits/an-assassin/blink.sym`. A `script field;` task
can play a named track directly inside a skit.

```text
script field;
use game::field;
use game::portraits;

asset Scout: portraits::Portrait = "portraits/scout/neutral";

pub task entry() {
    let face = portraits::create(Scout, 320.0, 200.0);
    portraits::track(face, "blink");
    await field::wait_ticks(400ticks);
}
```

Restart and play the skit from the same save. Look for two blinks
before control returns. Remove the `skit.script` assignment to restore
the dialogue and the original numbered timelines.
