# Player save archive

`v31.zip` contains 84 loadable slots collected in December 2026.
Slots A-001 through A-083 are unchanged. A-084 is the importer's current
conversion of the v10 quicksave in `legacy/quicksaves/`. A-082 has the same
timestamp but a different party order. The archive covers 52 field saves
(including clear data) and 32 world map saves.

## Check every slot

Run these commands from the repository root in Bash. Use a fresh extraction
directory so that gameplay changes cannot affect the check.

```bash
export RESONANCE_TEST_SAVES="$(mktemp -d)"
python -m zipfile -e tests/save-archive/v31.zip "$RESONANCE_TEST_SAVES"
cargo test --locked --profile release-fast -p resonance-presentation --lib -- \
  --ignored --exact saves::menu::archive::load_save_archive
```

CI checks the complete slot list, decodes each checkpoint and restores party,
script and travel state through the Continue menu. The test uses a small
library with the original character keys so it can run without disc assets.
Missing resources follow the same recovery path as uninstalled mods.

For full scene preparation, run `export RESONANCE_TEST_ASSETS="$PWD/local/all-assets"`
before the Cargo command. The game then loads each slot
through its background worker and checks the destination and play time.

## Play an archived save

After extracting the archive, run the game with the temporary directory as
its save root. Choose **Continue** to browse the slots.

```bash
cargo run --profile release-fast --bin resonance -- \
  --assets local/all-assets --save-directory "$RESONANCE_TEST_SAVES"
```
