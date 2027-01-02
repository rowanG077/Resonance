# Graphics and cloth feasibility audit

**2 January 2027 · Resonance at `bc8c560a7` · Steam library format 165**

This audit describes the baseline before the [lighting changes](../crates/presentation/src/lighting.rs).
Use `--classic-lighting` to reproduce the original lighting in current builds.

Start with **costume-specific collision, art-directed character lights and
better contact shadows**. All three can use the current models and renderer.
Two experiments show why the settings need to vary by costume and material.
Pulling cloth harder toward the animation reduced crossings on Regal's
moving run but introduced more on Lloyd and Zelos. Enabling available
mipmaps softened both distant test scenes and increased their error
against a higher-resolution render.

| Decision | Evidence |
| --- | --- |
| [Pilot cloth collision on the rendered pose](#a-battle-check-and-a-small-collision-prototype) | A shoulder capsule reduced intersecting triangle pairs by 55% on Regal's moving run. All five flagged combat poses still had crossings. |
| [Light characters first](#where-new-light-will-show) | Moving one arena light changed the shading with identical replay observations. Only 4 of 17,590 field scenery primitives had varying normals. |
| [Improve contact before adding projected shadows](#shadows-in-three-different-pipelines) | Fields and battles already track where shadows should sit. Only the overworld has a projection pass. |
| [Test filtering by material](#filtering-experiment) | All sampled terrain bindings have smaller levels. Enabling them broadly softened detail. A separate scan found large changes in some field masks. |

[Scope](#scope-and-baseline) · [Rollout checks](#verification-and-release-criteria) · [Reproduction](#repeating-the-measurements)

## What to build first

These are rough engineering estimates for one developer familiar with the
code. Each row describes a reviewable pilot, including focused checks.
They exclude full costume coverage, art production and platform certification.

| Priority | Pilot | Expected result | Effort | Confidence and main risk |
| --- | --- | --- | ---: | --- |
| 1 | Mark visible intersections in repeatable battle and field shots | Separate simulation errors, skinning, outlines and intentional overlaps | 2–4 days | High. Raw contact counts overstate visible defects |
| 1 | Regal shoulder and Lloyd cape collision on the rendered pose | Reduce fabric entering moving arms, shoulders and head | 7–12 days | Medium. A simple shoulder prototype helped some poses and worsened others |
| 1 | Retune three arena lights using content overrides | Stronger facial modelling and better fit to the environment | 1–3 days | High. A direction that works from one camera can hide a face from another |
| 1 | Height-aware soft contact shadows in one arena and one field | More convincing foot contact, jumps and landings | 3–6 days | High on flat ground. Watch slopes, ledges and layered floors |
| 2 | Per-pixel toon light and one spell light | Stable bands on large triangles, nearby actors respond to bright magic | 5–10 days | Medium. Preserve face art, script tints and battle readability |
| 2 | Selective terrain filtering and anisotropy | Reduce crawling detail in motion while keeping sharp surfaces | 3–6 days | Medium. The broad mipmap experiment failed the static detail check |
| 2 | One projected actor shadow on a tagged arena floor | Directional silhouettes without darkening effects | 8–15 days | Medium. Requires receiver classification and a new binding path |
| 3 | Reconstruct normals on one rigid scenery set | Test local light on sufficiently detailed geometry | 1–3 weeks | Low for a global rollout. Most scenery lacks useful normal variation |
| Defer | Full garment meshes, physically based materials, temporal reconstruction | Separate research and content projects | Multi-month scope together | New art inputs, history buffers, collision and platform work |

**First milestone.** Budget roughly 3–5 developer-weeks for the first four
pilots, a common comparison route and review. Prioritize a reduction in
visible clipping during movement. Keep the current appearance selectable
and make each enhancement independently switchable during development.
Use a second trial on short panels and layered coats to estimate the full
costume rollout.

## Scope and baseline

The baseline is the corrected Steam import in `local/steam-assets` with no
default mods. The [importer](../crates/importer/src/corrections/README.md)
already restores two-band shading, secondary motion, reflection, refraction
and selected texture filters. The [optional GameCube augmentation](installation.md#optional-gamecube-augmentation)
changes some art again. Keep it as a separate comparison. No original retail
executable or disc session was captured here. The measurements below show
what can change relative to today's Resonance build.

Keep two review tracks. For **fidelity**, compare the existing path with
registered scenes from the [Dolphin oracle](../tools/oracle/README.md) at
640×480 framebuffer output with matching map, camera, story and pose.
Check replay format compatibility before reusing historical cases. For
**enhancements**, compare against the same Resonance checkpoint, tick,
camera, resolution and AA setting. A deliberate visual improvement is
allowed to differ from the original. Combat and event state must match.

This audit used local asset decoding, actual battle pose sampling, two
battle lineups, matched replays and a temporary offline collision experiment.
All visual experiments ran on Vulkan **llvmpipe**, a software adapter.
They establish code paths and image differences. GPU cost, player preference
and retail parity remain open. Shipping code, the original save archive,
imported assets and default settings were left intact.

## Cloth and other secondary motion

### What the rigs can do

The [importer](../crates/importer/src/character_dynamics/mod.rs) reads
joint chains and applies [costume-specific presets](../crates/importer/src/corrections/motion/presets.rs).
The [chain definition](../crates/content/src/secondary_motion.rs) contains
a terminal guide in addition to the driven joints. The solver moves a line
of points. Vertex weights make that line look like a wide piece of fabric.

I counted the primary part of each party model once, excluding duplicate
outline passes. “Garment” means an enabled chain whose name contains
`cape`, `cloth` or `skirt`. This approximates the extent of the work.
It misses rigid clothing and can include decorative pieces.

| Imported models | Bodies | All active chains | Bodies with garments | Garment chains | No plane | Plane strength below 1 | At most 3 driven joints |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Battle party | 55 | 140 | 27 | 71 | 27 | 6 | 37 |
| Field party | 63 | 197 | 33 | 90 | 41 | 6 | 45 |

Kratos accounts for 14 missing battle planes, Regal 6, Sheena 4, Genis 2
and Raine 1 across all outfits. Missing planes are a triage signal. Lloyd's
default cape already has a plane for each of its two ten-joint strips.
Raine has eight mostly two-joint chains with planes. Both can still cross
other surfaces. A chain with two driven joints has little room to bend
around a moving thigh.

**Where contact is lost.** [Simulation::advance and Environment::constrain](../crates/content/src/secondary_motion/simulation.rs)
combine damped motion, gravity, attraction to the animation and external
forces. Ten length-relaxation passes at 0.45 precede one projection against
an optional plane and a floor. A bone orients the plane, but distance is
measured from the chain root. This cannot describe the volume of a turning
arm or two legs passing under a skirt. Only the free points get projected.
Even perfectly legal endpoints can span a limb, and a wide hem can intersect
while its centerline clears.

The relaxed path used by fields and fighters resets the pin at the start
of each pass. The last length correction can move it again. It also skips
the final reach clamp used by the stricter path. A final contact can stretch
the chain. Measure both errors before changing this behavior. An extra
length clamp alone can pull the cloth back into the body.

### How often the geometry crossed

I sampled the production [battle model sampler](../crates/battle/src/model.rs)
on seven default outfits, twelve clips each. Each isolated clip held its
opening pose for 120 ticks, then advanced half an authored frame per tick
through the endpoint. The actor stayed in place at unit scale with no
wind, equipped models or action transitions. The comparison cleared all
secondary chains and their pose overrides. This includes hair and changes
how the authored pose is used. It is a diagnostic control.

Of **3,516 paired poses**, 571 flagged only with secondary motion enabled,
230 only with it disabled, 1,726 in both and 989 in neither. Raising the
minimum intersection span from 0.25 to 1 model unit still flagged 2,232
poses with motion and 1,903 without. A flag in both versions can involve
different triangles. Inspect the base pose, weights and seams before
assuming that more simulation will remove it.

The run clip illustrates why movement matters. The moving trial translated
the actor along battle +Z at the character's profile run speed after four
warm-up cycles. The raised setting floored ordinary cape and cloth attraction
at 0.20. The columns count poses with at least one flagged crossing.
Compare within each pair because warm-up and translation both change.

| Default outfit | Samples | Stationary actor | Stationary, motion off | Moving actor | Moving, raised attraction | First surfaces to inspect |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Lloyd | 25 | 24 | 0 | 2 | 7 | Head, upper back and wrists |
| Regal | 37 | 37 | 0 | 26 | 16 | Shoulder and upper arm |
| Kratos | 25 | 8 | 0 | 0 | 0 | Sleeves and forearms during turns |
| Zelos | 33 | 12 | 7 | 0 | 3 | Lower leg |
| Raine | 33 | 33 | 33 | 32 | 25 | Thighs and other coat panels |
| Colette | 33 | 33 | 33 | 33 | 33 | Hip and shoulder attachments |
| Sheena | 37 | 37 | 37 | 37 | 37 | Hip, arm and hand |

Regal improved under stronger attraction, while Lloyd and Zelos regressed.
Raine's flagged poses fell from 32 to 25 but intersecting triangle pairs
**rose** from 636 to 736. Avoid a universal spring setting. Sheena and
Colette warrant checking which surfaces are intended to meet.

**What a flag means.** I skinned each primary body using the sampled global
bone matrices and inverse bind matrices. Every vertex of a candidate cloth
triangle had at least 75% summed weight on garment drivers. Every vertex of
the opposite triangle had at most 0.000001 weight on any secondary node,
including guides. The test required two strict edge-to-triangle crossings
in the two directions combined, with a shared span of at least 0.25 model
unit. The span is the length of the intersection line. Penetration depth is unknown.
This excludes many shared seams, mixed weights, rigid pieces, cloth against
other simulated cloth and the outline. It can count hidden faces or another
part of the costume. There is no camera, alpha test or occlusion in this
metric. **It cannot estimate the percentage of play with visible clipping.**

### A battle check and a small collision prototype

I also used the [recorded battle palettes](../crates/presentation/src/battle/capture.rs)
from the Volt fight. With save 039's original team, Lloyd flagged at combat
ticks 1 and 90, Raine at 1 and Zelos at none of 1, 35 and 90. For a second
run I changed only the formation order in a temporary copy of that save.
Across eleven sampled ticks, Lloyd flagged 3 times, Regal 5, Sheena 10 and
Raine 5. All four wore default costumes. Regal was clear through tick 75,
then flagged during approach at 90 and actions at 105, 120, 150 and 180.
These are good poses to review before tuning an idle preview.

**Can a cheap correction help?** For Regal I fitted one capsule per side
from `shoulder` to `uj01-arm-01`. The upper end of measured shoulder vertex
distances was about 10.7 model units. I tried radius 11 and rotated each
four-joint cloth strip around its existing pin as one piece, at most 12°.
Four damped least-squares updates reduced inward distances to that capsule.
One version sampled just the joints. The other included fabric width by
using skinned cloth vertices and triangle centers instead. I then skinned
the mesh again and independently measured actual triangle crossings.

| Regal, offline | Moving run, poses flagged | Moving run, pairs | Battle, poses flagged | Battle, pairs | Worst battle span |
| --- | ---: | ---: | ---: | ---: | ---: |
| Current | 26/37 | 274 | 5/11 | 172 | 5.12 |
| Joint samples | 24/37 | 140 | 5/11 | 129 | 3.78 |
| Fabric samples | 19/37 | 124 | 5/11 | 138 | 6.77 |

Fabric samples cut the moving-run pair count by **55%**. The correction
also made tick 105 worse, from 17 pairs to 20, and moved some vertices by
over 10 units. Relaxing the rotation limit to 20° brought the moving run to
13 flagged poses but moved a vertex almost 17 units. Across Regal's 588
stationary samples, the 12° fabric variant reduced flagged poses from 347
to 315 while increasing the pair count in 62 poses. None of the previously
clear poses became flagged. This is a feasibility probe on copied matrices.
It omits time continuity and the corrected pose was never displayed.
**The rigid rotation is unsuitable for release.** It can trade contact at
the shoulder for contact elsewhere. Use multiple body regions and distribute
the corrections.

### Implementation path

1. **Identify what is visible.** Replay at normal speed and step through
   the same views with the outline hidden, the ordinary pose frozen and
   the cloth triangulation highlighted. Show pins, planes, candidate
   capsules, edge samples and previous positions. Mark visible skin poking
   through separately from shell bleed, authored seams, floating cloth and
   alpha sorting. For crossings present without dynamics, inspect bind
   weights and clip keys first. Fix persistent buried vertices locally.
   Evaluate both costume and outline geometry after a mesh edit.
2. **Protect combat.** [The battle model](../crates/battle/src/model.rs)
   uses `shown.bones` for `reception_points`, `weapon_hand` and `anchor_at`.
   A graphics option that changes those matrices can move gameplay queries.
   Keep the existing simulation authoritative. In the first pilot copy only
   the required palette into presentation-owned scratch space after pose
   sampling and before [`sample_battle`](../crates/presentation/src/battle_view.rs).
   Use the same corrected pose for body and shell. Leave weapon sockets,
   hit checks, event anchors and simulation state untouched. Compare gameplay
   observations with the option on and off.
3. **Fit proxies per rig.** Start with torso, clavicle to upper arm and
   upper arm to elbow for Regal. Add neck, head, upper back and forearms
   for Lloyd. Try pelvis and separate thighs for Raine and Sheena. Specify
   named endpoint joints, local offsets, radius, thickness and affected
   chains. Bind and validate once alongside [`Definition::prepare`](../crates/content/src/secondary_motion/document.rs).
   Validate finite values, scale, lengths, missing joints, active chain
   references and upper bounds. Keep optional data absent for old rigs.
   Explicitly include proxy bones in the field rig's sampled node set.
   Start with a local override. A shipped format extension requires a
   compatibility decision for strict content readers and older mods.
4. **Solve the fabric's reach.** In a stable order, alternate length,
   bend and collision corrections. Hold the root fixed, respect locks and
   the authored guide, and limit angle and displacement per joint. Test
   closest points along each segment against moving capsules, then a few
   weighted edge samples for wide panels. Apply corrections to nearby
   free joints according to their influence. Recheck all affected regions,
   track residual penetration and stretch, and fall back on invalid poses.
   Use lateral links only across genuinely connected panels. Keep separate
   cape tails free. A short chain that still cuts corners needs weights,
   another joint or a local pose correction.
5. **Handle motion between frames.** [Battle interpolation](../crates/presentation/src/battle/interpolation.rs)
   and [field interpolation](../crates/presentation/src/sparse_animation/affine.rs)
   preserve animated pins while blending inertial shapes. Clear endpoints
   can cross between ticks. Recheck the interpolated visual pose. If fast
   attacks tunnel, sweep against previous and current capsule positions or
   substep the worst contacts. Keep any evolving state on fixed updates,
   clone it for prediction, remove inward relative velocity after contact
   and limit tangential friction. Preserve ordered impulses, pause,
   hit-stop, reset, catch-up and teleport behavior. Never advance on a
   redraw. The existing per-tick gravity, damping and attraction need
   rescaling if subdivided. [Small Steps in Physics Simulation](https://mmacklin.com/smallsteps.pdf)
   motivates an XPBD substep experiment if stiffness remains a problem.
   The current solver is different, so measure before adopting it.

**Porting boundaries.** [Fighters](../crates/battle/src/model/secondary.rs)
use Y-up with a floor at Y=5. Equipped tassels use Z gravity with that same
Y floor. [Field rigs](../crates/presentation/src/secondary_motion.rs)
use Z-up, carrier transforms, scripted forces, retained state while disabled
and a 300-update settling path. Field forces supply no floor. Sample the
actual supporting surface if adding a floor there. Check boats, steps,
rebasing, offscreen re-entry and collapsed transforms. Keep [overworld](../crates/presentation/src/overworld/motion.rs),
[preview](../crates/presentation/src/model_preview/motion.rs) and
[field weapons](../crates/presentation/src/field_weapons.rs) consistent.

**Beyond cloth.** Reuse the same contact data for long hair against the
neck, back and pauldrons after garment trials. Limit extreme accessory
swings around compatible mounts. For foot sliding, start with
[existing sole samples](../crates/game/src/battle/model.rs) and
`ModelFrame::ground_soles`. Measure foot speed during planted intervals
and height over the field support plane. Try a short, blended visual ankle
and knee correction on slopes. Disable for airborne, carried and scripted
poses. Keep root motion, walkmesh, attack reach and knockback unchanged.
Full ragdolls would break authored pose timing and attachment assumptions.

## Lighting and shadows

### Where new light will show

A GLB normal attribute can be a placeholder. I checked the values in each
referenced primitive. A component range under 0.001 on all axes counted as
constant. Counts include repeated references and both terrain variants.
The body rows exclude shells. No scanned primitive supplied tangents.

| Geometry | Documents | Primitives | Constant normals | Varying normals |
| --- | ---: | ---: | ---: | ---: |
| Field scenery | 509, of which 502 have parts | 17,590 | 17,586 | 4 |
| Arena layers | 84 | 1,863 | 1,863 | 0 |
| Both overworlds | 228 | 3,736 | 3,736 | 0 |
| Battle party | 55 | 427 | 118 | 309 |
| Field party | 63 | 484 | 136 | 348 |

In field scenery 17,553 primitives use the same `(0, 1, 0)` direction.
Every arena and terrain primitive scanned uses that direction as well.
The four varying field primitives are in Island Ranch 0229 and Meltokio
0379 and 0403. They are useful controls for a normal visualization.
A constant normal can be correct for a flat patch. Applying a new diffuse
light directly across this catalog would still give many unrelated walls,
floors and props the same response. Characters have much better inputs.

The [Steam model reader](../crates/importer/src/model/mesh.rs) reads normals
from both rigid and skinned vertex data, and the [GLB writer](../crates/importer/src/model/glb.rs)
exports them. Preserve the source values through content classification.
[The actor importer](../crates/importer/src/actor_model.rs) uses constant
normals as one clue that a rigid model with a collision floor can use a
single pass. Rebuilding normals too early could cause a new outline to
appear. Derive enhanced normals after that decision or in a separate
render mesh.

**Arena experiment.** Of 84 arena declarations, 83 use `[300, 800, -200]`
for `light_position`. Triet Ruins 1 places the light at `[0, -2000, 0]`.
For Temple of Lightning 2 I overrode just that position with
`[-600, 200, 600]` as a
directional stress test. I passed a temporary mod to a local copy of
`battle_capture` through its existing recording options. At Volt ticks
1, 35 and 90 the recorded observation JSON matched exactly. At 1280×720,
12,094, 13,076 and 45,283 pixels respectively changed by more than four
byte values in at least one RGB channel. At tick 35 more of Lloyd's face
and sword become bright while the background and HUD look unchanged.
This proves an immediate content lever. The trial direction is deliberately
extreme. Tune light placement against the painted environment in an outdoor
arena, a warm interior and a dark encounter, checking both facing directions.

**Field lighting.** [`character_light`](../crates/game/src/field.rs)
resolves live actor state and ground regions. [`light_uniforms`](../crates/presentation/src/field_view.rs)
handles relative, world and actor positions and quantizes both shade colors
to five bits per channel. Separate [scenery lights](../crates/presentation/src/field_lighting.rs)
target specific actors, respect a gate and hold up to two positions.
Only Toize Valley Mine 0414 and Temple of Lightning 0478 declare this
environment recipe in the scan. That count excludes actor lights and script
tints. These rooms are regression cases before extending the mechanism.

**Character shader.** The [vertex stage](../crates/presentation/src/native_surface_vertex.wesl)
computes a rounded diffuse coordinate per vertex and reuses the normal
varying for ramp coordinates or scenery illumination. The [fragment stage](../crates/presentation/src/title_surface.wesl)
looks up the toon weights and performs byte-sensitive color operations.
The battle path supplies shade values 49 and 66 and a light strength of 192
for lit models. Keep the two bands and authored colors. An enhanced variant
can pass a real world normal, normalize it safely per fragment, compute the
light direction there and soften only the band boundary over roughly one
pixel. Handle singular skinned transforms and leave eyes, outlines, unlit
passes, material masks and scripted fades alone. Compare slow turns on faces
and large garments for band popping and triangular facets.

Then try one bounded local light attached to a spell. Use existing effect
position, age and intensity with a smooth fade and a hard radius limit.
Select sources once per actor with stable tie-breaking. Keep the contribution
small and apply it before fog. Check [stage color and unison transitions](../crates/presentation/src/battle_view/stage_color.rs),
hit flashes, summons and pause. Avoid making additive sprites illuminate
themselves.

**Scenery.** For a single opaque rigid room, derive triangle normals,
reject degenerate triangles and smooth across shared geometry only where
creases, winding and materials permit. Inspect a false-color normal view
before lighting. Exclude billboards, layered cutouts, reflections, water
and painted highlights. A subtle light gradient or artist-authored local
color often needs less reconstruction. Normal maps would also need a
consistent tangent basis, UV seam policy and new textures. Treat that
as an art project.

### Shadows in three different pipelines

- [Fields](../crates/presentation/src/field_shadow.rs) project textured
  contact quads using floor queries, slope and attachment logic. Preserve
  local art, script visibility and moving platforms. Try a soft outer
  footprint and smaller dark contact near the planted foot. Fade with
  separation from the support plane and break up the quad at ledges.
- [Battle](../crates/presentation/src/battle_view/shadows.rs) measures
  selected animated `shadow_bounds`, excluding carried artwork by design.
  Keep those exclusions. Test softening and attenuation with height before
  changing radius, especially on spins, jumps, knockdowns and flying enemies.
- [Overworld](../crates/presentation/src/overworld/shadows.rs) already
  projects an orthographic 1024² map over a 1536-unit region following
  the player or vehicle. The shader unpacks depth and coverage. Evaluate
  projection stability when panning and the water boundary before spending
  memory on a larger map.

**Projected shadow pilot.** Pick one flat, opaque arena floor and one
directional light. Tag casters and receivers explicitly. Render the
posed body with alpha rejection into a single small map, omit the outline
and particles, bias for reversed depth and soften the edge. Keep only a
faint near-foot contact where the projection already darkens the floor.
Avoid projecting across stairs, painted skies, doors, water and foreground
layers. Use the existing contact path when no receiver qualifies.

The overworld implementation is a reference. Its [bindings](../crates/presentation/src/surface_bindings.wesl)
at 6 and 7 carry the shadow texture and sampler, while the character
variant uses them for toon lookup. The overworld vertex path also packs
shadow coordinates and view depth into the world-position varying.
A field or battle receiver needs an explicit shader layout, projection,
caster pass, clearing and lifetime rules. Do not silently repurpose the
toon slots or assume that two shadow views can coexist.

## Image quality and rendering cost

[Resonance's native renderer](../crates/presentation/src/native.rs)
uses Bevy 0.20.1 and the workspace's wgpu 30.0.1 fork. It builds an ordered
list of draws, material records, skinning palettes and streamed geometry.
The [render passes](../crates/presentation/src/native/render.rs) handle
scene captures, multisampled depth, refraction, compositing and overlays.
Scene color is `Bgra8Unorm` with a `Depth32Float` reversed depth buffer.
The [final conversion](../crates/presentation/src/native_flat.wesl)
and existing effects depend on the encoded color path. Adding ordinary
Bevy lights or a camera post-process alone will miss these custom surfaces.

### Filtering experiment

[Sampled images](../crates/presentation/src/scene/sampled.rs) share GPU
storage across sampler views. A binding without `mipmapped` exposes just
the base level. A mip is a smaller prefiltered copy used when a texture
covers fewer pixels. Across 4,739 distinct resolved texture files I decoded
the available levels with the project's KTX2 reader. The table counts
color and multiply **bindings**, including repeated references. Three
levels means the original plus two smaller levels.

| Group | Bindings | Point to 3 levels | Select mips | Linear, mips off, fully opaque at all 3 levels |
| --- | ---: | ---: | ---: | ---: |
| Field scenery | 17,609 | 17,510 | 55 | 11,342 |
| Arenas | 1,846 | 1,823 | 0 | 1,040 |
| Overworld terrain | 3,961 | 3,961 | 0 | 3,538 |
| Battle party | 309 | 309 | 0 | 275 |
| Field party | 351 | 351 | 0 | 314 |

**What happens if we enable them?** A temporary mod enabled mipmaps on
terrain and selected field materials with linear minification and
magnification. Each replay used a settled frame and four one-update
movements. All 15 pairs of observation files matched. Here are the settled
frames, with a higher-resolution stock comparison on the two most affected
scenes.

| Scene | Pixels changed by >4 in any RGB channel at 720p | Mean absolute error, stock → mips | Detail region error, stock → mips |
| --- | ---: | ---: | ---: |
| 008 · Sylvarant close view | 0 of 921,600 | — | — |
| 076 · Tethe'alla alternate view | 54,821 | 1.09 → 1.15 | Forest 2.33 → 3.07 |
| 082 · Sybak 0445 | 37,272 | 0.78 → 0.99 | Bookshelves 1.16 → 1.83 |

The reference is the average of each 2×2 block of **encoded RGB bytes**
from the stock 2560×1440 replay with matching observations. Error is mean
absolute difference per channel on 0–255. Patches in 1280×720 coordinates
are `[20,390) × [175,235)` and `[640,930) × [0,260)` respectively.
This is a static sampling proxy. It favors the stock art and cannot judge
temporal shimmer. The softer forest has less frame-to-frame change, but
ordinary camera motion and blur also lower or raise that metric. Compare
longer, motion-aligned pans before claiming an improvement.

**Why allowlist materials.** I checked 11,618 linear field bindings with
mipmaps disabled, three available levels and alpha cutoff 129. In 43
references to 18 files, whole-image alpha coverage changed by over five
percentage points at a smaller level. Izoold 0354 `part-2-texture-3.ktx2`
went from 64.16% to 61.72%
to 95.31% of texels passing the cutoff. Actual coverage also depends on
UVs, filtering, tint and secondary textures. Even fully opaque images can
be atlases. A blend flag alone is insufficient to identify transparency.
All 1,863 arena materials declare blending.

**Next trial.** Start with a few opaque, repeating ground textures viewed
at grazing angles. Compare base, existing levels and moderate anisotropic
filtering on eligible linear samplers. Include the anisotropy setting in
the sampler cache key, fall back on unsupported hardware, and refresh
resident views. Use a longer mip chain only where minification justifies it.
Keep UI, eyes, mouths, nearest-filter art, animated rectangles and masks
under their authored policy. Generate padded per-tile levels or test
[coverage-preserving alpha mips](https://www.ludicon.com/castano/blog/articles/computing-alpha-mipmaps/)
on isolated cutouts before extending to foliage. Keep the existing
[import corrections](../crates/importer/src/corrections/filters.rs).

### Other improvements worth testing

| Area | Practical next step | Constraint |
| --- | --- | --- |
| Edges and fine detail | Compare existing MSAA 4×, higher supported MSAA and SMAA Ultra/S2x. Trial a 1.5× scene render with a filtered resolve before UI | [Spatial AA](../crates/presentation/src/anti_aliasing.rs) already has fallbacks. 1.5× on both axes costs 2.25× the scene pixels. Rescale refraction offsets, depth access and captures together |
| Outlines | Inspect thin parts at slow zoom. For reconstructed shells retain the expansion direction and bound apparent width over distance | [Shell reconstruction](../crates/importer/src/model/outline.rs) expands shared bind positions. Keep the original shell where supplied, avoid doubling edges, and use the exact same corrected skeleton |
| Textures and models | Replace individual low-detail hero props, ground tiles and close-up faces through opt-in art overrides | Keep original material order, seams, facial atlas cells, transparency, silhouette, UV scroll, skeleton and mounts. Upscaling cannot reconstruct hidden detail |
| Magic, fog and water | Try a restrained half-resolution glow from explicitly tagged spell emitters before UI. Tune existing fog and refraction per scene | An indiscriminate luminance threshold also affects white clothes, outlines, text and scene flashes. Test heat haze and dissolve at all AA modes |
| Ambient occlusion | Prefer manual contact and local vertex shading first. Restrict any screen-space trial to opaque receivers | 3,167 field materials disable depth writes and 13,120 use cutoff above 1. Depth-only occlusion risks halos around shells, hair, foliage and layered sprites |
| HDR, PBR and temporal AA | Defer until there is a measured need and asset plan | Linear HDR requires auditing color arithmetic, blending, fades and output. Temporal filtering needs motion for bones and UVs, history rejection on cuts and special handling for particles and overlays |

Adding a shader variant touches [material keys](../crates/presentation/src/materials.rs),
the CPU and shader record layouts, the [shader validation suite](../crates/presentation/src/surface_shader_tests.rs)
and [field](../crates/presentation/src/field_warm.rs) and
[battle](../crates/presentation/src/battle_view/startup.rs) prewarming.
Use bounded variants and per-draw parameters. Preserve [draw order](../crates/presentation/src/draw_order.rs)
for bodies, shells, faded geometry, effects and UI. Check direct output,
intermediate scene copies, framebuffer captures and window output.

## Verification and release criteria

1. **Cloth.** Label visible clips in moving runs, sharp reversals, attacks,
   jump and landing, injury, victory, scripted gestures and a windy field.
   Compare the same camera at full speed and slow motion. Count visible
   crossing frames, longest consecutive run, exposed area, pin drift,
   stretch and peak tip displacement. Review per outfit. Proposed pilot
   threshold is at least half as many visibly affected frames on the
   labelled problem clips, no new sustained crossing on clean clips and
   no extra popping or stiffness. The offline prototype has yet to meet
   this visual test.
2. **State and timing.** Compare tick, RNG, hit outcomes, weapon and
   event anchors, cameras and save/reload behavior. Check fixed rendering,
   experimental high FPS, interpolation midpoints, pause, hit-stop,
   camera cuts, rapid swaps and catch-up. Keep visual diagnostics separate
   from the authoritative observations. Require existing speculative
   motion checks to stay allocation-free and non-mutating.
3. **Images.** Include a bright outdoor fight, the Volt fight, a dark
   interior, both special field lighting recipes, foliage, water, scripted
   refraction, menus, faces and HUD. Compare supported AA modes at 720p
   and 1080p, then a higher resolution. Require valid nonblank post-fade
   captures. Verify no change in excluded UI or fades. Test with and without
   the optional augmentation and with an older costume override.
4. **Performance.** Follow the [profiling guide](../crates/presentation/README.md)
   on physical Vulkan, DX12 and Metal devices. Record a cold transition and
   three warmed runs, identical settings, median and p95 CPU/GPU timings,
   frame spikes, draw count and [resident memory](../tools/residency_probe.py).
   Budget against 16.67 ms for 60 fps or 8.33 ms for 120 fps. As a starting
   target keep the extra CPU cloth work under 0.5 ms for the full party
   and the basic lighting and shadow changes under 1 ms GPU at 1080p on
   the chosen minimum device. These are proposed targets. Wall-clock logs
   include VSync and stalls.

One additional 1920×1080 four-byte target is 7.9 MiB. Four-sample color
and depth together are about 63.3 MiB before resolves, history, copies
and allocation padding. A 1024² single-sample four-byte shadow target and
four-byte depth cost 8 MiB together. These arithmetic estimates help
compare passes. They do not predict frame time.

### Repeating the measurements

Build [the existing capture examples](../crates/presentation/examples/scenarios/README.md)
and extract the [v33 save archive](../tests/save-archive/README.md) to a fresh
private directory. The following illustrates a stock run in a POSIX shell.
Use fresh regular directories and a locally imported library.

```sh
cargo build --offline --locked --profile test -p resonance-presentation \
  --example checkpoint_replay --example battle_capture
out=$(mktemp -d)
python3 -m zipfile -e tests/save-archive/v33.zip "$out/slots"
printf '%s\n' '{"version":2,"steps":[{"do":"wait","until":{"kind":"loaded_scene_ready"},"max_updates":720},{"do":"hold","updates":40,"keys":[]},{"do":"capture","name":"settled"}]}' > "$out/still.json"
target/debug/examples/checkpoint_replay "$out/slots/saves/slot-082.json" \
  "$out/still.json" "$out/sybak" local/steam-assets 1280x720 --paranoid
```

- Repeat for 008 and 076. For the filtering experiment append four
  repetitions of a one-update `hold` with `keys: ["up"]` followed by
  a uniquely named capture. Use `--mod` with copied scene declarations
  overriding `mipmapped` on linear color and multiply bindings, and a
  separate output directory. Verify `recording.json` is complete and
  valid and compare each observation JSON before comparing pixels.
- For battle use `battle_capture SAVE REPLAY OUTPUT local/steam-assets 46 65 1280x720`
  with slot 039. Wait for `battle/formations/volt` in combat at each tick
  then capture. The alternate formation permutes the original seven slots
  by zero-based indices `[0,5,4,2,1,3,6]`, sampled at ticks 1, 15, 30, 45,
  60, 75, 90, 105, 120, 150 and 180. The stock battle example has no
  `--mod` flag. The light trial set `CheckpointRecordingOptions.mods`
  in an external copy.
- The twelve isolated motions were `idle`, `run`, `walk`, `guard`, `hurt`,
  `jump`, `backstep`, `get-up`, `falling`, `taunt`, `knocked-down` and
  `slot-30`. Bind each motion's joint map and pose-chain selections,
  start a fresh sampler per clip and compare identical timestamps.
- Focused existing library checks passed in content, battle and
  presentation (43). Eight normally ignored rendering checks also passed
  under software Vulkan with `WGPU_SETTINGS_PRIO=webgpu`, including
  sampler storage, shadows, spatial AA, depth and UI. The cooked-field
  AA check initially failed with the adapter's default feature selection.
  With the compatible profile it passed but saved a fully black frame.
  I excluded that image from visual evidence and used the post-load
  replays above. No full workspace or physical GPU run was performed.
