# Steam import corrections

The [Steam importer](../../README.md) writes corrected scripts, messages,
metadata and media into `local/steam-assets` before publishing the library.
Focused imports apply the same corrections to the resources they rebuild.
Run `resonance --no-default-mods` to see the corrected base on its own.

Use the imported files as the starting point for [mod edits](../../../../apps/website/modding/src/first-mod.md).
Keep the library private. The importer builds it from your own Steam files.

## Scripts and audio

* [Field scripts](scenarios.rs) keep Shadow's fragments with the player,
  mirror the guard at Altessa's house and raise passengers to the boat deck.
  They also fix actor and dialogue errors in Iselia, Gaoracchia and Meltokio.
  A combined Niflheim battle counts every group toward the red floor exit
  and awards ten Soulfire per group, charging elapsed time once.
* [Dialogue](messages.rs) uses one shared scenario with a separate table per
  language. The importer recovers missing lines from companion files, aligns
  Palmacosta quiz answers and restores Altamira prize responses and chip
  counters. It also corrects the French strategy keys and Spanish inventory notice.
* [Victory dialogue](../battle_rules_extra/groups.rs) adjusts requirements
  for exchanges 4, 15, 26, 27, 37, 39, 40 and 41. For example, Kratos can
  react when Raine and Sheena fall without hearing both Mithos farewells.
  Exchanges 33 and 38 keep Steam's tie and story rules.
* [Speech](../audio_streams.rs) restores two silent Japanese lines in Triet
  and an English introduction in Luin. The Japanese Ossa Trail group reply
  combines three takes and keeps each original recording available.
  [Sound effects](../audio_effects.rs) reuse related recordings for six missing cues.
  The 14 footstep recordings have individual gain settings measured against
  GameCube playback in Dolphin. Field and world footsteps share those settings.

## Visuals

* [Field scenes](scenery.rs) restore Ymir reflections, the second Thoda Geyser water
  animation, save circle lighting, missing skies, heat haze and refraction.
  [Selected textures](filters.rs) use nearest sampling or mipmaps.
* Models use two-band shading and draw costume jewels after the body.
  [Secondary motion](motion.rs) restores movement in hair, garments and
  Colette's shoulder guards. [Wings](wings.rs) reuse two-layer Steam models
  for Yggdrasill and Zelos and a scrolling sparkle mask for Lloyd.
* Lightning Spear uses Kvar's forked lightning texture. Living Armor uses
  its own purple palette. [Spell artwork](spells.rs) recovers missing
  rings, stars, flashes and shards from other Steam textures.
* World cinematics restore cape movement, flashes and sound cues. Camera
  paths and dialogue come from Steam. The world transfer ring uses the
  portal texture from the escape from Sylvarant Base.
* [Menus](../menu_art.rs) use GameCube window dimensions and number colors
  with Steam artwork.

The [optional GameCube mod](../../../../docs/installation.md#optional-gamecube-augmentation)
can replace approximations with original disc artwork, including wing layers
and selected battle effects.
