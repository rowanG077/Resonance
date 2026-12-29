# Changelog

In `nix develop`, run [`qlog entry`](https://github.com/qbaylogic/qlog) and
enter the PR number when prompted. Describe what changed for players or mod
authors. Run `qlog check` to validate the latest entry and commit the file
under [`entries/`](entries/).

For a direct commit with no related PR or issue, set `no-links: true` in the
entry's YAML header. Run `qlog check --all` to validate all pending entries.

At [release time](../docs/releasing.md), qlog collects the entries into
[`CHANGELOG.md`](../CHANGELOG.md) and deletes the collected files.
