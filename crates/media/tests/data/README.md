These synthetic fixtures exercise MPEG-1 playback and separate stereo PCM16
FLAC tracks. They contain no game assets.

| Name | Dimensions | Pictures at 25 fps | Audio rate | Base |
| --- | --- | --- | --- | --- |
| motion | 16×16 | 48 | 32000 | 23 |
| alternate | 32×16 | 2 | 48000 | 71 |
| short | 16×16 | 1 | 8000 | 199 |

Each `.m1v` is a sequence of solid-color pictures with DC-only intra
macroblocks. Picture `f` has Y/Cb/Cr values `(base + f, 144, 112)` in
display order. The motion stream codes each triplet in I, P, B order
with temporal references 0, 2, 1 relative to the triplet. The other
streams contain only I pictures. The short stream uses the Steam movies’
TMPGEnc `IDCPREC=3` extension, including a ten-bit DC difference.

The FLAC fixtures use the Resonance asset writer with 128-frame blocks
to exercise lookahead across many small packets. Left sample `i` is
`i - 30000 + base` and the right sample is its negative. The replacement
`japanese.flac` matches the alternate recording with base 72 instead of 71.
All indices start at zero.
