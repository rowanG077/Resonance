# Changelog

## 0.7.0 - *30 Nov, 2026*

**Upgrading from v0.6.1?** Reimport your original game discs with the v0.7.0 importer before playing.

### Changed:
- Fresh imports pack battle HUD icons and gauges into one texture, saving 11 MiB while preserving their colors.
  [P153](https://github.com/rowanG077/Resonance/pull/153)

### Fixed:
- Show the complete portraits of Kratos, Regal, and Presea during Unison Attacks.
  [P157](https://github.com/rowanG077/Resonance/pull/157)
- Pronyma’s Agarazium and other unblockable projectiles now hit through guard.
  [P158](https://github.com/rowanG077/Resonance/pull/158)
- Field enemies keep moving while the player holds, pushes, or pulls a block.
  [P160](https://github.com/rowanG077/Resonance/pull/160)
- Party members now cast smaller shadows when they shrink in the Meltokio Sewers.
  [P161](https://github.com/rowanG077/Resonance/pull/161)
- Keep the party visible through the Mt. Fooji trap as it spins and fades.
  [P156](https://github.com/rowanG077/Resonance/pull/156)
- Closing the villager’s conversation in Iselia now returns control to the player.
  [P163](https://github.com/rowanG077/Resonance/pull/163)
- Prevent the menu highlight from briefly moving to the next option when the stick is released just before a navigation repeat with high-FPS smoothing enabled.
  [P165](https://github.com/rowanG077/Resonance/pull/165)
- The battle camera now follows the newly controlled party member when switching characters in the command menu.
  [P155](https://github.com/rowanG077/Resonance/pull/155)
- Restore the pale green spray when blocks fall into the Meltokio Sewers water.
  [P154](https://github.com/rowanG077/Resonance/pull/154)
- Keep the player outside blocks when using the shrinking Sorcerer’s Ring while running against them.
  [P162](https://github.com/rowanG077/Resonance/pull/162)
- Show the scheduled casting circle even when a spell is cancelled on the same frame.
  [P159](https://github.com/rowanG077/Resonance/pull/159)
- Colette’s hair hangs and sways as the wyvern carries her away in Ozette.
  [P168](https://github.com/rowanG077/Resonance/pull/168)
- Walking away from the rustling bush in Gaoracchia Forest now resets its clearing timer and no longer sends you to the title screen.
  [P167](https://github.com/rowanG077/Resonance/pull/167)
- The enemy revealed behind the chest in Gaoracchia Forest can now chase the party.
  [P166](https://github.com/rowanG077/Resonance/pull/166)
- Sword Dancer remains available to challenge after the party defeats the enemy hidden behind the chest in Gaoracchia Forest.
  [P166](https://github.com/rowanG077/Resonance/pull/166)
- The Tethe'alla Base terminal now accepts the password Orochi gives you, beeps once for each correct part, and gives a double beep at the first wrong part.
  [P169](https://github.com/rowanG077/Resonance/pull/169)
- Clear lingering Tech effects and reset arena lighting when the first selected Unison move starts, when a combination begins, and when normal battle resumes.
  [P171](https://github.com/rowanG077/Resonance/pull/171)
- Sheena now casts elemental seals on her own only when an enemy has a known weakness to that element.
  [P172](https://github.com/rowanG077/Resonance/pull/172)
- AI allies now aim healing and buff shortcuts at the eligible party member with the lowest percentage of HP.
  [P173](https://github.com/rowanG077/Resonance/pull/173)
- Use either stick to choose a party member while casting a healing or support spell. The battle HUD marks the selected portrait.
  [P174](https://github.com/rowanG077/Resonance/pull/174)
- The camera now zooms in on the character starting the Unison attack and pulls back as they swing. Choosing an arte holds the camera angle and the active spell’s framing timer.
  [P170](https://github.com/rowanG077/Resonance/pull/170)
- Starting a Unison Attack now briefly protects the initiating character from incoming hits, even if the opening swing misses. Attacks that force a stagger can still interrupt the opener without dealing damage.
  [P170](https://github.com/rowanG077/Resonance/pull/170)

## 0.6.1 - *23 Nov, 2026*

### Fixed:
- Apply D-pad strategy orders during the battle opening so allies use the selected tactics from their first move.
  [P142](https://github.com/rowanG077/Resonance/pull/142)
- When a boss falls as the last active enemy, the Unison gauge, Tech notices, and combo totals now clear on the next battle update. If a Unison Attack is already running, it keeps its HUD until it ends. Floating damage numbers and Technical Smash continue animating through the boss defeat freeze.
  [P144](https://github.com/rowanG077/Resonance/pull/144)
- Fix a crash when sailing to or from Thoda Geyser.
  [P151](https://github.com/rowanG077/Resonance/pull/151)
- Ease the camera into the battle opening and finish the pan before tracking the fighters.
  [P142](https://github.com/rowanG077/Resonance/pull/142)
- Start the battle camera pan as soon as the field fragments move and reveal the arena.
  [P142](https://github.com/rowanG077/Resonance/pull/142)
- Field enemies can turn and walk in place during the grace period after a battle or when Sheena’s Personal EX Skill prevents an encounter.
  [P146](https://github.com/rowanG077/Resonance/pull/146)
- Keep Rheairds airborne when landing at a cliff edge would leave the party stuck.
  [P150](https://github.com/rowanG077/Resonance/pull/150)
- Players can squeeze past the cliffside treasure chest on Mt. Fooji by keeping pressure on it at an angle.
  [P145](https://github.com/rowanG077/Resonance/pull/145)
- Pressing the Tech button again after closing the battle menu can now chain a technique from a normal attack while you keep the stick tilted.
  [P147](https://github.com/rowanG077/Resonance/pull/147)
- Colette’s jacket and hair now settle during her winged victory pose.
  [P148](https://github.com/rowanG077/Resonance/pull/148)
- Battle openings now show the enemy names and counts on red ribbons before they slide away.
  [P144](https://github.com/rowanG077/Resonance/pull/144)
- Temporary stat icons such as Defense Down now clear when the party enters the victory screen. Party portraits keep their combat expressions until that transition.
  [P144](https://github.com/rowanG077/Resonance/pull/144)
- Magnius now turns in the same direction as his chair in the Palmacosta Ranch control room.
  [P143](https://github.com/rowanG077/Resonance/pull/143)
- Moving the stick from a partial tilt to full tilt no longer skips a menu item.
  [P141](https://github.com/rowanG077/Resonance/pull/141)
- Presea now has her lifeless eyes when she first appears in Meltokio, including in existing saves.
  [P149](https://github.com/rowanG077/Resonance/pull/149)

## 0.6.0 - *22 Nov, 2026*

**Upgrading from v0.5.1:** Recook your assets with the v0.6.0 importer. You can continue from your existing saves.

### Added:
- Optional smoothing above 60 FPS through Customize's **Enable experimental high FPS** setting, interpolating cameras, animation, effects and UI toward an isolated prediction of the next simulation tick.F10 cycles through half, fifth and tenth speed for inspecting motion, with audio following the selected speed.
  [P125](https://github.com/rowanG077/Resonance/pull/125)

### Changed:
- Replace Bevy's PBR and sprite rendering with a native renderer that reduces per-frame CPU work through batched uploads, shared material records and reuse of prepared scene resources.

  Release cached GPU textures after their assets retire, and release obsolete render attachments when resolution or anti-aliasing changes.
  [P125](https://github.com/rowanG077/Resonance/pull/125)

### Fixed:
- Restore red alarms in Palmacosta Human Ranch and end the Sorcerer's Ring effect when interacting with scripted objects.
  [P103](https://github.com/rowanG077/Resonance/pull/103)
- Allow hidden blocks in Palmacosta Human Ranch to be grabbed and moved without the Sorcerer's Ring.
  [P104](https://github.com/rowanG077/Resonance/pull/104)
- Allow spells to interrupt aerial landing recovery and restore guard tap cancellation during spellcasting.
  [P107](https://github.com/rowanG077/Resonance/pull/107)
- Allow battle menu navigation while changing control modes. The mode label follows its character when the party rotates and stays visible briefly after combat resumes.
  [P108](https://github.com/rowanG077/Resonance/pull/108)
- Restore missing field sound effects, including Thoda Geyser's balance and moving platforms.
  [P106](https://github.com/rowanG077/Resonance/pull/106)
- Show shocked reaction bubbles over all intended party members during the Hakonesia Peak scene.
  [P105](https://github.com/rowanG077/Resonance/pull/105)
- Prevent Monster List and Figurine Book models from being clipped at the original 4:3 boundary on wider displays.
  [P110](https://github.com/rowanG077/Resonance/pull/110)
- Show the out-of-TP warning over allies when issuing unaffordable arte orders.
  [P109](https://github.com/rowanG077/Resonance/pull/109)
- Play Colette’s normal attack recovery animations when no follow-up is chained. Reimport the original game to update existing libraries.
  [P112](https://github.com/rowanG077/Resonance/pull/112)
- Restore the defeat pauses for Kilia, Vidarr, and the three silent guardians, and restore party voices for knockouts and enemy defeats. Field sounds now resume when battle audio returns control, including during queued scene changes.
  [P114](https://github.com/rowanG077/Resonance/pull/114)
- Remember the selected bank, save slot and scroll position when reopening Save or Load during the same game session.
  [P117](https://github.com/rowanG077/Resonance/pull/117)
- Keep the field camera on the selected party member after scripted scene transitions.
  [P115](https://github.com/rowanG077/Resonance/pull/115)
- Keep character outlines and scenery poses intact during battle entry.
  [P118](https://github.com/rowanG077/Resonance/pull/118)
- Restore the impact sound when Kilia collapses after the battle in Palmacosta.
  [P113](https://github.com/rowanG077/Resonance/pull/113)
- Keep speech bubbles above the speaker when the frame fits, and size dialogue containing wide punctuation correctly, including Sheena’s dialogue in Balacruf.
  [P120](https://github.com/rowanG077/Resonance/pull/120)
- Dismount Noishe when entering a town or dungeon and return to the world map on foot.
  [P119](https://github.com/rowanG077/Resonance/pull/119)
- Give Sheena’s introduction its own voiced dialogue page on both truce choices in Luin.
  [P122](https://github.com/rowanG077/Resonance/pull/122)
- Keep Colette upright while she tries to calm Clara in the ruins of Luin.
  [P121](https://github.com/rowanG077/Resonance/pull/121)
- Cycle through party members with L/R in Status; retain Page Up/Down for the stats and details pages.
  [P111](https://github.com/rowanG077/Resonance/pull/111)
- Keep field characters visible while a cutscene loads a new costume.
  [P123](https://github.com/rowanG077/Resonance/pull/123)
- Close customer order windows automatically in Palmacosta’s Turbo Waitress minigame so customers return to their idle animations.
  [P124](https://github.com/rowanG077/Resonance/pull/124)
- Colette’s attacks, spells and battle reactions stay silent from the loss of her voice until she regains it.
  [P128](https://github.com/rowanG077/Resonance/pull/128)
- Prevent Kratos from flashing into the close-up before the camera cuts away at Asgard Human Ranch.
  [P130](https://github.com/rowanG077/Resonance/pull/130)
- Show the current battle formation when pressing L or R in the command menu, and mirror the party’s formation on subsequent presses.
  [P127](https://github.com/rowanG077/Resonance/pull/127)
- Keep the dialogue advance icon visible where it overlaps the speech bubble’s tail or border.
  [P129](https://github.com/rowanG077/Resonance/pull/129)
- Show the shrinking ring around the field leader when Sheena’s Personal EX Skill avoids an encounter.
  [P132](https://github.com/rowanG077/Resonance/pull/132)
- Show Life Seal and Spirit Seal drain messages above Sheena while the Tech banner displays the arte name.
  [P126](https://github.com/rowanG077/Resonance/pull/126)
- The Raybit encounters at Asgard Human Ranch and the Mithos battles at Derris-Kharlan now shatter the white screen and play the glass-breaking sound as the battle appears.
  [P131](https://github.com/rowanG077/Resonance/pull/131)
- Keep field characters in sync with camera cuts, including Sheena’s expression at the Spiritua Statue, Zelos’s movement in Altamira, and Lloyd’s position in Sylvarant Base.
  [P133](https://github.com/rowanG077/Resonance/pull/133)
- Party members on Hold Position now stop their running animation when you switch away from them.
  [P134](https://github.com/rowanG077/Resonance/pull/134)
- Restore the steady pitch of Yuan’s teleport sound in Hima.
  [P136](https://github.com/rowanG077/Resonance/pull/136)
- Restore the pause between chimes when Undine grants Sheena her power at Thoda Geyser.
  [P135](https://github.com/rowanG077/Resonance/pull/135)
- Let field and overworld sound effects finish their fade when stopped or replaced, including Undine’s pact buildup and Yuan’s teleport.
  [P135](https://github.com/rowanG077/Resonance/pull/135)
- Restore the timing that lets Lloyd’s question mark appear alongside Linar and Harley’s reactions at the Asgard Stone Dais.
  [P105](https://github.com/rowanG077/Resonance/pull/105)
- Battle music now fades out when the party is defeated, before the defeat theme begins.
  [P139](https://github.com/rowanG077/Resonance/pull/139)
- Buttons and directions pressed in the battle menu can no longer trigger a technique when combat resumes.
  The battle menu now accepts a fresh Cancel press even when you release and press it again in the same frame.
  [P138](https://github.com/rowanG077/Resonance/pull/138)
- Fix scenery showing through the edges of jewelry on Lloyd, Colette, Raine, Zelos, Presea, and Kratos.
  [P137](https://github.com/rowanG077/Resonance/pull/137)
- Party members now ease back into their idle stance when a swing finishes during recovery. This fixes Colette starting her idle animation early after a two-hit combo.
  [P112](https://github.com/rowanG077/Resonance/pull/112)
- Party members now play their landing animation at the correct speed after a rising or midair attack.
  [P112](https://github.com/rowanG077/Resonance/pull/112)
- Lloyd’s rising slash now plays its landing animation through touchdown without restarting it.
  [P112](https://github.com/rowanG077/Resonance/pull/112)
- Normal attacks made during a jump now begin one battle update earlier, in sync with the brief pause in the character’s flight.
  [P112](https://github.com/rowanG077/Resonance/pull/112)
- Party members now ease into their low-health battle stance over the full transition.
  [P112](https://github.com/rowanG077/Resonance/pull/112)

### Removed:
- The OpenGL graphics backend. Use Vulkan, DirectX 12 or Metal; a saved OpenGL choice now selects the backend automatically.
  [P125](https://github.com/rowanG077/Resonance/pull/125)

## 0.5.1 - *14 Nov, 2026*

**Recook assets with the updated importer before playing.**

### Fixed:
- Install Ghost Wolf automatically when importing assets, preserving the arte in older saves.
  [P102](https://github.com/rowanG077/Resonance/pull/102)
- Make save loading more lenient for hand-edited saves and changed content.
  [P101](https://github.com/rowanG077/Resonance/pull/101)
- Fix Windows asset paths.
  [P101](https://github.com/rowanG077/Resonance/pull/101)

## 0.5.0 - *13 Nov, 2026*

### Added:
- Load mods as ordered layers over the base game: later layers override matching files, while independent named content combines across mods. Numbered directories in `local/mods` load automatically; explicit `--mod` directories take precedence. Restart the game after changing mods.
  [P76](https://github.com/rowanG077/Resonance/pull/76)
- Added event skipping. Press F8 to fast-forward scripted scenes while preserving
  story progress. Skipping stops at choices and battles, leaving encounters to be
  played normally. Reassign or clear Skip Event in Customize → Controls for
  keyboard and controller input.
  [P99](https://github.com/rowanG077/Resonance/pull/99)
- F1 now toggles fullscreen, returning to the last fullscreen mode used this
  session and preserving the selected resolution. The shortcut can be reassigned
  or cleared in Customize → Controls and does not change saved display preferences.
  [P99](https://github.com/rowanG077/Resonance/pull/99)
- Customize → Controls now exposes Performance Overlay (F3), Save Performance
  Snapshot (F4), Double Speed (F6), and Pause / Resume (F7).
  These controls can be reassigned or cleared for keyboard and controller input.
  Pause shows an animated prompt for the configured resume control.
  [P99](https://github.com/rowanG077/Resonance/pull/99)

### Changed:
- Shortened Ghost Wolf's recovery so Lloyd can move and attack again sooner.
- Textures now use BC7 for direct GPU upload. **Recook the complete asset library before running this version.** Devices without BC7 support decode textures to RGBA.
  [P76](https://github.com/rowanG077/Resonance/pull/76)
- Precache shared resources during startup and reuse them across fields, the
  overworld, and battles to reduce loading pauses.
  [P78](https://github.com/rowanG077/Resonance/pull/78)

### Fixed:
- Fixed seams in scaled menu and battle artwork with SMAA and other antialiasing modes.
  [P82](https://github.com/rowanG077/Resonance/pull/82)
- Battle stick directions now register at moderate tilts, so jumping while moving no longer needs a precise full diagonal.
  [P87](https://github.com/rowanG077/Resonance/pull/87)
- Successful escapes now let active attacks and jumps finish before characters run away, while preventing further attack chains.
  [P85](https://github.com/rowanG077/Resonance/pull/85)
- Successful escapes now show the Escaped banner with the party leader's portrait.
  [P86](https://github.com/rowanG077/Resonance/pull/86)
- Limited Ghost Wolf's dash distance to prevent Lloyd from crossing the entire arena toward distant enemies.
  [P79](https://github.com/rowanG077/Resonance/pull/79)
- Restored item statistics in Equip, Items, Collector's Book, and World Map shop lists.
  [P81](https://github.com/rowanG077/Resonance/pull/81)
- Field and overworld movement now follows the analog stick linearly, and walk
  and run animations keep pace with the ground instead of sliding.
  [P80](https://github.com/rowanG077/Resonance/pull/80)
- Page Up and Page Down now scroll the main-menu party list, Display Change, Exchange and character selection, including while choosing an exchange target.
  [P88](https://github.com/rowanG077/Resonance/pull/88)
- Enemies stunned by the Sorcerer's Ring now keep animating while their movement is paused.
  [P83](https://github.com/rowanG077/Resonance/pull/83)
- Fixed a false missing-model warning when using the Sorcerer's Ring.
  [P83](https://github.com/rowanG077/Resonance/pull/83)
- Fixed Sword Dancer's face lighting.
  [P84](https://github.com/rowanG077/Resonance/pull/84)
- Fixed Colette's backstep movement and recovery after she acquires her wings.
  [P93](https://github.com/rowanG077/Resonance/pull/93)
- Fixed villagers sliding away in their reaction poses after Lloyd's banishment from Iselia.
  [P96](https://github.com/rowanG077/Resonance/pull/96)
- Party and enemy action notices now remain visible while the Magic Lens panel is open.
  [P89](https://github.com/rowanG077/Resonance/pull/89)
- Fixed missing Monster List models, sideways carried objects, and models hidden behind menu artwork.
  [P94](https://github.com/rowanG077/Resonance/pull/94)
- Noishe now dismounts automatically when entering a region where riding has not been unlocked.
  [P92](https://github.com/rowanG077/Resonance/pull/92)
- Fixed floating character shadows during the boat's arrival in Palmacosta.
  [P95](https://github.com/rowanG077/Resonance/pull/95)
- Technical Smash notices no longer overlap battle menu pages.
  [P97](https://github.com/rowanG077/Resonance/pull/97)
- Fixed field models loading another room's data, including Tower of Mana chests appearing as mirrors.
  [P98](https://github.com/rowanG077/Resonance/pull/98)

### Removed:
- Removed the development dungeon menu and quicksave shortcuts.
  [P99](https://github.com/rowanG077/Resonance/pull/99)

## 0.4.0 - *07 Nov, 2026*

### Fixed:
- Learning an arte now lets the acquisition announcement finish before playing the arte callout, so neither spoken line is cut off or lost. Cancelled or superseded callouts are discarded before playback. Queued callouts are also cleared on defeat, even when no defeat voice is available. [P72](https://github.com/rowanG077/Resonance/pull/72)
- Sword trails now appear at the correct time during normal weapon attacks and fade at the end of each swing. [P70](https://github.com/rowanG077/Resonance/pull/70)
  Contact-driven trails also support carried weapon slots above three.
- Queued battle arte commands now display a pulsing RESERVE. label over the ordered character's portrait and vitals until execution or cancellation. [P63](https://github.com/rowanG077/Resonance/pull/63)
- Attempting an arte without enough TP now shows a blinking TP XX warning above the character. [P62](https://github.com/rowanG077/Resonance/pull/62)
- Field ambience, including burning Iselia's fire, resumes correctly after returning from battle. [P59](https://github.com/rowanG077/Resonance/pull/59)
- Page Up and Page Down now navigate the Synopsis list and text, and page through Save/Load slots alongside controller shoulder buttons. [P60](https://github.com/rowanG077/Resonance/pull/60)
- The title screen now highlights Continue when a player save slot exists, including when returning to the title. Selection depends only on the file's presence, without validating its contents. [P61](https://github.com/rowanG077/Resonance/pull/61)
- Fixed seams and stray atlas pixels in tiled battle notices and menu artwork when antialiasing is enabled, including dark joins in linearly filtered artwork. [P73](https://github.com/rowanG077/Resonance/pull/73)
- Upcoming, unlearned artes now appear blue on the Artes combo-binding page, matching the original technique list. [P64](https://github.com/rowanG077/Resonance/pull/64)
- Restored scripted head and neck gestures during battle events. [P58](https://github.com/rowanG077/Resonance/pull/58)
- Consecutive scripted encounters, including Vidarr after the renegades, preserve the covered field during loading, preventing a second screen shatter. [P65](https://github.com/rowanG077/Resonance/pull/65)
- Overworld characters and Noishe now use running animations above half maximum movement speed, with matching footsteps and footprints. [P74](https://github.com/rowanG077/Resonance/pull/74)
- Fixed DirectX 12 morph-target indexing for meshes drawn from a shared vertex buffer. [P57](https://github.com/rowanG077/Resonance/pull/57)
- Using Guardian through an assigned arte shortcut in Manual or Semi-Auto mode now activates the defensive stance instead of ending the battle with an error. [P62](https://github.com/rowanG077/Resonance/pull/62)
- Fixed hair and cloth stretching or snapping when combat resumes after a scene. [P58](https://github.com/rowanG077/Resonance/pull/58)
- Restored distance fog on DirectX 12 across field, battle, and overworld scenes, fixes missing burning Iselia's red sky after Exbelua. [P57](https://github.com/rowanG077/Resonance/pull/57)
- Restored the original left-to-right black wipe and timing when battle results close, after defeats, and when scripted enemy retreats interrupt combat, including both early Yggdrasill battles. [P66](https://github.com/rowanG077/Resonance/pull/66)
- Restored the fade from black into battles, including covered scripted encounters without event scenes and Vidarr after the temple soldiers. [P69](https://github.com/rowanG077/Resonance/pull/69)
- Fixed holes and seams around the sword badge in battle technique notices by aligning its frame and background to the same origin. [P73](https://github.com/rowanG077/Resonance/pull/73)
- Restored scene dissolves during battle handoffs, including entering and leaving Vidarr's rescue sequence and summon introductions during boss battles. [P67](https://github.com/rowanG077/Resonance/pull/67)
- Restored Mithos's half-health conversation with party-dependent replies and Abyssion's speech at 75% health. Lines preserve their timing and speakers while other voices become quieter. [P68](https://github.com/rowanG077/Resonance/pull/68)
- Full-screen fades and shaded overlays now cover the aligned viewport completely, preventing thin strips of the scene from remaining visible along the right and bottom edges with MSAA. [P73](https://github.com/rowanG077/Resonance/pull/73)
- Scripted battles entered from a white screen, including the final battle Rainbow Angelic form, now fade into battle from white instead of switching to black at activation. [P71](https://github.com/rowanG077/Resonance/pull/71)

## 0.3.0 - *04 Nov, 2026*

### Added:
- Press Z (Unison / Taunt) in the battle command menu to cycle player one's character through Auto slots. Other players keep their characters, and the new party order persists after battle.
- Press Start in the battle command menu to show the opening character's control mode above their portrait, then press it again to cycle Manual, Semi-Auto and Auto. Changes are retained when closing the selector.
  The Artes header now shows the mode-switching hint.
- Implemented material-specific footstep sounds while walking and running in fields and on the world map.
- Session logs and crash reports now capture errors, backtraces and recent game context, with native crash dumps when available. Send the session folder to the team so crashes can be investigated using the matching release symbols.
  [P44](https://github.com/rowanG077/Resonance/pull/44)
- Added an OpenGL graphics backend, selectable in Customize. Unsupported MSAA and SMAA S2x settings fall back to SMAA Ultra.
- Added an immediately applied, saved VSync option alongside the graphics settings.

### Changed:
- Release CI automatically consolidates and archives changelog entries, commits the versioned notes to the release branch, and uses them as the GitHub release notes.
  [P44](https://github.com/rowanG077/Resonance/pull/44)

### Fixed:
- Airborne attacks now preserve jump momentum and match the GameCube's action timing.
- Player control now resumes immediately after the battle opening camera pan, removing the extra delay before movement and actions.
- Fixed log session creation on Windows and crash-monitor cleanup on macOS when a dump cannot be created.
  [P44](https://github.com/rowanG077/Resonance/pull/44)
- Fixed overlapping battle notices, Technical Smash text layering, and Artes menu highlights covering text.
- Battle entry now warms the crack effect with the scene's antialiasing and color format, preventing a brief white screen while a different graphics pipeline compiles.
- Battle menus now draw over the paused battle scene and HUD, fixing black backgrounds and old menu artwork showing through other menus.
- Battles entered directly from an overworld save now prepare their own shading texture, preventing characters from appearing white.
- Reduced camera and animation stutters under CPU contention by removing busy-waiting parallel transform propagation.
