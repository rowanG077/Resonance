# Music, voices and sound effects

First change a sound you can hear at the title screen. Then give one fight
its own track. Both exercises change what requests the sound. This leaves
the original recording available everywhere else.

## Change the menu cursor sound

Create `workshop/chime/audio/menu.patch.sym`.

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

An effect can also point at a `recipe.jsonc`. For instance, the original
navigate recipe plays a sample through a sequence of instructions, waits
and fades. Changing a sample preserves that program. Directing `file` to
a FLAC replaces the sound produced by the whole program.

## Score the first Sheena battle

Run the Ossa Duel example and start the first Sheena fight on Ossa Trail.

```sh
./resonance --no-default-mods --mod mods/ossa-duel --save-directory local/modding-player
```

You should hear **Quickstep**. Inspect the example's two points of contact.
`mods/ossa-duel/audio/music/ossa-duel/quickstep/music.jsonc` defines the track.

```json
{
  "file": "audio/music/ossa-duel/quickstep/music.flac"
}
```

`mods/ossa-duel/fields/ossa-trail-0350/scenario.sym.patch` selects the track.
This is the entire diff.

```diff
--- a/fields/ossa-trail-0350/scenario.sym
+++ b/fields/ossa-trail-0350/scenario.sym
@@ -1018,4 +1018,4 @@
             formation_id: battle::FormationId::ClumsyAssassinAndGuardianWind,
             arena_id: battle::ArenaId::OssaTrail1,
             defeat_flags: battle::BattleDefeatPolicy::GameOver,
-            music_id: music::MusicId::Fatalize,
+            music_id: "audio/music/ossa-duel/quickstep",
```

The three context lines identify the right encounter. The script names the
**music key**, while the entry names the **recording file**. Other battles
and the music player can still use Fatalize. To replace the recording for
every use of Fatalize instead, supply your own file at
`audio/music/fatalize/music.flac` under a new mod root.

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

The end is exclusive. One stereo frame contains both channels, so the
calculation is still 48,000 frames per second. The introduction plays once.
There is no automatic crossfade. Listen across at least two loop boundaries.
Omit both tags to play the track once. A `reverb` preset on a music entry
changes the live effects bus. It won't remove reverb already in a recording.

## Replace one voice

Open `audio/sounds/speech/events/sheena-on-ossa-trail/lloyd-029/sound.jsonc`
in your library. It declares `kind` as `voice` and names `voice.flac` in
`source`. Voices accept mono or stereo 16-bit FLAC at 8–96 kHz.

Find `lloyd-029` under `audio.speech` in `fields/ossa-trail-0350/field.jsonc`.
This group overrides the playback rate for every line it lists. Resample
your recording to **32,028 Hz** before exporting it so it plays at the
intended pitch and speed. Put `voice.flac` at the same library-relative
path under your mod. Replay the event and listen for the dialogue
advancing to the next line.

Voice duration can determine when dialogue finishes. The group's
`sample_rate` also applies to silence, so two seconds here require
64,056 frames. To try that pause, put this `sound.jsonc` next to
`voice.flac` in your mod.

```json
{
  "kind": "voice",
  "source": { "silence": { "frames": 64056, "sample_rate": 32028, "channels": 1 } }
}
```

The [audio reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#music-effects-and-spoken-sources)
covers playback roles, recipes, synthesis and shared mixing.
