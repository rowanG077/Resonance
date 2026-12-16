# Momentum Ring

Enable this directory with `--mod mods/momentum-ring` or copy it into a numbered regular
folder under `local/mods`. Buy the ring at **Fighting Spirit** in Luin before
the town's expansion. Once expansion starts, the shop changes stock. For
that save, change both occurrences of `shops/fighting-spirit` in your copy of
`overlay.sym` to `shops/fighting-spirit-2` and restart.

Each hit in the current combo adds 1% damage, up to 20%. The item definition is under `items/momentum-ring`.
`overlay.sym` adds its shop contribution and explicitly reuses a base item's icon
metadata. No original item number is allocated, and loading a save grants nothing.
