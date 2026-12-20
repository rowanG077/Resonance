"""Build the field and the two moving props for the Glass Choir.

The hall teleporter and the block room cube come from the installed library.
Run from the repository root with Python 3.10+.
"""

import argparse
import itertools
import json
import struct
from math import cos, floor, pi, sin, tau
from pathlib import Path

DEFAULT_OUTPUT = Path(__file__).absolute().parents[1] / "mods/martel-chamber"
GOLD = 0xFFCE76
SEA, AQUA = 0x348BA1, 0x76FFF4
WHITE = 0xFFFFFF


def shade(color, factor):
    return sum(
        min(255, round(((color >> bit) & 255) * factor)) << bit for bit in (16, 8, 0)
    )


def polar(x, y, z, radius, angle):
    return x + radius * cos(angle), y + radius * sin(angle), z


def metal(color, a):
    """Two cool reflected windows and a much narrower key light."""
    return shade(
        color,
        0.68
        + 0.26 * cos(a + 2.2)
        + 0.21 * cos(4 * a - 1)
        + 0.46 * cos(4 * a + 1.4) ** 18,
    )


class Mesh:
    """One material's indexed triangle list, shaded in vertex colors."""

    def __init__(self, name):
        self.name = name
        self.positions, self.colors, self.indices = [], bytearray(), []
        self.uv, self.uv2 = [], []

    def face(self, color, *vertices, alpha=255, uv=None):
        start = len(self.positions)
        self.positions.extend(vertices)
        for i in range(len(vertices)):
            tone = color if isinstance(color, int) else color[i]
            opacity = alpha if isinstance(alpha, int) else alpha[i]
            self.colors.extend((tone >> 16, tone >> 8 & 255, tone & 255, opacity))
        if uv is not None:
            self.uv.extend(uv)
        for i in range(1, len(vertices) - 1):
            self.indices.extend((start, start + i, start + i + 1))

    def band(self, x, y, bottom, top, r0, r1, color, n=24):
        """One lathed strip in a column or a raised border."""
        lo, hi = (color, color) if isinstance(color, int) else color
        for i in range(n):
            a, b = tau * i / n, tau * (i + 1) / n
            verts = [
                polar(x, y, bottom, r0, a),
                polar(x, y, bottom, r0, b),
                polar(x, y, top, r1, b),
                polar(x, y, top, r1, a),
            ]
            colors = [metal(lo, a), metal(lo, b), metal(hi, b), metal(hi, a)]
            self.face(colors, *(verts if r1 else verts[:3]))

    def star(self, x, y, z, radius, points, color):
        for i in range(points):
            angle = tau * i / points
            tip = polar(x, y, z, radius, angle)
            hub = (x, y, z + 0.7)
            for sign in (-1, 1):
                corner = polar(x, y, z, radius * 0.37, angle + sign * pi / points)
                tint = shade(color, 1 if sign == 1 else 0.66)
                self.face([WHITE, color, tint], hub, tip, corner)

    def halo(self, x, y, z, width, height, color, opacity):
        """Soft camera-side haze around emitted light, with zero alpha at the edge."""
        for i in range(20):

            def rim(t):
                return (
                    x + width * cos(t),
                    y - height * 0.54 * sin(t),
                    z + height * 0.84 * sin(t),
                )

            self.face(
                color,
                (x, y, z),
                rim(tau * i / 20),
                rim(tau * (i + 1) / 20),
                alpha=[opacity, 0, 0],
            )

    def write(self, path, *layers, ground=False, joints=()):
        data, views, accessors = bytearray(), [], []

        def channel(raw, count, component, shape, **args):
            data.extend(bytes(-len(data) % 4))
            views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(raw)})
            data.extend(raw)
            accessors.append(
                {
                    "bufferView": len(views) - 1,
                    "count": count,
                    "componentType": component,
                    "type": shape,
                    **args,
                }
            )
            return len(accessors) - 1

        # The display rig is Z-up. The collision reader takes glTF Y-up.
        meshes, nodes = [], []
        if not ground:
            nodes.append(
                {
                    "name": path.stem,
                    "children": list(range(1, 2 + len(layers))),
                    "extras": {"resonance_bone": 0},
                }
            )
        for layer in (self, *layers):
            xyz = (
                [(x, z, -y) for x, y, z in layer.positions]
                if ground
                else layer.positions
            )
            coords = b"".join(struct.pack("<fff", *p) for p in xyz)
            pos = channel(
                coords,
                len(xyz),
                5126,
                "VEC3",
                min=list(map(min, zip(*xyz))),
                max=list(map(max, zip(*xyz))),
            )
            attrs = {"POSITION": pos}
            if not ground:
                attrs["COLOR_0"] = channel(
                    layer.colors, len(xyz), 5121, "VEC4", normalized=True
                )
            for index, uv in enumerate((layer.uv, layer.uv2)):
                if uv:
                    tex = b"".join(struct.pack("<ff", *p) for p in uv)
                    attrs[f"TEXCOORD_{index}"] = channel(tex, len(xyz), 5126, "VEC2")
            fmt, component = ("H", 5123) if len(xyz) < 65536 else ("I", 5125)
            indices = channel(
                struct.pack(f"<{len(layer.indices)}{fmt}", *layer.indices),
                len(layer.indices),
                component,
                "SCALAR",
            )
            nodes.append({"name": layer.name, "mesh": len(meshes)})
            if ground:
                nodes[-1]["extras"] = {"role": "ground"}
            meshes.append({"primitives": [{"attributes": attrs, "indices": indices}]})
        # A battle background can mount extra models at named points on the rig.
        for bone, (name, translation, yaw) in enumerate(joints, 1):
            nodes[0]["children"].append(len(nodes))
            nodes.append(
                {
                    "name": name,
                    "translation": translation,
                    "rotation": [0, 0, sin(yaw / 2), cos(yaw / 2)],
                    "extras": {"resonance_bone": bone},
                }
            )
        doc = {
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": nodes,
            "meshes": meshes,
            "buffers": [{"byteLength": len(data)}],
            "bufferViews": views,
            "accessors": accessors,
        }
        header = json.dumps(doc, separators=(",", ":")).encode()
        header += b" " * (-len(header) % 4)
        data.extend(bytes(-len(data) % 4))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(
            struct.pack(
                "<4sIII4s",
                b"glTF",
                2,
                28 + len(header) + len(data),
                len(header),
                b"JSON",
            )
            + header
            + struct.pack("<I4s", len(data), b"BIN\0")
            + data
        )


# y, height, left edge and right edge of each cross-section. Sloping
# stretches get real stair treads over one continuous collision surface.
ENTRY = [
    (-395, 0, -315, 315),
    (-180, 0, -530, 530),
    (295, 0, -530, 530),
    (600, 0, -875, 875),
    (1120, 0, -1310, 1310),
]
EAST = [
    (1120, 0, 540, 1310),
    (1440, 0, 1010, 1630),
    (2130, 240, 1010, 1630),
    (2280, 240, 1010, 1630),
    (2680, 240, 1010, 1630),
]
TREASURY = [(2280, 240, 1630, 2180), (2680, 240, 1630, 2180)]
NAVE = [
    (2680, 240, -1630, 1630),
    (2910, 240, -1630, 1630),
    (3150, 240, -1390, 1390),
]
BRIDGE = [(3150, 240, -266, 266), (3380, 240, -266, 266), (3950, 480, -340, 340)]
CHOIR = [
    (3950, 480, -955, 955),
    (4190, 480, -1195, 1195),
    (5100, 480, -1195, 1195),
    (5480, 480, -815, 815),
    (5750, 480, -815, 815),
    (5980, 480, -525, 525),
    (6410, 480, -525, 525),
    (6640, 480, -295, 295),
]
TOWERS = (-576, 0, 576)
TABLET = (-510, 5520)
PADS = [(0, 0), (6200, 480)]  # y and floor height
INSET = 128
WATERLINE = -790
BED = WATERLINE - 215
# Pixel rectangles on the two 1024px atlases of the neighboring hall.
PAVING = (423, 447, 683, 666)
BLOCKS = (12, 12, 450, 89)
TOP = (150, 349, 322, 389)
STAIR = (12, 12, 450, 89)
COLUMN = (487, 223, 668, 502)
FILIGREE = (678, 60, 989, 113)
BORDER = (440, 377, 568, 418)


def panel(layer, rect, vertices, tint=WHITE):
    u, v, s, t = rect
    layer.face(
        tint,
        *vertices,
        uv=[(x / 1024, y / 1024) for x, y in [(u, t), (s, t), (s, v), (u, v)]],
    )


def slab(layer, rect, x0, x1, y0, y1, z, tint=WHITE):
    panel(layer, rect, [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)], tint)


def round_tile(layer, x, y, z, r, uv, tint=WHITE):
    u, v, extent = uv

    def point(a, t):
        return polar(x, y, z, r * t, a), (
            (u + t * extent * cos(a)) / 1024,
            (v - t * extent * sin(a)) / 1024,
        )

    for i in range(48):
        points = [point(0, 0), point(i * tau / 48, 1), point((i + 1) * tau / 48, 1)]
        layer.face(tint, *(p for p, _ in points), uv=[w for _, w in points])


def shaft(layer, x, y, base, size=94, height=610, *, depth=800):
    # Square piers with a recessed waist and a band of relief at both ends.
    for z, h, r, w, v, t in [
        (-depth, 0, 1, 1, 364, 501),
        (0, 74, 1, 1, 407, 502),
        (74, 108, 1, 0.84, 377, 407),
        (108, height - 114, 0.84, 0.84, 281, 381),
        (height - 114, height - 90, 0.84, 1, 278, 295),
        (height - 90, height, 1, 1, 222, 282),
    ]:
        for i in range(4):

            def corner(j, a, b):
                return polar(x, y, base + b, 1.4142 * size * a, (j - 0.5) * pi / 2)

            tone = [0xAFADA3, 0x787580, 0xBCBBAF, 0xFFF9E5][i]
            panel(
                layer,
                (489, v, 669, t),
                [
                    corner(i, r, z),
                    corner(i + 1, r, z),
                    corner(i + 1, w, h),
                    corner(i, w, h),
                ],
                tone,
            )
    slab(
        layer,
        (492, 291, 662, 344),
        x - size,
        x + size,
        y - size,
        y + size,
        base + height,
        0xBAB8A6,
    )


def gallery(stone, carving, x0, x1, y, z):
    # Recessed arcades on the far side of the abyss.
    n = round((x1 - x0) / 640)
    for i in range(n):
        x = x0 + (x1 - x0) * (i + 0.5) / n
        w = (x1 - x0) / n / 2
        panel(
            stone,
            BLOCKS,
            [
                (x - w, y, z - 1200),
                (x + w, y, z - 1200),
                (x + w, y, z + 680),
                (x - w, y, z + 680),
            ],
            0x5D605C,
        )
        panel(
            carving,
            (3, 6, 245, 221),
            [
                (x - w, y - 1, z - 95),
                (x + w, y - 1, z - 95),
                (x + w, y - 1, z + 610),
                (x - w, y - 1, z + 610),
            ],
            0xB0AE96,
        )
        panel(
            stone,
            BLOCKS,
            [
                (x - w, y - 2, z + 610),
                (x + w, y - 2, z + 610),
                (x + w, y - 2, z + 782),
                (x - w, y - 2, z + 782),
            ],
        )
        panel(
            carving,
            (4, 224, 253, 257),
            [
                (x - w, y - 4, z + 592),
                (x + w, y - 4, z + 592),
                (x + w, y - 4, z + 648),
                (x - w, y - 4, z + 648),
            ],
        )
        panel(
            stone,
            TOP,
            [
                (x - w, y - 36, z + 782),
                (x + w, y - 36, z + 782),
                (x + w, y + 65, z + 782),
                (x - w, y + 65, z + 782),
            ],
        )


def parapet(stone, trim, shade_layer, start, end, miters):
    x, y, z = start
    u, v, w = end
    length = ((u - x) ** 2 + (v - y) ** 2) ** 0.5
    nx, ny = (v - y) / length, (x - u) / length
    sections = max(1, round(length / 396))

    def p(t, d, h):
        return (
            x + t * (u - x) + d * nx,
            y + t * (v - y) + d * ny,
            z + t * (w - z) + h,
        )

    def foot(t, d, height):
        dx, dy = (a + t * (b - a) for a, b in zip(miters[start], miters[end]))
        return x + t * (u - x) + d * dx, y + t * (v - y) + d * dy, height

    # The overhang shades the water. Fade the shadow into the open channel.
    shade_layer.face(
        0x031819,
        foot(0, 0, WATERLINE),
        foot(1, 0, WATERLINE),
        foot(1, 360, WATERLINE),
        foot(0, 360, WATERLINE),
        alpha=[142, 142, 0, 0],
    )
    lip = WATERLINE - 74
    for j in range(sections):
        a, b = j / sections, (j + 1) / sections
        for level in range(4):
            t = -level * 215
            panel(
                stone,
                BLOCKS,
                [p(a, 0, t - 215), p(b, 0, t - 215), p(b, 0, t), p(a, 0, t)],
                shade(0xC6C1AE, 1 - level * 0.23),
            )

        # Carry the wall down to a submerged footing. Its lip shows through
        # the water at a different depth from the bed of the channel.
        panel(
            stone,
            BLOCKS,
            [foot(a, 0, lip), foot(b, 0, lip), p(b, 0, -860), p(a, 0, -860)],
            0x254244,
        )
        panel(
            stone,
            TOP,
            [foot(a, 104, lip), foot(b, 104, lip), foot(b, 0, lip), foot(a, 0, lip)],
            0x619D96,
        )
        panel(
            stone,
            BLOCKS,
            [
                foot(a, 104, BED),
                foot(b, 104, BED),
                foot(b, 104, lip),
                foot(a, 104, lip),
            ],
            0x164249,
        )
        curb = 18 if ny < 0 else 35
        panel(
            stone,
            (150, 235, 320, 294),
            [p(a, -27, 0), p(b, -27, 0), p(b, -27, curb), p(a, -27, curb)],
            0xCEBD98,
        )
        panel(
            stone,
            TOP,
            [p(a, -27, curb), p(b, -27, curb), p(b, 9, curb), p(a, 9, curb)],
            0xF5E9BF,
        )
        if ny <= 0:
            panel(
                trim,
                FILIGREE,
                [p(a, 2, -44), p(b, 2, -44), p(b, 2, -7), p(a, 2, -7)],
                0xB8A88C,
            )


def walk(ground, stone, trim, glow):
    """Match the silhouettes of the walk mesh, stepped masonry and perimeter."""
    edges = set()
    west = [(y, z, -right, -left) for y, z, left, right in EAST]
    paths = (ENTRY, EAST, west, TREASURY, NAVE, BRIDGE, CHOIR)
    corners = {(x, y, z) for path in paths for y, z, a, b in path for x in (a, b)}
    holes = [(x, 4720, 137) for x in TOWERS] + [(*TABLET, 82)]

    def edge(p, q):
        if (q, p) in edges:
            edges.remove((q, p))
        else:
            edges.add((p, q))

    def seam(y, z, left, right, reverse):
        line = sorted(
            (x, y, z) for x, v, h in corners if v == y and left <= x <= right and h == z
        )
        for p, q in itertools.pairwise(reversed(line) if reverse else line):
            edge(p, q)
        return line

    for path in paths:
        for (y, z, left_x, r), (v, h, a, b) in itertools.pairwise(path):
            near = seam(y, z, left_x, r, False)
            far = seam(v, h, a, b, True)
            edge((r, y, z), (b, v, h))
            edge((a, v, h), (left_x, y, z))

            walkway_segment(ground, stone, near, far, holes)

    # Meet both submerged ledges at the same corner, including at the forks.
    normals = {}
    for p, q in sorted(edges):
        x, y = q[0] - p[0], q[1] - p[1]
        length = (x * x + y * y) ** 0.5
        for corner in (p, q):
            normals.setdefault(corner, []).append((y / length, -x / length))
    miters = {}
    for corner, ((a, b), (c, d)) in normals.items():
        scale = 1 + a * c + b * d
        miters[corner] = (a + c) / scale, (b + d) / scale
    for p, q in sorted(edges):
        parapet(stone, trim, glow, p, q, miters)


def clip(points, axis, edge, sign):
    """Clip a convex polygon, interpolating any UVs along with the position."""
    result = []
    for i, p in enumerate(points):
        q = points[i - 1]
        a, b = (q[axis] - edge) * sign, (p[axis] - edge) * sign
        if a * b < 0:
            t = a / (a - b)
            result.append(tuple(v + t * (w - v) for v, w in zip(q, p)))
        if b >= 0:
            result.append(p)
    return result


def tile_floor(stone, outline, *, recesses=True):
    """Lay the same grid through forks and landings. Cut the last tile at the wall."""
    u, v, right, bottom = PAVING
    scale = 2.5
    width, depth = (right - u) * scale, (bottom - v) * scale
    xs, ys, _ = zip(*outline)

    # Split the grid lines at the square recesses for the temple pads.
    def cuts(coords, pitch, extra):
        a, b = min(coords), max(coords)
        lines = {i * pitch for i in range(floor(a / pitch) + 1, floor(b / pitch) + 1)}
        return sorted({a, b} | lines | {n for n in extra if a < n < b})

    pads = PADS if recesses else ()
    pad_edges = [y + offset for y, _ in pads for offset in (-INSET, INSET)]
    for y0, y1 in itertools.pairwise(cuts(ys, depth, pad_edges)):
        strip = clip(clip(outline, 1, y0, 1), 1, y1, -1)
        pad = any(abs((y0 + y1) / 2 - y) < INSET for y, _ in pads)
        for x0, x1 in itertools.pairwise(
            cuts(xs, width, (-INSET, INSET) if pad else ())
        ):
            if pad and -INSET <= x0 and x1 <= INSET:
                continue
            poly = clip(clip(strip, 0, x0, 1), 0, x1, -1)
            if len(poly) < 3:
                continue
            left = floor(x0 / width) * width
            near = floor(y0 / depth) * depth
            uv = [
                ((u + (x - left) / scale) / 1024, (bottom - (y - near) / scale) / 1024)
                for x, y, _ in poly
            ]
            stone.face(0xF2EADA, *poly, uv=uv)


def teleporter_bases(stone, assets):
    """The rotating light is a separate part. The socket is cut into the hall floor."""
    data = (assets / "fields/martel-temple-0307/meshes/part-0.glb").read_bytes()
    end = 20 + struct.unpack_from("<I", data, 12)[0]
    doc = json.loads(data[20:end])
    mesh = doc["meshes"][0]["primitives"][0]

    def channel(index):
        acc = doc["accessors"][index]
        view = doc["bufferViews"][acc["bufferView"]]
        start = end + 8 + view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        fmt = {5123: "H", 5125: "I", 5126: "f"}[acc["componentType"]]
        count = {"VEC3": 3, "VEC2": 2, "SCALAR": 1}[acc["type"]]
        values = struct.Struct("<" + fmt * count)
        return list(
            values.iter_unpack(data[start : start + acc["count"] * values.size])
        )

    positions = channel(mesh["attributes"]["POSITION"])
    uv = channel(mesh["attributes"]["TEXCOORD_0"])
    indices = channel(mesh["indices"])
    # The room's origin is at (0, 892.5, -200), the pad center at (0, 2775.5, 0).
    verts = [(x, y - 1883, z - 200, *tex) for (x, y, z), tex in zip(positions, uv)]
    for i in range(0, len(indices), 3):
        points = [verts[k] for (k,) in indices[i : i + 3]]
        if any(abs(p[2]) > 45 for p in points):
            continue
        paving = any(max(abs(x), abs(y)) > INSET for x, y, *_ in points)
        for axis in (0, 1):
            points = clip(clip(points, axis, -INSET, 1), axis, INSET, -1)
        if len(points) >= 3:
            for y, z in PADS:
                placed = [(a, b + y, c + z) for a, b, c, *_ in points]
                if paving:
                    # Carry the surrounding joints all the way up to the carved rim.
                    tile_floor(stone, placed, recesses=False)
                else:
                    stone.face(WHITE, *placed, uv=[p[3:] for p in points])


def walkway_segment(ground, stone, near, far, holes):
    left_x, y, z = near[0]
    r = near[-1][0]
    a, v, h = far[0]
    b = far[-1][0]

    def row(t, lift=0):
        x0 = left_x + t * (a - left_x)
        w = r + t * (b - r) - x0
        return [(x0 + u * w, y + t * (v - y), z + t * (h - z) + lift) for u in (0, 1)]

    if z != h:
        for i in range(16):
            step = row(i / 16)
            raised = row(i / 16, lift=(h - z) / 16)
            # Crop every step out of a single full-width tread, even over
            # the flared top of the bridge.
            width = max(r - left_x, b - a)
            for rect, face, tint in [
                (TOP, step + raised[::-1], 0xAC977A),
                (STAIR, raised + row((i + 1) / 16)[::-1], 0xF5E9CD),
            ]:
                u, top, right, bottom = rect
                uv = [
                    (
                        (u + (x - min(left_x, a)) * (right - u) / width) / 1024,
                        (bottom if j < 2 else top) / 1024,
                    )
                    for j, (x, _, _) in enumerate(face)
                ]
                stone.face(tint, *face, uv=uv)
    else:
        tile_floor(stone, row(0) + row(1)[::-1])
    # Clip cells only at fixtures on the flat upper landing. All other
    # stretches share their exact boundary vertices, including forks.
    rows = {y, v}
    for _, py, radius in holes:
        rows.update(t for t in (py - radius, py + radius) if y < t < v)

    def points(yy):
        (x0, _, zz), (x1, _, _) = row((yy - y) / (v - y))
        joints = {x for x, v0, _ in near + far if v0 == yy}
        if yy >= CHOIR[0][0]:
            joints.update(
                x + side * radius
                for x, _, radius in holes
                for side in (-1, 1)
                if x0 < x + side * radius < x1
            )
        return [(x, yy, zz) for x in sorted({x0, x1} | joints)]

    for y0, y1 in itertools.pairwise(sorted(rows)):
        lower, upper = points(y0), points(y1)
        i = j = 0
        while i + 1 < len(lower) or j + 1 < len(upper):
            if j + 1 == len(upper) or (
                i + 1 < len(lower) and lower[i + 1][0] <= upper[j + 1][0]
            ):
                triangle = lower[i], lower[i + 1], upper[j]
                i += 1
            else:
                triangle = lower[i], upper[j + 1], upper[j]
                j += 1
            cx = sum(p[0] for p in triangle) / 3
            cy = sum(p[1] for p in triangle) / 3
            if not any(
                abs(cx - x) < rad and abs(cy - yy) < rad for x, yy, rad in holes
            ):
                ground.face(0, *triangle)


def orb(mesh, x, y, z, radius, color, alpha=255, n=16):
    """A faceted glass bead, brighter at the crown and along its lower rim."""
    for j in range(8):

        def point(i, k):
            lat = (k - 4) * pi / 8
            return polar(x, y, z + radius * sin(lat), radius * cos(lat), tau * i / n)

        for i in range(n):
            colors = [
                shade(color, (0.54 + 0.42 * k / 8 + 0.28 * cos(3 * tau * i / n) ** 6))
                for k in (j, j + 1)
            ]
            mesh.face(
                [colors[0]] * 2 + [colors[1]] * 2,
                point(i, j),
                point(i + 1, j),
                point(i + 1, j + 1),
                point(i, j + 1),
                alpha=alpha,
            )


def lamp(bronze, glow, x, y, z):
    """A frosted globe in a flared bronze cup, visible from every landing."""
    bronze.band(x, y, z, z + 10, 50, 36, 0xDBAD65, 12)
    bronze.band(x, y, z + 10, z + 18, 36, 26, (0x584024, 0xFFDC82), 12)
    bronze.band(x, y, z + 18, z + 21, 26, 30, 0xFFCE69, 12)
    orb(bronze, x, y, z + 41, 32, 0xFFF9BB)
    # Sample the light volume with faint concentric shells. Share vertices
    # around each latitude so the sixteen lamps fit in the scenery mesh.
    sides = 12
    for layer, alpha in enumerate((23, 19, 16, 13, 11, 9, 7, 6, 5, 4, 3, 2, 1)):
        radius = 35 + 7 * layer
        for row in range(9):
            lat = (row - 4) * pi / 8
            start = len(glow.positions)
            for i in range(sides):
                angle = tau * (i + layer / 5) / sides
                glow.positions.append(
                    polar(x, y, z + 41 + radius * sin(lat), radius * cos(lat), angle)
                )
                glow.colors.extend((255, 190, 62, alpha))
                if row:
                    a = start + i
                    b = start + (i + 1) % sides
                    glow.indices.extend((a - sides, b - sides, b, a - sides, b, a))


def pedestal(core, x, y, z, scale):
    for lo, hi, r, s, a, b in [
        (0, 14, 164, 151, 0x443923, 0xB49B5C),
        (14, 20, 151, 134, 0xBFAC75, 0x6E613D),
        (20, 42, 134, 94, 0xB89955, 0x58472D),
        (42, 62, 94, 83, 0xAC9756, 0xCDAD60),
        (62, 132, 83, 60, 0x454738, 0x948458),
        (132, 157, 60, 116, 0x62452B, 0xC19A44),
        (157, 172, 116, 121, 0x9F733E, 0xF7DA8B),
        (172, 179, 121, 100, 0xCDA850, 0x99753A),
        (179, 154, 100, 0, 0x6A5844, 0x171933),
    ]:
        core.band(
            x, y, z + lo * scale, z + hi * scale, r * scale, s * scale, (a, b), 12
        )


def pool(water, y, z, radius, opacity):
    """Palmacosta mirrors its second water sample at 110% of the first scale."""
    for i in range(48):
        points = [(0, y, z)] + [
            polar(0, y, z, radius, k * tau / 48) for k in (i, i + 1)
        ]
        uv = [(x / 735, -v / 750) for x, v, _ in points]
        water.face(0xCBFFCE, *points, alpha=opacity, uv=uv)
        water.uv2.extend((-1.1 * u, 1.1 * v) for u, v in uv)


def fountain(stone, sacred, core, glow, streams, foam, glints, water):
    """The lower galleries wrap around a spring with an open lotus of carved stone."""
    x, y, z = 0, 1860, -235
    round_tile(sacred, x, y, z - 48, 540, (328, 203, 65), 0x78FBE8)
    for lo, hi, r, s, c in [
        (-610, -95, 380, 460, 0x353621),
        (-95, -12, 460, 574, 0x5D633B),
        (-12, 10, 574, 550, 0xA69D6E),
        (10, 12, 550, 537, 0xF0BE5F),
        (12, -4, 537, 483, 0x43574E),
    ]:
        core.band(x, y, z + lo, z + hi, r, s, c, 48)
    pool(water, y, z, 504, 114)
    pedestal(core, x, y, z, 1.3)
    for i in range(12):
        a = tau * i / 12
        h = 162 if i % 2 else 260
        tip = polar(x, y, z + h, 423, a)
        foot = polar(x, y, z + 47, 94, a)
        middle = polar(x, y, z + 97, 265, a)
        for s in (-1, 1):
            side = polar(x, y, z + 151, 293, a + s * 0.275)
            core.face([0x203D41, 0x5BA7A2, 0x345E55], foot, side, middle)
            core.face([0x427674, 0xE2E9AD, 0x9FD5BA], middle, tip, side)
            core.face(
                [0xA37B40, 0xFFF0B0, 0x886E42],
                side,
                tip,
                polar(x, y, z + 143, 278, a + s * 0.241),
            )
        # Water arcs between the petals. V follows time along each jet, so
        # highlights accelerate as they fall. Stagger the twelve starting phases.
        angle = a + pi / 12
        for j in range(16):

            def jet(k, side, angle=angle):
                t = k / 16
                return polar(
                    x,
                    y,
                    z + 206 + 207 * t - 413 * t * t,
                    147 + 303 * t,
                    angle + side * (0.115 - 0.086 * t),
                )

            v = i * 0.37 + j / 16
            streams.face(
                [0xC0FFFF, WHITE, 0xCDFFFF, 0x8DEAFE],
                jet(j, -1),
                jet(j, 1),
                jet(j + 1, 1),
                jet(j + 1, -1),
                alpha=[190, 230, 220, 195],
                uv=[(0, v), (1, v), (1, v + 1 / 16), (0, v + 1 / 16)],
            )
            # A narrower thread of spray catches the light as it falls.
            v = i * 0.21 + j / 48
            glints.face(
                0xD4FFFF,
                jet(j, -0.57),
                jet(j, 0.57),
                jet(j + 1, 0.57),
                jet(j + 1, -0.57),
                alpha=[55, 134, 134, 55],
                uv=[(0.2, v), (0.8, v), (0.8, v + 1 / 48), (0.2, v + 1 / 48)],
            )
        # Ripples radiate outwards from each stream's landing point.
        cx, cy, _ = polar(x, y, z, 450, angle)
        for j in range(16):
            a0, a1 = j * tau / 16, (j + 1) * tau / 16
            for r0, r1, opacity in [(1, 18, 212), (18, 43, 0)]:
                foam.face(
                    0xCAFFFF,
                    polar(cx, cy, z + 6, r0, a0),
                    polar(cx, cy, z + 6, r0, a1),
                    polar(cx, cy, z + 6, r1, a1),
                    polar(cx, cy, z + 6, r1, a0),
                    alpha=[220, 220, opacity, opacity],
                    uv=[
                        (u, r / 80 + i * 0.37)
                        for u, r in [(0.22, r0), (0.78, r0), (0.78, r1), (0.22, r1)]
                    ],
                )
    prism(core, glow, glow, 0, y, z + 182, 108, 308)
    # The halo of the spring is an upright, pierced stone wheel.
    for j in range(48):

        def wheel(k, r, dy):
            a = k * tau / 48
            return (r * cos(a), y + 74 + dy, z + 355 + r * sin(a))

        for r, s, lo, hi, c in [
            (308, 362, -21, -21, 0xB6A878),
            (362, 362, -21, 29, 0x686044),
            (308, 308, 29, -21, 0x8B8A64),
        ]:
            panel(
                stone,
                TOP,
                [
                    wheel(j, r, lo),
                    wheel(j + 1, r, lo),
                    wheel(j + 1, s, hi),
                    wheel(j, s, hi),
                ],
                c,
            )
        if j % 4 == 0:
            orb(core, *wheel(j, 334, -22), 21, 0xBDEEE2, n=8)
    glow.halo(0, y - 54, z + 341, 355, 408, 0x78F5FF, 100)


def chapel(root, assets):
    field = root / "fields/martel-chamber"
    ground, stone, trim, arches, bronze, glow, seals, streams, foam, glints, water = [
        Mesh(n)
        for n in (
            "ground",
            "clay",
            "relief",
            "arcades",
            "metal",
            "light",
            "seals",
            "streams",
            "foam",
            "glints",
            "water",
        )
    ]
    walk(ground, stone, trim, glow)
    teleporter_bases(stone, assets)
    # Layered arches descend below the walkways so the spring is never
    # suspended in a featureless black void.
    gallery(stone, arches, -2570, 2570, 7010, 480)
    # A shallow apse frames the unmodified altar-side teleporter.
    gallery(stone, arches, -413, 413, 6660, 439)
    for y, z in [(2540, -695), (3780, -539), (5650, -540)]:
        for s in (-1, 1):
            gallery(
                stone,
                arches,
                (-3190 if s < 0 else 1600),
                (-1600 if s < 0 else 3190),
                y,
                z,
            )
    bed = Mesh("channel bed")
    bed.face(
        [0x61AEBB, 0x61AEBB, 0x223D54, 0x223D54],
        (-4100, -2400, BED),
        (4100, -2400, BED),
        (4100, 7800, BED),
        (-4100, 7800, BED),
        uv=[(0.2, 0.87), (0.92, 0.87), (0.92, 0.12), (0.2, 0.12)],
    )
    pool(water, 2550, WATERLINE, 5650, [82, 155, 155])

    def pier(x, y, z, size, height):
        shaft(trim, x, y, z, size, height, depth=z - BED)
        # A flared base and a soft shadow anchor each pier in the channel.
        bronze.band(x, y, BED, WATERLINE - 38, size * 2, size * 1.65, 0x386661, 8)
        bronze.band(x, y, WATERLINE - 38, WATERLINE - 38, size * 1.65, 0, 0x79B8A0, 8)
        for i in range(12):
            glow.face(
                0x02151C,
                (x, y, WATERLINE),
                polar(x, y, WATERLINE, size * 3.8, i * tau / 12),
                polar(x, y, WATERLINE, size * 3.8, (i + 1) * tau / 12),
                alpha=[203, 0, 0],
            )

    for sign in (-1, 1):
        for x, y, z, size, h in [
            (670, 298, 0, 83, 493),
            (1120, 710, 0, 77, 283),
            (1770, 1480, 0, 94, 702),
            (1890, 1850, 160, 84, 310),
            (878, 1940, 106, 82, 505),
            (854, 2520, 240, 97, 592),
            (2240, 2890, 240, 95, 694),
            (436, 3240, 240, 105, 574),
            (1325, 4320, 480, 88, 609),
            (1325, 4930, 480, 88, 710),
            (1020, 5510, 480, 83, 625),
            (742, 5970, 480, 77, 512),
            (615, 6480, 480, 90, 718),
        ]:
            pier(sign * x, y, z, size, h)
        for x, y, z in [
            (596, 1130, 0),
            (964, 1435, 0),
            (960, 2185, 240),
            (1455, 3170, 240),
            (890, 3940, 480),
            (909, 5700, 480),
            (381, 6600, 480),
            (422, -289, 0),
        ]:
            pier(sign * x, y, z, 46, 208)
            lamp(bronze, glow, sign * x, y, z + 208)
        for i in range(7):
            pier(sign * 2350, 466 + i * 880, -198, 174, 1240)
        round_tile(seals, sign * 1320, 2400, 245, 206, (328, 203, 65))
        for y in range(2530, 2890, 83):
            slab(stone, BORDER, sign * 1320 - 36, sign * 1320 + 36, y, y + 83, 244)
        for x in range(115, 1335, 210):
            slab(stone, BORDER, sign * x - 105, sign * x + 105, 2880, 2927, 244)
        # Each half of the threshold has a matching inlaid bronze eye.
        round_tile(seals, sign * 146, 3160, 245, 84, (328, 203, 65))
    fountain(stone, seals, bronze, glow, streams, foam, glints, water)
    for i, x in enumerate(TOWERS):
        round_tile(seals, x, 4720, 482, 242, (328, 203, 65), 0xA29B75)
        round_tile(stone, x, 4380, 484, 103, (631, 227, 104), 0xCFBB90)
        socket(bronze, x, 4720, 485, i == 2)
    tablet(stone, trim, bronze, glow)
    stone.write(
        field / "choir.glb",
        trim,
        arches,
        bronze,
        glow,
        seals,
        streams,
        foam,
        glints,
        water,
        bed,
    )
    ground.write(field / "ground.glb", ground=True)


def tablet(stone, trim, core, glow):
    x, y = TABLET
    z = 480
    for radius, lo, hi in [(125, 0, 18), (112, 18, 31), (104, 31, 230)]:
        for s in (-1, 1):
            panel(
                stone,
                BLOCKS,
                [
                    (x - radius, y + s * 40, z + lo),
                    (x + radius, y + s * 40, z + lo),
                    (x + radius, y + s * 40, z + hi),
                    (x - radius, y + s * 40, z + hi),
                ],
            )
            panel(
                trim,
                COLUMN,
                [
                    (x + radius * s, y - 40, z + lo),
                    (x + radius * s, y + 40, z + lo),
                    (x + radius * s, y + 40, z + hi),
                    (x + radius * s, y - 40, z + hi),
                ],
            )
        slab(stone, TOP, x - radius, x + radius, y - 40, y + 40, z + hi)
    # A chipped, vaulted stele with incised gold glyphs on dark stone.
    core.face(
        0x25332B,
        (x - 88, y - 42, z + 45),
        (x + 88, y - 42, z + 45),
        (x + 88, y - 42, z + 216),
        (x - 88, y - 42, z + 216),
    )
    for i in range(12):
        a, b = i * pi / 12, (i + 1) * pi / 12

        def arc(t, r, d):
            return x + cos(t) * r, y + d, z + 216 + sin(t) * r * 0.69

        core.face(0x373E2F, (x, y - 41, z + 216), arc(a, 104, -41), arc(b, 104, -41))
        core.face(
            0xA88F51, arc(a, 94, -43), arc(b, 94, -43), arc(b, 88, -43), arc(a, 88, -43)
        )
        panel(
            stone,
            TOP,
            [arc(a, 104, -41), arc(b, 104, -41), arc(b, 104, 41), arc(a, 104, 41)],
        )
    for i in range(5):
        for j in range(8):
            x0 = x - 76 + j * 19
            z0 = z + 67 + i * 29
            t = ((i * 3 + j * 7 + 1) % 5) - 2
            for u, v, p, q in [
                (0, 0, 10, 7 + t * 2),
                (10, 7 + t * 2, 3 + t, 16),
                (t + 5, -1, t + 5, 16),
            ]:
                core.face(
                    0xC4AB6B,
                    (x0 + u, y - 44, z0 + v),
                    (x0 + p, y - 44, z0 + q),
                    (x0 + p + 2, y - 44, z0 + q + 1),
                    (x0 + u + 2, y - 44, z0 + v + 1),
                )
    orb(core, x, y - 43, z + 234, 18, 0x9CFFDA)
    glow.halo(x, y - 48, z + 234, 85, 75, 0x95FFF0, 120)


def socket(core, x, y, z, gilded):
    rim, dark = (0xFFD579, 0x96602A) if gilded else (0xB1AF85, 0x454F40)
    for lo, hi, r, s in [
        (0, 9, 152, 138),
        (9, 17, 138, 84),
        (17, 49, 84, 47),
        (49, 66, 47, 37),
        (66, 521, 22, 17),
        (521, 538, 25, 30),
        (538, 563, 30, 0),
    ]:
        core.band(x, y, z + lo, z + hi, r, s, (dark, rim), 12)
    # Match the four currents in puzzles/towers.sym.
    for i in range(4):
        h = z + 88 + 137 * i
        core.band(x, y, h - 5, h + 5, 29, 29, rim, 12)
    if gilded:
        for i in range(8):
            core.star(*polar(x, y, z + 5, 212, i * tau / 8), 20, 4, 0xFFE97B)
        for s in (-1, 1):
            core.star(x + s * 64, y - 303, z + 4, 30, 4, 0xFFD064)


def prism(core, glass, glow, x, y, z, r, h):
    """The crystal has a dark heart, an ice-blue outer shell and a luminous tip."""
    for layer, scale, alpha in [(core, 0.72, 255), (glass, 1, 118)]:

        def corner(i, radius, height, scale=scale):
            return polar(x, y, z + h * height, r * radius * scale, (i + 0.16) * tau / 6)

        for i in range(6):
            a, b = corner(i, 1, 0.28), corner(i + 1, 1, 0.28)
            u, v = corner(i, 0.81, 0.76), corner(i + 1, 0.81, 0.76)
            lo = (SEA, 0x3586E5, 0x5CBEF1)[i % 3]
            hi = (AQUA, 0xE2FFE8, 0x53DEFF)[i % 3]
            layer.face([WHITE, lo, hi], (x, y, z), b, a, alpha=alpha)
            layer.face([lo, AQUA, hi], a, b, v, alpha=alpha)
            layer.face([lo, hi, WHITE], a, v, u, alpha=alpha)
            layer.face([hi, lo, WHITE], u, v, (x, y, z + h), alpha=alpha)
            if layer is glass:
                layer.face(
                    0xDFFFFF,
                    a,
                    corner(i + 0.06, 1, 0.28),
                    corner(i + 0.06, 0.81, 0.76),
                    u,
                    alpha=180,
                )
                layer.face(
                    [WHITE, hi, AQUA],
                    a,
                    corner(i + 0.83, 1, 0.28),
                    u,
                    alpha=[120, 31, 16],
                )
    glow.halo(x, y - r * 0.4, z + 0.62 * h, r * 2, 0.68 * h, AQUA, 58)
    glow.halo(x, y - r * 0.3, z + 0.96 * h, r * 0.83, r * 0.82, WHITE, 134)


def props(root):
    folder = root / "models/field/martel-chamber"

    def write(name):
        out = folder / name
        core.write(out / f"{name}.glb", glass, glow)
        materials = [
            {
                "meshes": [i],
                "cull": "none",
                **(
                    {"blend": True, "depth_write": False, "draw_order": [i]}
                    if i
                    else {}
                ),
            }
            for i in range(3)
        ]
        part = {
            "mesh": f"models/field/martel-chamber/{name}/{name}.glb",
            "materials": materials,
        }
        (out / "model.jsonc").write_text(json.dumps({"parts": [part]}, indent=2) + "\n")

    core, glass, glow = Mesh("radiance"), Mesh("glass"), Mesh("reflections")
    orb(core, 0, 0, 0, 27, 0xC6FFFF)
    orb(glass, 0, 0, 0, 69, 0x2BADFF, 117, 32)
    for i in range(40):
        a, b = i * tau / 40, (i + 1) * tau / 40
        for j in (-1, 1):

            def spiral(t, h, j=j):
                return polar(0, 0, 32 * sin(t * j) + h, 56, t)

            glow.face(
                [AQUA, WHITE, WHITE, AQUA],
                spiral(a, 0),
                spiral(b, 0),
                spiral(b, 6),
                spiral(a, 6),
                alpha=204,
            )
        glow.face(
            0xBBFFFF,
            (65 * cos(a), -20, 65 * sin(a)),
            (65 * cos(b), -20, 65 * sin(b)),
            (59 * cos(b), -26, 59 * sin(b)),
            (59 * cos(a), -26, 59 * sin(a)),
            alpha=197,
        )
    glow.halo(-29, -48, 42, 19, 12, WHITE, 255)
    glow.halo(0, -16, 10, 117, 108, AQUA, 194)
    write("orb")

    core, glass, glow = Mesh("bars"), Mesh("jewel"), Mesh("fire")
    for x in range(-260, 261, 40):
        core.band(x, 0, 0, 352, 7, 7, (0x372B1B, 0xA48A45), 8)
        core.band(x, 0, 352, 385, 13, 0, 0xCFAB67, 6)
    for h in (23, 65, 266, 309):
        core.face(
            [0x604027, 0x80663A, 0xE2B561, 0xD6B365],
            (-274, -10, h),
            (274, -10, h),
            (274, -10, h + 19),
            (-274, -10, h + 19),
        )
    for j in range(32):

        def loop(k, r):
            return r * cos(k * tau / 32), -19, 178 + r * sin(k * tau / 32)

        core.face(
            [0x594526, 0xCC9541, GOLD, 0xD4BA63],
            loop(j, 98),
            loop(j + 1, 98),
            loop(j + 1, 114),
            loop(j, 114),
        )
    prism(core, glass, glow, 0, -18, 102, 36, 153)
    write("grille")


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_OUTPUT,
        help="mod directory to write (defaults to mods/martel-chamber)",
    )
    args.add_argument(
        "--assets",
        type=Path,
        default=Path("local/steam-assets"),
        help="imported game library",
    )
    options = args.parse_args()
    chapel(options.output, options.assets)
    props(options.output)
