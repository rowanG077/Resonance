# Movies and the opening sequence

The opening logos are timed images. The movie that follows is a separate
resource. You can shorten a logo, replace the opening film or adjust a
story subtitle independently.

## Shorten the first logo

Run `./resonance mod init workshop/intro`, then create
`workshop/intro/ui/boot/sequence.patch.sym`.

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
update 240. The clock runs at 60,000/1,001 updates per second, about 60.
`fade_ticks` must be positive and defaults to 64 for each fade.

Keep `fade_out_at` after fade-in. If a logo has a `skip_after` value, it
must fall after fade-in and no later than `fade_out_at`. Steam lets the
player skip the first logo from update 120.

To skip the logo list during testing, replace the patch with a complete
`workshop/intro/ui/boot/sequence.jsonc` containing `[]`. Remove the
`.patch.sym` when doing this. The opening movie remains. For a test run
straight to the title, use the launch flag `--skip-intro`.

## Supply an opening movie

Open `bindings/movies.jsonc`. With a single opening, startup uses
selector 0. Steam sets `"alternate_opening":13` in
[`ui/title/title.jsonc`](interface.md#move-the-title-logo), so the
first movie is `movies/opening` (13). Later requests for 0 through
`play_movie_blocking` or `ReplayMovie` alternate between
`movies/opening-alternate` (0) and `movies/opening` (13), starting with 0.

To pair two openings, bind both selectors and set `alternate_opening`
to the positive one. Omit it for a single opening. Named requests and
other numbers always select their own recording, even aliases like
Steam's 15. Playback reads the current bindings. A field's `movies`
list in `field.jsonc` records what the importer found.

Export an original short clip as two files in `workshop/intro/movies/opening/`.
Start both files at time zero and match their durations. The player
reads the frame rate from the video sequence header.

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

Both paths start at the library root. To keep the existing definition,
use its filenames `movie.m1v` and `audio.flac` and leave out
`movie.jsonc`. Restart normally and check the first frame, audio sync
near the end and transition to the title. Test 4K footage on the intended
hardware because playback depends on CPU and storage speed.

For a Japanese dub of the example with the new filenames, add
`workshop/intro/localization/japanese/movies/opening/replacement.flac`.
Keep the same `movie.jsonc`. Select Japanese under **Audio Language** to
hear the dub. Other audio languages use the default recording unless you
add their own FLAC files. Subtitles follow **Text Language** independently.

To change only the Japanese narration of the story introduction, replace
`localization/japanese/movies/story-introduction/audio.flac`. That movie
and Great Seed Awakening each share their recordings with their
unsubtitled replays.

## Retime one subtitle

`movies/story-introduction/movie.jsonc` is a useful example with subtitles.
Copy it into the same path in a test mod. Find the cue at frame 154 and
the clearing cue `{"frame":374}` that follows it. Change 374 to 350.
Leave the frame order intact.

Play the story introduction with movie subtitles enabled. The first text
should now clear 24 frames earlier. A cue without lines clears the text.
Use strictly increasing frame numbers, up to 1,024 cues and at most
three lines per cue. For the Steam canvas, a line can look like this.

```json
{"position":[531,360],"text":"Once upon a time,","widescreen_glyph_size":[30,30]}
```

With `widescreen_glyph_size`, positions and glyph sizes are pixels on
a 1280 × 720 canvas. The renderer crops each glyph using the
[dialogue widths](interface.md#bitmap-fonts). Omit the property for
the 640 × 480 layout. Steam's ending has language-specific cue timing.
After changing the cut or frame rate, retime the cues and test each
[translation and dub](localization.md).

## Credits

Edit `ui/credits/credits.jsonc` to change the roll. In `blocks`, text
`lines` are centered by default. Use `"align":"left"` for left alignment.
Keep intentional trailing spaces. Adjust `line_spacing` within a block
and `style.line_height` for the regular line step. An image has a
`size` and optional `offset_x`. It leaves the text cursor in place,
so add a `gap` in pixels to make room below it.

Steam's `background` is `ui/credits/background.m1v`. Keep the montage
on the left when replacing the MPEG-1 video. `style.movie_column_x`
centers the roll at a horizontal pixel coordinate, 896 in Steam's
1280 × 720 frame, using the full height. Omit that setting for a
640 × 480 column fitted to the right half. Omit `background` for
centered, full-width credits on black.

The recording at `music.path` (`ui/credits/credits.flac` in Steam)
sets playback time. The roll moves `scroll.height_pixels` divided by
`scroll.speed_divisor_ticks` pixels per update and stops short of its
full height by `stop_margin_pixels`. Check the last name and
`final_hold_ticks` against the music. The last video frame stays visible
during the final fade.
