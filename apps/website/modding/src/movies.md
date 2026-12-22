# Movies and the opening sequence

The opening logos are timed images. The movie that follows is a separate
resource. You can shorten a logo, replace the opening film or adjust a
story subtitle independently.

## Shorten the first logo

Create `workshop/intro/ui/boot/sequence.patch.sym`.

```text
script assets;
use assets::BootSequence;

pub fn patch(original: BootSequence) -> BootSequence {
    let mut logos = original;
    logos[0].fade_out_at = 130;
    return logos;
}
```

```sh
./resonance --no-default-mods --mod workshop/intro --check-mods ui/boot/sequence.jsonc
./resonance --no-default-mods --mod workshop/intro --save-directory local/modding-player
```

Let the opening play without pressing a button. The first logo now starts
fading out at update 130 and finishes at 194. The original fade starts at
update 240. The clock runs at about 60 updates
per second and each fade lasts 64 updates by default.

Keep `fade_out_at` after fade-in. If a logo has a `skip_after` value, it
must fall after fade-in and no later than `fade_out_at`. Steam lets the
player skip the first logo from update 120.

To skip the logo list during testing, replace the patch with a complete
`workshop/intro/ui/boot/sequence.jsonc` containing `[]`. Remove the
`.patch.sym` when doing this. The opening movie remains. For a test run
straight to the title, use the launch flag `--skip-intro`.

## Supply an opening movie

The game plays `movies/opening` at startup. Steam sets `"alternate_opening": 13` in
`ui/title/title.jsonc`, so startup uses `13`. Repeated requests for `0`
then alternate between `0` (`movies/opening-alternate`) and `13`.
Keep that setting when replacing the Steam title layout if you want both
openings. A script that names a movie directly always gets that recording.

Export an original short clip as two files in `workshop/intro/movies/opening/`.
Use the same start time and duration for both.

| File | Export settings |
| --- | --- |
| `replacement.m1v` | MPEG-1 video elementary stream, constant frame rate, 8-bit YCbCr 4:2:0, up to 3840 × 2160 |
| `replacement.flac` | Stereo 16-bit FLAC, 8–96 kHz, with the total sample count in the header |

Create `workshop/intro/movies/opening/movie.jsonc` with this content.

```json
{
  "file": "movies/opening/replacement.m1v",
  "audio": "movies/opening/replacement.flac"
}
```

Restart normally. Check the first frame, audio sync and transition to
the title screen. Disable the mod to restore the original.

For a Japanese dub, add
`workshop/intro/localization/japanese/movies/opening/replacement.flac`.
Keep the same `movie.jsonc`. Select Japanese under **Audio Language** to
hear the dub. Other audio languages use the default recording unless you
add their own FLAC files. Subtitles follow **Text Language** independently.

## Retime one subtitle

`movies/story-introduction/movie.jsonc` is a useful example with subtitles.
Copy it into the same path in a test mod. Find the cue at frame 154 and
the clearing cue `{"frame":374}` that follows it. Change 374 to 350.
Leave the frame order intact.

Play the story introduction with movie subtitles enabled. The first text
should now clear 24 frames earlier. A cue without lines clears the text.
A cue with lines uses explicit pixel positions. If you replace that film,
preserve a constant frame rate and review the cues against the new cut.

See the [movie reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#movies)
for the playback contract. A successful metadata check alone cannot tell
you whether a recording decodes or a long clip stays in sync.
