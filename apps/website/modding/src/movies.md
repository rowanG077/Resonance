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
    logos[0].fade_out_at = 90;
    return logos;
}
```

```sh
./resonance --no-default-mods --mod workshop/intro --check-mods ui/boot/sequence.jsonc
./resonance --no-default-mods --mod workshop/intro --save-directory local/modding-player
```

Let the opening play without pressing a button. The first logo now starts
fading out at update 90 instead of 180. With the default fade duration of
64 updates, it finishes at 154. The clock runs at about 60 updates per
second. Keep `fade_out_at` after fade-in. An optional `skip_after` lets
the player trigger fade-out early.

To skip the logo list during testing, replace the patch with a complete
`workshop/intro/ui/boot/sequence.jsonc` containing `[]`. Remove the
`.patch.sym` when doing this. The opening movie remains. For a test run
straight to the title, use the launch flag `--skip-intro`.

## Supply an opening movie

Prepare an original short clip with an audio track. On a machine with
FFmpeg, this command encodes the first video and audio tracks from a local
source. Run it in the game directory with a fresh output filename.

```sh
ffmpeg -i replacement.mp4 -map 0:v:0 -map 0:a:0 -c:v mjpeg -q:v 3 -pix_fmt yuvj420p -c:a flac -sample_fmt s16 -ac 2 -ar 48000 replacement.mkv
```

Check the resulting container against the requirements below. Export
settings and input timing can matter even when the file plays in a
desktop player.

| Property | Required form |
| --- | --- |
| Video | One Motion JPEG track, full-range 8-bit YCbCr, up to 3840 × 2160 |
| Audio | Stereo FLAC, 8–96 kHz |
| Timing | Start at zero, default frame duration 10–100 ms, audio and video lengths within 100 ms |
| Packet layout | Disable Matroska lacing so frames and audio packets have their own timestamps |
| Length | At most 100,000 frames and one hour |

Place the file at `workshop/intro/movies/opening/replacement.mkv`.
Create `workshop/intro/movies/opening/movie.jsonc` with this content.

```json
{ "file": "movies/opening/replacement.mkv" }
```

Restart normally. Check the first frame, audio sync and transition to
the title screen. The original owner referenced `movie.h4m`. Giving the
new container its own filename and changing the entry lets the player
disable the mod to restore the original.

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
