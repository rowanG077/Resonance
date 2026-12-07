# Write an original party skit

What would Professor Raine do if she saw a fountain from the ancient
world that still worked? Ask her little brother. In **Just Like the
Professor**, Genis does an impression of his sister, Colette joins in
and Lloyd has a hard time figuring out who's still playing.

The complete [skit project](https://github.com/rowanG077/Resonance/tree/main/mods/martel-chamber/skits/martel-chamber-impressions)
lives in the same mod as [the Glass Choir](martel-chamber.md). Keep it there. The notification refers
to the new field by key. To follow along, edit a working copy of the
**whole mod**, including its field files.

## Offer the conversation

Start with [`skits/martel-chamber-impressions/skit.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/skits/martel-chamber-impressions/skit.jsonc).
This is the whole document.

```json
{{#include ../../../../mods/martel-chamber/skits/martel-chamber-impressions/skit.jsonc}}
```

The room handles the mandatory arrival scene. Once free control returns,
the skit system evaluates `entry` notifications. This one requires the four
speakers in the formation, a matching field and a save that hasn't seen
it. The two endpoints of `story` are inclusive. Both are `108000`,
the stage after the ring door opens and before Colette receives the
oracle. That's when Lloyd and Genis are supposed to be in school.
Players can skip the conversation and still finish the room.

When several skits qualify at the same time, only the one with the
highest `order` gets the prompt. `order` doesn't allocate an ID or put
this conversation in the replay list.

If another skit appears first, watch it and check again when control
returns. The game checks `entry` notifications again after a skit ends.
You have up to 30 seconds of free control to use the prompt. If you miss
it, reload a save from before taking the temple teleporter.

The original temple scripts need no reference to this skit. To move it
to another room, change the `fields` list under `notification.condition.all`
and check who is travelling together there.

## Make the first exchange play

The new `scenario.sym` is a `script scenario;` module. Its entry task
directs the four portraits and its `auxiliary` label points at the message
table. Start with one speaker. You can try this shorter **complete** script
in your working copy before opening the full version.

```text
script scenario;
use std::characters;
use std::scenario;
use std::skits;

events {
    entry entry;
    auxiliary auxiliary;
}

pub task entry() {
    native::create_portrait(characters::CharacterId::Colette, skits::PortraitId::ColetteSmiling,
        320, 200, 150, 186, 0, 255, 255, 255, 255, 12, skits::PortraitId::ColetteSmiling);
    native::yield_command(scenario::WaitCondition::Ticks, 18);

    native::set_skit_subtitle(characters::CharacterId::Colette, -1, u16(wish));
    native::set_portrait_talking(characters::CharacterId::Colette, skits::PortraitTalkMode::Exclusive);
    native::yield_command(scenario::WaitCondition::Ticks, 150);
    native::set_portrait_talking(characters::CharacterId::Colette, skits::PortraitTalkMode::StopAll);
    native::yield_command(scenario::WaitCondition::Ticks, 18);
    end;
}

auxiliary:
messages32 {
    wish = j"Oh, I wish Professor Raine\ncould see this!\0";
}
```

`create_portrait` uses several numbers. Read the arguments in groups.

| Arguments | Role in this shot |
| --- | --- |
| Colette, ColetteSmiling | Choose the speaker slot and the artwork to put in it. |
| 320, 200 | Center the portrait horizontally and leave room for the subtitles. |
| 150, 186, 0 | Draw at this width and height with zero rotation. |
| 255, 255, 255, 255 | Keep the original colors and full opacity. |
| 12, ColetteSmiling | Fade in over 12 ticks and use the matching imported facial animation. |

Find the poses in `scripts/std/skits.sym`. The two uses of
`ColetteSmiling` select the image and its animation separately. In
particular, changing only the image can leave the old eyes or mouth.
See [portraits](skits.md#repaint-a-portrait) to supply your own art.

The subtitle stays visible until you replace it or the skit ends.
`Exclusive` gives one portrait the speaking animation. `StopAll` leaves
every mouth still while a line lingers on screen. This example has
no voice recordings. At about 60 updates per second, Colette speaks
for two and a half seconds, then pauses for a beat.

## Give the impression a rhythm

Restore the [full script](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/skits/martel-chamber-impressions/scenario.sym).
Read its `messages32` block aloud. Each time someone borrows Raine's
voice, find the portrait change just above that line in `entry`.

1. Genis starts smiling. Switch to `GenisHopeful` for `fountain`. Use
   `despawn_actor` to remove the old portrait, then create the new
   one at the same spot. Grow it to 108 percent over six ticks and
   bring it back to 100 when he finishes.
2. Colette copies his timing for `notebook`. By now, a reader can
   recognize an impression even without hearing a voice. Give Genis
   his own expression back for `protest`. It sounds as if his sister
   has sent him running for her notes before.
3. Genis tries it on Lloyd. Bring back the same zoom for `hands_off`.
   Wait until after Lloyd answers to show `GenisHalfLidded`.
4. Kratos has kept his eyes closed through all of this. When he
   speaks, open them and keep his portrait perfectly still. Switch
   Genis to `GenisWorried` while Lloyd is laughing. The audience gets
   one line to figure out what Genis has realized.

Try removing the 24-tick pause after `praise`. Then put it back and
try cutting the boys' silent reaction at the end. Which change makes
the exchange feel rushed? If a line wraps awkwardly, move the `\n`
in its message or shorten the words. A longer wait won't change
the available space.

## Check the trigger and the ending

To rehearse the timing without a save, [preview the skit](skits.md#preview-a-skit).

```sh
./resonance --no-default-mods --mod mods/martel-chamber --preview-skit skits/martel-chamber-impressions
```

With the original project enabled, keep a separate test save from before
the temple teleporter.

```sh
./resonance --no-default-mods --mod mods/martel-chamber --check-mods skits/martel-chamber-impressions/skit.jsonc
./resonance --no-default-mods --mod mods/martel-chamber --save-directory local/modding-player
```

Substitute the directory of your working copy when testing your edits.
After the arrival dialogue, use the skit prompt. The button still works
with **Customize → Skit Title** off. Watch the return to the room after
the boys' reaction. Check that you can walk and operate the pillars.
Re-enter the chamber and check that the prompt stays gone.
To rehearse the opening again, reload
the earlier save. Script edits take effect on the next playback. Restart
after changing the notification document.
