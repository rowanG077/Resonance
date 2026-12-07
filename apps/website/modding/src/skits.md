# Skits and portraits

A skit combines a sequence of timed actions with reusable portrait
artwork. Let's change the notification title and first spoken line of
**An Assassin** independently.
To start with a blank script and direct the cast yourself, try
[Just Like the Professor](just-like-the-professor.md).

## Preview a skit

Pass the skit key to play the conversation in a loop.

```sh
./resonance --no-default-mods --preview-skit skits/an-assassin
```

The preview uses a fresh New Game party, skips notification requirements
and leaves your saves untouched. Add `--mod workshop/stranger` after
creating the mod below. Use `--silent` to skip audio output.

| Key | Action |
| --- | --- |
| Space | Pause or resume |
| Left / Right | Pause and step back or forward one tick |
| I | Pause and list the current poses, animation recipes, cutout paths and positions in the terminal |
| Enter | Advance dialogue or confirm a choice |
| Up / Down | Select a reply |
| Backspace | Advance dialogue or cancel a choice when allowed |
| Home | Return to the start and clear recorded choices |
| R | Reload scripts, definitions and artwork. While paused, replay your inputs to the same tick. |
| Escape | Close the preview |

To try a different reply, step back to the choice and make a new
selection. While paused, each dialogue key advances one tick so you can see its effect.
Stepping stops the current audio. Resume to hear subsequent cues, or
press Home to hear the whole exchange. Use the game to test when
the notification appears and what happens after the skit ends.

## Change the notification title

Run `./resonance mod init workshop/stranger`, then save this as
`workshop/stranger/skits/an-assassin/skit.patch.sym`.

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

- The `party` check requires Lloyd and Colette in the formation.
- The `story_progress` range runs from `UnisonAttackTutorialComplete`
  (1403000) through `AifreadDepartureRumorHeard` (1502000), inclusive.
- Four `not` checks in the `all` group require Sheena to be out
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

To try the same prompt in [Moonlit Pass](fields.md), export the skit
into a separate mod.

```sh
./resonance mod init workshop/pass-skit
./resonance --no-default-mods assets export skits/an-assassin/skit.jsonc --to workshop/pass-skit
```

Open `workshop/pass-skit/skits/an-assassin/skit.jsonc`.
In `notification.condition.all`, replace `"sylvarant"` with
`{"fields": ["fields/moonlit-pass"]}`. Enable Moonlit Pass and your
new mod together. The story and party requirements still apply.

| Inside `notification` | Choices |
| --- | --- |
| `trigger` | `entry` for arrival or `exploration` for periodic checks during free movement |
| `condition` | Combine `all`, `any` and `not` with checks such as `flag`, `viewed`, `member`, `item` and `title`. Omit for an unconditional prompt. |

A `party` check names the characters required in the formation. A `fields`
check lists the maps where the skit can appear. For broader areas, use
`"any_field"`, `"overworld"`, `"sylvarant"` or `"tethe_alla"` as a condition.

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
./resonance --no-default-mods --mod workshop/stranger --preview-skit skits/an-assassin
```

Watch the first subtitle and the
time it stays on screen. Changing the words leaves the voice, talking animation
and media waits intact. To refine the wording, edit the existing diff
and press R.

Keep the timing instructions, voice cues and `speed` when editing
[translated lines](localization.md#translate-dialogue). Even a
[silent voice](audio.md#replace-one-voice) can time a wait.
To add a skit, give it a `skits/<name>/skit.jsonc`,
a scenario and a notification or script that starts it.
`bindings/skits.jsonc` maps original request numbers to skit keys.
New notifications need no entry there.

## Repaint a portrait

A pose uses ordinary KTX2 textures. The first entry in `images` is the
base. The other entries are cutouts that the animation copies onto it.
Press I in the preview when you see the frame you want. The terminal
shows the cutouts currently on each canvas. Their coordinates are the
ones you can pass to `portraits::layer`, even with higher-resolution art.

To see all the frames available for Lloyd's eyes, inspect his neutral
pose in the library.

```sh
./resonance --no-default-mods --check-mods portraits/lloyd/neutral/portrait.jsonc
```

Look under `portraits/lloyd/neutral/`. Lloyd's base is `base.ktx2`.
The eye frames are `cutout-0001.ktx2` and `cutout-0002.ktx2`. His mouth
uses `cutout-0003.ktx2` and `cutout-0004.ktx2`. Export the first eye
frame into the mod and decode it to PNG.

```sh
./resonance --no-default-mods assets export portraits/lloyd/neutral/cutout-0001.ktx2 --to workshop/stranger
./resonance-texture decode workshop/stranger/portraits/lloyd/neutral/cutout-0001.ktx2 --output eyes.png
```

Edit `eyes.png`, keeping its dimensions and alpha channel. Convert it
back to [BC7 with linear transfer](interface.md#replace-pixels-while-keeping-the-layout)
and check which mod supplies the texture.

```sh
./resonance-texture convert eyes.png --transfer linear --output workshop/stranger/portraits/lloyd/neutral/cutout-0001.ktx2
./resonance --no-default-mods --mod workshop/stranger --check-mods portraits/lloyd/neutral/cutout-0001.ktx2
```

The targeted check also compares the texture format and resolution scale
with the rest of the pose. Press R in the preview. The edit follows
Lloyd through every mouth movement
that uses this eye frame. Repaint the second eye frame the same way
to change his blink. A texture edit needs no changes to the portrait
definition, script or bindings.

## Make an imported portrait speak

Create `workshop/stranger/skits/lookout/skit.jsonc` with
`{"script":"skits/lookout/scene.sym"}`. Save this as `scene.sym`
beside it.

```text
script field;
use game::field;
use game::portraits;
use game::skits;

asset Lloyd: portraits::Portrait = "portraits/lloyd/neutral";

pub task entry() {
    let face = portraits::create(Lloyd, 320.0, 200.0);
    skits::subtitle("Did you hear that?");
    portraits::talking(face, true);
    await field::wait_ticks(120ticks);
    portraits::talking(face, false);
    await field::wait_ticks(90ticks);
}
```

```sh
./resonance --no-default-mods --mod workshop/stranger --preview-skit skits/lookout
```

Lloyd blinks automatically. Each actor has its own talking switch.
The switch animates the mouth of an imported pose with a mouth track.
The script supplies the words and timing separately.

To hold a particular mouth frame, use
`portraits::layer(face, "cutout-0003", 88, 176);`. A layer takes over
the imported animation at that position. The eyes keep moving. Call
`portraits::talking` again to hand the mouth back to its animation.

### Trace the original animation

The artwork and timeline are separate arguments to
[`create_portrait`](just-like-the-professor.md#make-the-first-exchange-play).
In `bindings/portraits.jsonc`, selector `851968` names
`portraits/lloyd/neutral`. In `bindings/portrait-tracks.jsonc`, timeline
`851968` uses recipe `0`. Its three tracks control the eyes, mouth and
body. A frame with `"image": 1` copies the second entry in `images`,
so preserve the order when editing an imported pose. In an imported
timeline, image zero copies from the current canvas. The named
`portraits::create` command selects the matching timeline automatically
when the pose has one original selector and a matching recipe.

## Animate a portrait

Create `portraits/scout/neutral/portrait.jsonc` in your mod. Name each
image so your tracks and scripts can refer to it. This pose blinks by
alternating two eye cutouts.

```json
{
  "images": [
    {"name": "face", "image": "portraits/scout/neutral/face.ktx2", "size": [200, 248]},
    {"name": "open", "image": "portraits/scout/neutral/open.ktx2", "size": [80, 24]},
    {"name": "closed", "image": "portraits/scout/neutral/closed.ktx2", "size": [80, 24]}
  ],
  "tracks": {
    "blink": {
      "repeat": true,
      "frames": [
        {"duration_ticks": 180, "layer": {"image": "open", "position": [64, 128]}},
        {"duration_ticks": 8, "layer": {"image": "closed", "position": [64, 128]}}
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
`layer` to keep the canvas unchanged. With `repeat` off, the last
frame stays visible. End a one-shot blink on open eyes. Starting another
named track replaces the current named track. Placing a cutout with
`portraits::layer` leaves the named track running.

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

Put the entry task first, with no arguments or return value. A skit can
show subtitles, play audio, move portraits and ask a question with
`field::choose`. Start battles, open menus or change maps in the calling
event after the skit finishes. Run `--check-mods` to catch unavailable
operations in the entry task and its helpers. Preview and gameplay run
the same check before playback.

Reload `skits/an-assassin` in the preview. Look for two blinks
in 400 ticks. Remove the `skit.script` assignment to restore
the dialogue and the original numbered timelines.
