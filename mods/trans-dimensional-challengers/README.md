# Trans-dimensional Challengers

Load this mod before any opponent packs. Each pack adds its own encounters
and rewards. With no available opponents the desk opens the original expedition
service immediately.

Choose a visitor and a fighter at a Katz Exploration Team desk. You fight
solo without items or escape. Your fighter recovers after the duel. Your
first win earns a Narikiri Doll. Equip it in the doll slot to change form in
battle. You keep your stats and equipment, and all wearers share the doll's
artes and EX Skills. You can replay the fight without getting a second doll.

## Install

For automatic loading, copy this directory to
`local/mods/000200-trans-dimensional-challengers`. Give each opponent pack
a higher priority number. To test a single pack without automatic mods, run

```sh
./resonance --no-default-mods --mod mods/trans-dimensional-challengers --mod path/to/visitor
```

The desk uses the original field callbacks. An up-to-date Steam library
needs no extra import. Removing a pack removes its menu entry. Disable all
the opponent packs if you disable the desk itself.

## Add an opponent

Give each visitor a formation, a unique doll key and a unique win flag,
even within one pack. Use your pack name as a prefix and keep both keys
stable. The doll key selects the encounter. The flag records the first win
once the reward enters the inventory and stays set while the doll is equipped.

Set each doll’s `stack_limit` to 1 and leave its `price` at 0 to prevent
selling or discarding it. Reserve it for the first win. Keep it out of
drop tables and crafting recipes.

Add two patches to the pack. The menu reads the doll, the labels and the
minimum story progress from `scripts/challengers/roster.sym.patch`. The
example unlocks at the Unison Attack tutorial. Level 20 describes the
opponent. A lower-level fighter can still enter.

```diff
--- a/scripts/challengers/roster.sym
+++ b/scripts/challengers/roster.sym
@@ -10,1 +10,5 @@
+pub asset VisitorDoll: items::Item = "items/visitor-narikiri-doll";
+message visitor_first = "Visitor   Level 20";
+message visitor_again = "Visitor   Level 20   (Rematch)";
+
 pub struct Visitor {
@@ -21,1 +25,7 @@
+    if row == index {
+        return Some(Visitor { reward: VisitorDoll, flag: "visitor/my-hero-won",
+            minimum: 1403000,
+            title: visitor_first, rematch: visitor_again });
+    }
+    row += 1;
     return None;
```

The desk sets the fighter, controller and Coliseum rules for one battle.
The field party stays intact even if the request is cancelled.
Add `scripts/challengers/desk.sym.patch` to connect the same doll to its opponent, arena and music.

```diff
--- a/scripts/challengers/desk.sym
+++ b/scripts/challengers/desk.sym
@@ -16,1 +16,5 @@
+asset VisitorOpponent: battle::Formation = "battle/formations/visitor-challenger";
+asset VisitorArena: battle::Arena = "battle/arenas/tethealla-forest";
+asset VisitorTheme: audio::Music = "audio/music/fatalize";
+
 struct Encounter {
@@ -23,1 +27,4 @@
+    if doll == roster::VisitorDoll {
+        return Some(Encounter { formation: VisitorOpponent, arena: VisitorArena, music: VisitorTheme });
+    }
     return None;
```

For more visitors, repeat the declarations and lookup branches in both
patches with distinct names. Increment `row` once per visitor and update
the hunk line counts. Keep the unchanged context lines with their leading
spaces so other packs can insert at the same points. The menu follows pack
and registration order.

The [field overlay](overlay.sym) lists the offices. The [picker](scripts/challengers/picker.sym)
filters the [roster](scripts/challengers/roster.sym) by story progress and
eligible wearers. The [desk](scripts/challengers/desk.sym) runs the selected
battle or passes control back to the original expedition service.

## Test a pack

* Before the unlock, the desk should still open expeditions directly.
* Load a locked pack before an unlocked one. Pick the first visible visitor
  and a reserve fighter. Check that the right opponent and fighter appear.
* Lose once. The fighter should recover and the party order should stay intact.
* Win and check that the visitor’s label changes to Rematch. Equip the doll
  and win again. The doll should stay equipped with no copy in inventory.
