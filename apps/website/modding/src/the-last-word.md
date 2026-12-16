# Write an original party skit

Colette bumps into something in a room full of bells and apologizes.
The room apologizes back. Play **The Last Word** in
[the Glass Choir](martel-chamber.md) to see how to get a laugh out of
a subtitle, a change of expression and a little silence.

![Genis explains the echo while Kratos keeps his eyes closed](images/the-last-word.png)

The complete [skit project](https://github.com/rowanG077/Resonance/tree/main/mods/martel-chamber/skits/martel-chamber-wrong-turn)
lives in the same mod as the room. Keep it there. The notification refers
to the new field by key. To follow along, edit a working copy of the
**whole mod**, including its field files.

## Offer the conversation

Start with [`skits/martel-chamber-wrong-turn/skit.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/skits/martel-chamber-wrong-turn/skit.jsonc).
This is the whole document.

```json
{{#include ../../../../mods/martel-chamber/skits/martel-chamber-wrong-turn/skit.jsonc}}
```

The room handles the mandatory arrival scene. Once free control returns,
the skit system evaluates `entry` notifications. This one requires the four
speakers in the formation, a matching field and a save that hasn't seen
it. The player can ignore the prompt and finish the room.

When several skits qualify at the same time, only the one with the
highest `order` gets the prompt. `order` doesn't allocate an ID or put
this conversation in the replay list.

If another skit appears first, watch it and check again when control
returns. The game checks `entry` notifications again after a skit ends.
You have up to 30 seconds of free control to use the prompt. If you miss
it, reload a save from before taking the temple teleporter.

The original temple scripts need no reference to this skit. To move it
to another room, change
`notification.location.field` and check who is travelling together there.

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
    native::create_portrait(characters::CharacterId::Colette, skits::PortraitId::ColetteWorried,
        320, 200, 150, 186, 0, 255, 255, 255, 255, 12, skits::PortraitId::ColetteWorried);
    native::yield_command(scenario::WaitCondition::Ticks, 18);

    native::set_skit_subtitle(characters::CharacterId::Colette, -1, u16(sorry));
    native::set_portrait_talking(characters::CharacterId::Colette, skits::PortraitTalkMode::Exclusive);
    native::yield_command(scenario::WaitCondition::Ticks, 75);

    native::set_portrait_talking(characters::CharacterId::Colette, skits::PortraitTalkMode::StopAll);
    native::set_skit_subtitle(characters::CharacterId::Colette, -1, u16(echo));
    native::yield_command(scenario::WaitCondition::Ticks, 72);
    end;
}

auxiliary:
messages32 {
    sorry = j"Oh! I'm sorry!\0";
    echo = j"...sorry...\0";
}
```

`create_portrait` uses several numbers. Read the arguments in groups.

| Arguments | Role in this shot |
| --- | --- |
| Colette, ColetteWorried | Choose the speaker slot and the artwork to put in it. |
| 320, 200 | Center the portrait horizontally and leave room for the subtitles. |
| 150, 186, 0 | Draw at this width and height with zero rotation. |
| 255, 255, 255, 255 | Keep the original colors and full opacity. |
| 12, ColetteWorried | Fade in over 12 ticks and use the matching imported facial animation. |

Find the poses in `scripts/std/skits.sym`. The two uses of
`ColetteWorried` select the image and its animation separately. In
particular, changing only the image can leave the old eyes or mouth.
See [portraits](skits.md#repaint-a-portrait) to supply your own art.

The subtitle stays visible until you replace it or the skit ends.
`Exclusive` gives one portrait the speaking animation. `StopAll` leaves
every mouth still for the echo. The reader supplies the sound in their
head. This example has no voice recordings. Its clock uses about 60
updates per second, so the opening reply lasts a little over a second.
A wait for a voice to finish would require you to actually play one.

## Build the punch line

Restore the full script. Read its `messages32` block from top to bottom,
then look up each label inside `entry`.

1. Space the four portraits across the screen at 85, 241, 399 and 555.
   Colette starts worried. Switch to her surprised portrait when she
   responds to the echo. Remove the old portrait with `despawn_actor`
   before creating the new one in the same slot.
2. Genis gets the matter-of-fact explanation. Switch to
   `GenisHalfLidded` before he speaks. Colette knows it's an echo. She
   just can't bear to leave an apology unanswered.
3. Lloyd tries to help. Grow his portrait to 108 percent over six ticks
   when he shouts, then bring it back to 100. Let the room reply again.
4. Kratos has kept his eyes closed through the exchange. Open them when
   he finally speaks. Leave a beat before Lloyd's embarrassed response.
   Reuse the opening `echo` label for the final line.

Try removing the pause before Lloyd's last line. Play both versions and
listen for the rhythm as you read. If a line wraps awkwardly, move the
`\n` in its message or shorten the words. A longer wait won't change
the available space.

## Check the trigger and the ending

With the original project enabled, keep a separate test save from before
the temple teleporter.

```sh
./resonance --no-default-mods --mod mods/martel-chamber --check-mods skits/martel-chamber-wrong-turn/skit.jsonc
./resonance --no-default-mods --mod mods/martel-chamber --save-directory local/modding-player
```

Substitute the directory of your working copy when testing your edits.
After the arrival dialogue, use the skit prompt. The button still works
with **Customize → Skit Title** off. Watch the return to the room after
the last echo. You should still have control, the bell stands should still
work, and the same party shouldn't get the prompt again
on the next visit after viewing it. To rehearse the opening again, reload
the earlier save. Script edits take effect on the next playback. Restart
after changing the notification document.
