# Synthetic disc containers

These six images contain nine four-byte files and no original game data.
They were encoded by the unmodified crates.io `nod` **2.0.0-alpha.9** release
with its default native compression backends. The CLI extraction regression
compares their files with a freshly generated raw ISO and rejects truncated
containers. There is no local dependency patch.

`generate_reference.rs` uses the existing synthetic-image helper and pads the
ISO with zeros to 2 MiB. The padding avoids an upstream writer header-bound
problem with the smaller bzip2 fixture. The resulting ISO SHA-256 is
`2bd2a26973c8199987822611096052a6ffc81e067eb598814b63ff65d56736f4`.

| Image | SHA-256 |
| --- | --- |
| none.rvz | bb5cdde7253d8c9859664c949a105ada8f5ae0afcd13eebf4eef00a0cc36ddbe |
| bzip2.rvz | 68c1f296bb8e52dcdb16f05eabb2274eb85a7e060f2c331be0b1585199a6b9c3 |
| lzma.rvz | 1d9148ff96ce00f89f0e7bee529bd123f7ff5d67cef68f88149e9cde96de9504 |
| lzma2.rvz | 8927880341a095c5538abef4e080478a6139b4f1fe0a36678fd09ff952306725 |
| zstd.rvz | 53938a8fe01e4a89dd9b7a387484a2bc3a5a110e27ed997228e80c0645f7e1c1 |
| deflate.gcz | 9f29c0b0782bb71e7c6ebc6cd3175a6750d0c5db8d0994cbd728304d94aae956 |

To regenerate, create a temporary Cargo package with `nod = "=2.0.0-alpha.9"`
as its only dependency. Set `[[bin]].path` to the absolute path of
`generate_reference.rs`, then run it with a new output directory argument.
Compare hashes before replacing fixtures. Use regular files throughout.
