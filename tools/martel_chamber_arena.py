"""Rebuild the Glass Choir battle arena and the Golem's glass effects."""

import argparse
import json
from math import cos, pi, sin, tan, tau
from pathlib import Path

from martel_chamber import (
    BLOCKS,
    BORDER,
    DEFAULT_OUTPUT,
    PAVING,
    TOP,
    Mesh,
    gallery,
    panel,
    polar,
    round_tile,
    shade,
    shaft,
)

ARENA = "battle/arenas/martel-chamber"
BAYS = 12
WALL = 1430
HALF = WALL * tan(pi / BAYS)


def rotunda(out):
    floor, seal, trim, shell = (Mesh(s) for s in ("stone", "seal", "edge", "vault"))
    # Inlaid altar seal, clay paving and the same braid as the field.
    round_tile(seal, 0, 0, -1, 397, (345, 348, 318), 0xFFFFEC)
    trim.band(0, 0, -1, -1, 394, 411, (0xB28D48, 0xF5D487), 96)
    for i in range(48):
        a, b = tau * i / 48, tau * (i + 1) / 48
        # Beyond the gold lip, continue the paving one step lower. A cast
        # at the rim can put the outer row of glass 485 units past the edge.
        for r, s, z, rect, light, dark in [
            (410, 642, -1, PAVING, 0xFCE7CE, 0xFCE7CE),
            (642, 806, -1, PAVING, 0xF2E0C0, 0xF2E0C0),
            (806, 872, -1, BORDER, 0xFFE6A5, 0xFFE6A5),
            (872, 921, -1, TOP, 0xEED8B0, 0xEED8B0),
            (925, 1008, -9, BORDER, 0x695436, 0x90744B),
            (1008, 1188, -9, PAVING, 0x766A57, 0x5E584F),
            (1188, 1368, -9, PAVING, 0x5E584F, 0x373635),
            (1368, 1490, -9, BLOCKS, 0x373635, 0x151619),
        ]:
            panel(
                floor,
                rect,
                [
                    polar(0, 0, z, r, a),
                    polar(0, 0, z, r, b),
                    polar(0, 0, z, s, b),
                    polar(0, 0, z, s, a),
                ],
                [light, light, dark, dark],
            )
        # The nearest arches fade out, exposing the supporting wall under the rim.
        for z in range(-609, -9, 120):
            panel(
                floor,
                BLOCKS,
                [
                    polar(0, 0, z, 1490, a),
                    polar(0, 0, z, 1490, b),
                    polar(0, 0, z + 120, 1490, b),
                    polar(0, 0, z + 120, 1490, a),
                ],
                0x41392D,
            )
    for r, s in [(639, 645), (803, 809), (870, 876)]:
        trim.band(0, 0, 0, 0, r, s, (0x433622, 0xBC9960), 96)
    trim.band(0, 0, 0, -5, 919, 933, (0xCCA165, 0x564528), 96)
    trim.band(0, 0, -5, -25, 933, 933, (0xA58054, 0x302719), 96)
    # The near half of the shell faces away from the camera. The distant
    # half closes the vault when the view swings between two arches.
    joints = []
    for i in range(BAYS):
        yaw = tau * i / BAYS
        joints.append((f"bay-{i:02}", [-WALL * sin(yaw), WALL * cos(yaw), 0], yaw))
        a = yaw + pi / 2 + pi / BAYS
        b = a - tau / BAYS
        # The wide view during Glass Choir can see past the outermost arch.
        radius = (WALL + 550) / cos(pi / BAYS)
        shell.face(
            [0x060707, 0x060707, 0x182118, 0x182118],
            polar(0, 0, -640, radius, a),
            polar(0, 0, -640, radius, b),
            polar(0, 0, 1120, radius, b),
            polar(0, 0, 1120, radius, a),
        )
        shell.face(
            0x141910,
            polar(0, 0, 1120, radius, a),
            polar(0, 0, 1120, radius, b),
            (0, 0, 1570),
        )
    floor.write(out / "dais.glb", seal, trim, shell, joints=joints)
    return joints


def bay(out):
    stone, carving, pillars, bronze, glow = (
        Mesh(n) for n in ("wall", "arch", "pillar", "gilt", "light")
    )
    gallery(stone, carving, -HALF, HALF, 0, -48)
    # One column per panel. The neighboring panel supplies its other jamb.
    shaft(pillars, -HALF + 24, -62, -120, 84, 906)
    shaft(pillars, 0, -168, -410, 79, 475)
    for a, b, r, s, color in [
        (64, 84, 83, 98, (0x655137, 0xB49259)),
        (84, 101, 98, 97, (0x4B3724, 0xF5DFA8)),
        (101, 106, 97, 64, (0xB29555, 0xF9D280)),
        (106, 128, 64, 43, (0xF5B456, 0xFFFAAD)),
        (128, 178, 42, 19, (0xFFE998, 0xFFF9DA)),
        (178, 212, 19, 0, (0xFFF9DA, 0xFFBB55)),
    ]:
        bronze.band(0, -168, a, b, r, s, color, 12)
    glow.halo(0, -219, 147, 200, 215, 0xFFCD65, 126)
    glow.halo(0, -222, 151, 82, 107, 0xFFFFBF, 184)
    stone.write(out / "arcade.glb", carving, pillars, bronze, glow)


def model(mesh, textures, materials):
    return {
        "mesh": f"{ARENA}/{mesh}.glb",
        "textures": [
            f"fields/martel-temple-0{field}/textures/part-0-texture-{slot}.ktx2"
            for field, slot in textures
        ],
        "materials": [{"draw_order": i, **m} for i, m in enumerate(materials)],
    }


def arena(out):
    out.mkdir(parents=True, exist_ok=True)
    joints = rotunda(out)
    bay(out)

    def surface(i):
        return {"color": {"texture": i}, "cull": "none"}

    base = model(
        "dais", [(307, 0), (309, 1)], [surface(0), surface(1), {"cull": "none"}, {}]
    )
    wall = model(
        "arcade",
        [(307, 0), (309, 0), (307, 1)],
        [
            surface(0),
            surface(1),
            surface(2),
            {"cull": "none"},
            {"blend": True, "depth_write": False, "cull": "none"},
        ],
    )
    # Each joint can fade independently as the view turns.
    doc = {
        "light_position": [300, 800, -200],
        "actor_color": [64, 64, 68, 255],
        "fog": {"color": [21, 24, 17, 255], "start": 650, "end": 4650},
        "fade_step": 255,
        "layers": [{"name": "rotunda", "model": base}]
        + [
            {"name": f"arch-{i:02}", "joint": joint, "minimum_alpha": 0, "model": wall}
            for i, (joint, _, _) in enumerate(joints)
        ],
    }
    (out / "arena.jsonc").write_text(
        json.dumps(doc, indent=2) + "\n", encoding="utf-8", newline="\n"
    )


def crystal(mesh, foot, waist, tip, radius, twist):
    """Split each face at a different height to give the glass sharp reflections."""
    x, y, z = waist
    corners = [
        polar(x, y, z + dz * radius, radius, twist + i * tau / 6)
        for i, dz in enumerate((0.6, -0.5, 0.1, 0.8, -0.8, 0.25))
    ]
    # The effect supplies the color. Keep the edges bright enough to catch white.
    for i, tint in enumerate((0x456082, 0xD5F6FF, 0x223653, 0x779FC1, 0x374463, 0xB4D3E5)):
        a, b = corners[i - 1], corners[i]
        cut = tuple(p + 0.08 * (q - p) for p, q in zip(a, b))
        mesh.face([tint, 0xFFFFFF, 0xFFFFFF], a, cut, tip)
        mesh.face([shade(tint, 1.65), tint, 0xFFFFFF], cut, b, tip)
        mesh.face([0xFFFFFF, 0x89C4DC, 0xF5FFFF], cut, a, foot)
        mesh.face([tint, shade(tint, 0.48), 0xE2FCFF], b, cut, foot)


def glass(out):
    # The bottom points sit below the arena so the roots have width at floor level.
    cluster = Mesh("outcrop")
    crystal(cluster, (-8, 0, -112), (6, 0, 115), (21, -5, 216), 39, 0.2)
    crystal(cluster, (4, 3, -64), (-35, 7, 62), (-64, 15, 143), 23, 1.1)
    crystal(cluster, (3, 0, -53), (28, -18, 38), (62, -32, 96), 21, 2.8)
    cluster.write(out / "cluster.glb")
    # Center the loose pieces on their pivot so they can tumble in flight.
    shard = Mesh("shard")
    crystal(shard, (0, 0, -65), (0, 0, 18), (4, -2, 65), 25, 0.4)
    shard.write(out / "shard.glb")


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument(
        "--output", type=Path, default=DEFAULT_OUTPUT, help="mod directory to write"
    )
    root = args.parse_args().output
    arena(root / ARENA)
    glass(root / "battle/effects/martel-chamber/glass-choir")
