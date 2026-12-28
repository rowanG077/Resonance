# Add a language or dub

You can play with Dutch menus and signs while hearing Japanese voices.
**Text Language** controls dialogue, labels, subtitles and artwork.
**Audio Language** controls recordings and localized audio definitions.
Scripts keep the same resource keys for every combination.

## Add a language

Run `./resonance mod init workshop/dutch`. Use a stable directory name such as
`nl` for the language ID. Start with a lowercase ASCII letter and use
lowercase letters, digits, hyphens or underscores. Players see the label,
and their preferences store the ID.

Create `workshop/dutch/localization/nl/language.jsonc`.

```json
{"label":"Nederlands"}
```

Translate Apple Gel in `workshop/dutch/localization/nl/items/apple-gel/item.jsonc`.

```json
{
  "/text/name": "Appelgel"
}
```

The key is a JSON Pointer. It selects `name` inside `text`. The item keeps
its description, price and effects, including edits from earlier layers.
To add a property that doesn't exist, supply the containing object instead.
Include the other properties you want to keep in that object.

To edit an existing translation, export it into your mod. This command
writes only the fields that French changes, as JSON Pointers. The comparison
includes ordinary mod edits and excludes translations in every language,
including English.

```sh
./resonance mod init workshop/french-edits
./resonance --no-default-mods assets export localization/french/items/apple-gel/item.jsonc --to workshop/french-edits
```

Check the result, then start the game with the mod.

```sh
./resonance --no-default-mods --mod workshop/dutch --check-mods localization/nl/items/apple-gel/item.jsonc
./resonance --no-default-mods --mod workshop/dutch --save-directory local/modding-player
```

Choose **Customize → Text Language → Nederlands**. Close Customize and
check the item's name. If the menu shows `nl` instead of your label, check
the [font's character coverage](interface.md#bitmap-fonts).

To translate several items together, replace the loose translation with
[a collection](resources.md#group-definitions-in-a-collection) at
`workshop/dutch/items.collection.jsonc`. Include the language in each
document path. Keep `language.jsonc` separate.

```json
{
  "localization/nl/items/apple-gel/item.jsonc": {"/text/name": "Appelgel"},
  "localization/nl/items/lemon-gel/item.jsonc": {"/text/name": "Citroengel"}
}
```

## Patch a translation

A diff targets one document. For a collection entry, use the standalone
format shown in the first Apple Gel example. Run
`./resonance mod init workshop/spelling`, then save this diff with a final newline at
`workshop/spelling/localization/nl/items/apple-gel/item.jsonc.patch`.

```diff
--- a/item.jsonc
+++ b/item.jsonc
@@ -1,3 +1,3 @@
 {
-  "/text/name": "Appelgel"
+  "/text/name": "Appelgelei"
 }
```

```sh
./resonance --no-default-mods --mod workshop/dutch --mod workshop/spelling --check-mods localization/nl/items/apple-gel/item.jsonc
```

The Dutch name should now read **Appelgelei**. Omit the `localization/nl/`
prefix from the check to inspect the English item.

**Patch the current version.** If A translates an item, B replaces the
whole item and C patches it, C edits B's version. Use B's Dutch file if it
includes one. Otherwise, make the diff against B's full item. The change
still applies only in Dutch.

Removing a pointer from a translation reveals the inherited value. After
a typed patch or overlay changes the document, get the full
JSON for your diff with `--check-mods` and the preceding layers enabled.
To set a name regardless of the previous spelling, use a small translation
file like the one in [the first mod](#add-a-language).

## Translate dialogue

Follow the [door exercise](scripts.md#change-a-single-line) and put the
patch in `workshop/dutch/localization/nl/fields/iselia-0332/scenario.messages.patch`.
Use the inherited English declaration on the minus line. On the plus line,
keep the label, any controls and the closing `\0`. Change only the words.

The field runs the same `fields/iselia-0332/scenario.sym` for every
language. The loader inserts the selected table at `// localized messages`
before applying script diffs. A new language falls back to the English
table until a mod supplies a translation. The first Dutch patch uses the
English table available at that layer. Later English edits leave the
patched Dutch table alone.

For a complete translation, supply `scenario.messages` in place of its
patch. For your own tasks, [put named messages in separate files](scripts.md#translate-a-task-you-wrote).
Keep logic and asset references in the shared script.

## Translate menus and artwork

Use the same relative path under `localization/nl/`. For example, put
these overrides in `workshop/dutch/localization/nl/game/options.jsonc`.

```json
{
  "/options/controls/name": "Besturing",
  "/labels/keymap_record": "Instellen",
  "/labels/display_timeout": "Terug naar vorige instelling over %d s."
}
```

Keep the placeholders. The game fills in `%d` with the countdown and
`%s` with the backend name in `backend_current`. In `ui/menu.jsonc`,
`pause_continue` uses `%s` for the button icon. In `game/menu/presentation.jsonc`,
`tech_combo_replace` needs both `{arte}` and `{name}` once, in either order.

For a translated title button, supply `localization/nl/ui/title/new-game.ktx2`
and its `new-game-highlighted.ktx2` companion. Keep the original rectangle
layout for shared sheets. Field overlays also need the same texture slots,
including empty slots, for a language change while the field is running.

Field actors keep their current animations when you switch text languages
mid-scene. To test a localized motion, select the language before entering
the field or leave and re-enter it.

## Add a dub

Keep the sound key and put your new recording under the audio language.
For [Sheena's line on Ossa Trail](audio.md#replace-one-voice), put the
Dutch take at `localization/nl/media/audio/sounds/speech/sce-021-030/line-0152.flac`
in your mod. Restart, select **Audio Language → Nederlands** and leave
the text language on English. Lines without a Dutch take use the base
recording.

For a standalone file such as `audio/sounds/market/voice.flac`, add
`localization/nl/audio/sounds/market/voice.flac`. To change a sound's
definition for Dutch only, use a sparse translation at
`localization/nl/audio/sounds/market/sound.jsonc` as for [items](#add-a-language).

An audio-only language appears in the audio selector. Include translated
text or artwork to offer it in both selectors. To register a language for
[movie soundtracks](movies.md) alone, set `{"label":"Nederlands","audio":true}`
in its `language.jsonc`. Even outside `audio/`, FLAC files follow the
audio setting. For example, `ui/credits/credits.flac` and the captions in
`ui/credits/credits.jsonc` can come from different languages.

For a new numbered voice, assign an unused selector to the sound key
once in `bindings/voices.patch.sym`. All dubs share `bindings/voices.jsonc`.
Replacing a recording needs no binding changes.
