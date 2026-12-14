The synthetic `rgb-gop-v3.mkv` has three 640×480 RGB frames at 0, 17 and
67 ms. Frame `i` is solid RGB `(73 * i, 17, 253)`. FFmpeg encoded it as
FFV1 version 3 with range coder 1, GOP length 3, four slices, slice CRC
and `bgr0`. Only the first frame is a keyframe.
