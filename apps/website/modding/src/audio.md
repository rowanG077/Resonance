# Music, voices and sound effects

First change a sound you can hear at the title screen. Then give one fight
its own track. Both exercises change what requests the sound. This leaves
the original recording available everywhere else.

## Change the menu cursor sound

Run `./resonance mod init workshop/chime`, then create
`workshop/chime/audio/menu.patch.sym`.

```text
script assets;
use assets::MenuAudio;

pub fn patch(original: MenuAudio) -> MenuAudio {
    let mut menu = original;
    menu.cues.navigate = original.cues.confirm;
    return menu;
}
```

```sh
./resonance --no-default-mods --mod workshop/chime --check-mods audio/menu.jsonc
./resonance --no-default-mods --mod workshop/chime --save-directory local/modding-player --skip-intro
```

Both `navigate` and `confirm` should now resolve to
`audio/sounds/effects/confirm`. Move the title menu selection and listen.
The Haste spell still requests `audio/sounds/effects/navigate` directly.
Replacing the underlying sound itself would also affect Haste.

To use an original recording, export a short mono or stereo 16-bit FLAC
at 8–192 kHz with a declared total frame count. Save it as
`workshop/chime/audio/sounds/chime/cursor/tap.flac`. In the same directory
create `sound.jsonc`.

```json
{
  "kind": "effect",
  "file": "audio/sounds/chime/cursor/tap.flac"
}
```

In the patch replace `original.cues.confirm` with
`"audio/sounds/chime/cursor"`. Restart to pick up the new files.

Add [playback settings](#wave-recipes) to this same file to control gain,
looping and variations. For a [programmed effect](#programmed-effects),
replacing a sample preserves its instructions, waits and fades. To replace
the whole program with one recording, use the two fields shown above.

For a one-file replacement, follow the Steam sound's `file` to the
[named recording](resources.md#replace-one-media-member).
For example, to replace `audio/sounds/effects#navigate`, put your FLAC at
`media/audio/sounds/effects/navigate.flac` in your mod. Every use of that
recording follows the change, including Haste. Other names stay independent
even when the originals share storage. Keep any loop points within the
length of your recording.

## Score the first Sheena battle

Run the Ossa Duel example and start the first Sheena fight on Ossa Trail.

```sh
./resonance --no-default-mods --mod mods/ossa-duel --save-directory local/modding-player
```

You should hear **Quickstep**.
`mods/ossa-duel/audio/music/ossa-duel/quickstep/music.jsonc` defines the track.

```json
{
  "file": "audio/music/ossa-duel/quickstep/music.flac"
}
```

The diff in `mods/ossa-duel/fields/ossa-trail-0350/scenario.sym.patch`
sets `music_id` for the first Sheena battle to
`"audio/music/ossa-duel/quickstep"`. The script names the **music key**,
while the entry names the **recording file**. Other battles
and the music player can still use Fatalize. To replace the recording for
every use of Fatalize instead, run `./resonance mod init workshop/track`
and put your file at `workshop/track/audio/music/fatalize.flac`. Restart playback
to hear the new file. A track already playing keeps its original file open.

Give a new track both a `music.jsonc` and a place that requests its key.
`bindings/music.jsonc` redirects existing numbered song requests. Calls
that name a music key directly keep using that key.

## Loop your own music

Copy the Ossa Duel folder to `workshop/duel`. Replace its Quickstep FLAC
with your own track and launch with just this copy. Music supports mono or
stereo, 16-bit FLAC, 8–192 kHz, with a declared total frame count and up
to one hour of audio.

For a 48 kHz recording with two seconds of introduction and an eight-second
loop, put these Vorbis comments in the FLAC. The file needs at least
480,000 sample frames.

```text
LOOPSTART=96000
LOOPEND=480000
```

Frame numbers start at zero and the end is exclusive. One stereo frame
contains both channels, so the calculation is still 48,000 frames per
second. The introduction plays once. There is no automatic crossfade.
Listen across at least two loop boundaries. Omit both tags to play the
track once.

## Replace one voice

On Steam, open
`localization/english/fields/ossa-trail-0350/scenario.messages`.
Sheena's voice cue in `line_0019` requests recording 152 from
`EventScenes021Through030`. Find `line-0152` under `audio.speech` in
`fields/ossa-trail-0350/field.jsonc` and follow its key to
`audio/sounds/speech/sce-021-030/line-0152/sound.jsonc`.
Use `--check-mods` with that document path to read one entry from a
[collection of voices](resources.md#group-definitions-in-a-collection).

```json
{
  "kind": "voice",
  "source": "audio/sounds/speech/sce-021-030#line-0152"
}
```

Run `./resonance mod init workshop/voices`. Choose where to put your
recording inside the mod. Steam supplies English as the base recording
and Japanese as a localized take of the same member.

| Replace | File in your mod |
| --- | --- |
| All audio languages | `media/audio/sounds/speech/sce-021-030/line-0152.flac` |
| English only | `localization/english/media/audio/sounds/speech/sce-021-030/line-0152.flac` |
| Japanese only | `localization/japanese/media/audio/sounds/speech/sce-021-030/line-0152.flac` |

Use **mono or stereo 16-bit FLAC at 8–96 kHz** with a
declared length of 1–32,000,000 frames. Voices use this range for both
the recording and the playback clock. For a 192 kHz recording, resample
to 48 kHz before exporting. Changing the header or setting `sample_rate`
alone changes the pitch and duration. Check the English and Japanese
selections separately.

```sh
./resonance --no-default-mods --mod workshop/voices --check-mods "audio/sounds/speech/sce-021-030#line-0152"
./resonance --no-default-mods --mod workshop/voices --check-mods "localization/japanese/audio/sounds/speech/sce-021-030#line-0152"
```

Replay the encounter with **Audio Language** set to English, then Japanese.
Listen for the next line to start. Dialogue can wait until the game has
played the recorded frames, so trimming even a silent tail can change the
timing.

Imported silent lines have names too. Supply a FLAC the same way to
give one a voice. To try a two-second pause, put this definition at
`audio/sounds/speech/sce-021-030/line-0152/sound.jsonc`
in your mod.

```json
{
  "kind": "voice",
  "source": { "silence": { "frames": 96000, "sample_rate": 48000, "channels": 1 } }
}
```

For other lines, check the **playback rate** before exporting. A
`sample_rate` on the voice overrides the FLAC or silence rate. A rate
in the field's `audio.speech_rates` or in `battle/audio.jsonc` under
`speech_rates` takes precedence for that use. The keys are sound names
and the values are rates in Hz. To change one field line, move its key
from the `audio.speech` list into the rate map, for example
`"speech_rates": { "audio/sounds/speech/sce-021-030/line-0152": 32028 }`.
Resample to that rate to
preserve pitch and speed. For example, two seconds at 32,028 Hz take
64,056 frames. In [skits](skits.md), `speed` scales the playback
rate and defaults to 1. A skit running at `1.000875` plays a 48 kHz
recording at 48,042 Hz. The same speed would push a 96 kHz recording
above the playback limit.

### Choose the right sound

| Request | What to supply |
| --- | --- |
| Menu cue, field effect or `bindings/sounds.jsonc` entry | A sound with `kind` set to `effect`, `synthesized` or `silence`. |
| Battle action voice | Any sound, including a recorded `voice`. A program keeps its own timing. |
| Recorded stream, `bindings/voices.jsonc` entry or speech with a rate override | A `voice` with a FLAC or silent source. |

Effects and voices have separate numbered bindings. Follow the selector
to its key before editing. Several selectors can share a recording, and
redirecting one leaves direct requests for the old key intact. All dubs
share `bindings/voices.jsonc`. English skits use timed
silence where Japanese skits play recordings. See [Add a dub](localization.md#add-a-dub)
to supply another voice track.

## Wave recipes

To vary the cursor sound, add two more takes, `soft.flac` and `bright.flac`,
alongside `tap.flac`. Edit the chime's `sound.jsonc` as shown here.

```json
{
  "kind": "effect",
  "file": "audio/sounds/chime/cursor/tap.flac",
  "alternatives": [
    { "chance_percent": 34, "audio": "audio/sounds/chime/cursor/soft.flac" },
    { "chance_percent": 51, "audio": "audio/sounds/chime/cursor/bright.flac" }
  ],
  "gain": 0.8,
  "sends": [0.2, 0],
  "release_ms": 5
}
```

Move the cursor repeatedly. Each play has a 34% chance of selecting
`soft`. If that fails, a fresh roll selects `bright` 51% of the time.
The rest play `tap`, giving the three takes roughly equal odds. The
mixer rolls independently of gameplay and keeps its choice through all
loops. Omit `alternatives` for one recording. Use up to 255 alternatives
with integer chances from 1 to 99. All takes together can contain at most
16 million decoded samples, counting both channels of a stereo file.

| Setting | How it affects every take |
| --- | --- |
| `gain` | Multiplies the level by 0–4. The default is 1. The caller still controls volume. |
| `sends` | Amount sent to reverb buses A and B, each 0–1. Defaults to `[0, 0]`. Leave `reverbs` out so shared effects inherit the scene's presets. |
| `release_ms` | Fade when stopped, 0–5,000 ms. Defaults to 5 ms. Loop boundaries remain unchanged. |
| `start_centered` | Set to `true` to start at center pan, preserving both stereo channels. Distance still affects volume and later pan commands still work. Defaults to `false`. |

For a sustained effect, choose a caller that stops the sound. Add
`"loop": {"start_frame": 12000, "end_frame": 48000}` to play the first
12,000 frames once, then repeat frames 12,000 through 47,999. The range
must fit every take. Effects read the loop from the recipe, even when
the FLAC also has loop tags. Omit `loop` for one play.

To mute an effect while preserving its duration, put a silence clock in `sound.jsonc`.
For example, `{"kind":"silence","frames":320,"sample_rate":32000}`
lasts 10 ms. Silent effects accept 1–8,000,000 frames at 8–192 kHz.

## Programmed effects

Set `kind` in `sound.jsonc` to `synthesized` to run a program.
Programs need the shared tables in `audio/synthesis.jsonc`.
The base Steam import uses recordings and omits those tables. Use a
[wave recipe](#wave-recipes) if your library lacks them.

To edit an existing program, start with the recipe's `voices`. In this
example, group 1 starts program 88.

```json
{
  "kind": "synthesized",
  "voices": [{ "group": 1, "notes": [{ "program": 88 }] }],
  "programs": {
    "88": [
      { "operation": "start_sample", "sample": 2 },
      { "operation": "wait", "sample_end": true },
      { "operation": "end" }
    ]
  },
  "samples": { "2": { "path": "audio/sounds/chime/cursor/tap.flac" } }
}
```

Use a **mono** 16-bit FLAC at 8,000–65,535 Hz for this instrument. The
sample's `key` sets its root note and defaults to 60. For a loop, preserve
`loop_start`, `loop_length` and the extra audio at the end of the file.
The last `loop_length` frames supply the repeats after the first pass.
A silent instrument uses `silence` with `frames` and `sample_rate` in
place of `path`. Include the repeat frames in its count.

The group shares voice limits across plays. The default channel is 0.
Each note defaults to `key` 60, `velocity` 127, `pan` 64, `priority` 10
and `max_voices` 255. Try changing the note's `key` to 72 to hear it
an octave higher without changing the sample.

A program number can also point to
`audio/effects/programs/<name>/program.jsonc` in place of its instruction
array. That file supplies `instructions` and its own `samples`. It cannot
include another shared program. Program and sample numbers are local to
the cue. Give a copied sample a fresh number and update its instructions
if you need different pitch, loops or audio. Conflicting definitions of
one sample number are rejected. Replacing a shared program or sample
file changes every cue that uses it.

### Instruction units

Preserve instruction order, jump targets, repeated events, random tests
and release behavior when editing a program. In the example, `wait` has
no time limit and ends when the sample finishes. Setting `milliseconds`
to zero would skip the wait.

| Setting | Unit or calculation |
| --- | --- |
| `milliseconds`, `wait_ms`, `period_ms`, ordinary envelope attack, decay and release | Milliseconds. |
| `beat_wait.ticks`, `duration_ticks` | 384 ticks per quarter note. Effects start at 120 BPM. Each beat wait uses the tempo when issued. |
| `set_volume.factor`, `fade_volume.factor` | Divide by 127 for set and 128 for fade. Offsets use levels 0–127. |
| `scale_volume.factor` | Integer `((volume >> 5) * factor) >> 7`. A factor of 4096 preserves the level apart from rounding. |
| `select_control.scale` | Signed 16.16 gain. Shift the product right 16, clamp to −8192…8191 and add 8192. |
| Vibrato and pitch envelope `depth_8` | 256 units per semitone. |
| `pitch_sweep.period` | Steps of 16 ms. Total change is `step_hz * period`. Zero disables the sweep. |
| Envelope sustain | Linear 0–32,767 for ordinary envelopes. DLS uses logarithmic attenuation levels 0–193. |
| DLS timecents and scales | Signed 16.16. Seconds equal `2^((timecents / 65536) / 1200)`. −2147483648 means immediate time or no scaling, depending on the field. |
| `set_age`, `add_age` | Voice allocation preference from 0 to 65,535 or a signed change. Starts at 60,000 with a 7,500 ms period. |
| `random_branch.minimum` | Branch when a random byte reaches or exceeds this value. Probability is `(256 - minimum) / 256`. |

## Mixing and reverb

To change the live effects bus when a track starts, add a `reverb`
preset to its `music.jsonc`. For example, try this on Quickstep.

```json
{
  "file": "audio/music/ossa-duel/quickstep/music.flac",
  "reverb": {
    "coloration": 0.8, "mix": 0.7, "decay_seconds": 3.6,
    "damping": 0.6, "predelay_seconds": 0.08
  }
}
```

Omitting `reverb` leaves the current preset in place. Any reverb already
in the recording remains audible. Use 0–1 for coloration, mix and damping,
0.01–10 seconds for decay and 0–0.1 seconds for predelay.

In `audio/mix.jsonc`, `field_reverbs` and `battle_reverbs` select named
presets from `reverbs` for `auxiliary_a` and `auxiliary_b`. The same
file sets `voice_gains` and `music_gains`. Each curve needs 128 values
starting at 0 and ending at 1. Consecutive values may stay equal or rise.
In fields, on the overworld and in battles, track fades and scripted
music volume fades follow `music_gains` up to the player's Music setting.
Setting Music to zero mutes the recording.
Steam supplies a separate `battle_voice_gains` curve. Omit it to use
`voice_gains` everywhere.

The optional `scene_mix` in `battle/audio.jsonc` lowers levels during
martial and spell scenes. Steam fades music to 75% of the current level
over 750 ms and back when the last scene ends. It caps other actors'
voices at 50%, preserving quieter lines. Adjust `music_percent` and
`other_voice_percent` from 0 to 100 and set `fade_ms` in milliseconds.
Omit `scene_mix` to leave levels unchanged. Test overlapping attacks
and listen to the transition back to normal play.

### Keep battle voices closer to center

Put this in `battle/audio.patch.jsonc` in your mod to narrow the stereo
range of positioned voices. Use `effect_spatial` for battle effects.

```json
{ "voice_spatial": { "min_pan": 48, "max_pan": 80 } }
```

Pan runs from 0 (left) through 64 (center) to 127 (right). A sound at
`origin_x` uses `center_pan`, which must lie between the two limits.
Steam places the origin at 320 on a 640-pixel screen. Sounds without
a position stay centered.

`pixels_per_pan_step` sets how far a sound moves across the screen
for one step of pan. It also sets the volume drop at the edges, capped
at 10%. Steam uses 10 for voices and 5 for effects, so at either edge
voices play at 90% volume and effects at 95%.
