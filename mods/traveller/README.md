# Traveller

Run with `--mod mods/traveller` and head east from the Ossa Trail save point
into the next field. The [entry patch](fields/ossa-trail-0350/scenario.sym.patch)
equips his Traveller outfit. When Lloyd leads, he plays a short talking
gesture before the script restores automatic movement and returns control.

The [costume](costumes/lloyd/traveller/costume.jsonc) selects a new field
model and the installed Nobleman battle model. The [overlay](overlay.sym)
derives the field model from the installed rig and clears its original
selector. The [animation bank](animations/traveller/greeting/animation.jsonc)
targets this model with `models/field/characters/lloyd/nobleman/motions#motion-112`.
To customize just the greeting, put a compatible single-clip GLB at
`media/traveller/gestures/wave.glb` in this mod and change the bank's
`motion` to `traveller/gestures#wave`.

Saves keep the selected costume key. Traveller appears as **Custom** on
Lloyd’s status screen. To keep using a save after removing the mod, open
**Status → Lloyd → Costume**, confirm **Default**, then save again before
removing Traveller. You can also keep a separate save for the mod.
