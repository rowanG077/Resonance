The synthetic `reordered.h4m` uses the first three packets of the `h4m` 0.4.0
test generator's `V15-16x16-inter-1` fixture, with display indices 0, 2, 1.
One 8 kHz stereo IMA packet holds 801 frames with constant playback samples
of 16384 on the left and −8192 on the right.

These synthetic MKVs were encoded with FFmpeg using Motion JPEG at 25 fps,
quality 2, full-range 4:2:0 and stereo PCM16 encoded as FLAC in 1024-frame
blocks. The output was piped so FLAC sample counts remain unspecified.
No game assets or external tools are needed to run the tests.

| File | Dimensions | Frames | Rate | Tracks | Base |
| --- | --- | --- | --- | --- | --- |
| motion.mkv | 16×16 | 48 | 32000 | 1 | 23 |
| alternate.mkv | 32×16 | 2 | 48000 | 2 | 71 |
| short.mkv | 16×16 | 1 | 8000 | 1 | 199 |

Frame `f` has solid RGB color `(base + f, 17, 201)` before JPEG compression.
Left sample `i` on track `t` is `i - 30000 + base + t` and the right sample is
its negative. All indices start at zero.
