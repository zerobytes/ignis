"""Author an independent Vale dos Rios project using Ignis scene data."""

import argparse
import base64
import json
import random
import struct
import sys
from copy import deepcopy
from math import cos, sin, exp, pi, sqrt, hypot
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
QUARRY = ROOT / "examples/earthwork"
SOURCE = ROOT / "examples/vale-dos-rios/vitrine.json"
SIZE, STEP, FLOOR = 256, 0.375, -9
HALF = SIZE * STEP / 2


def read(path):
    return json.loads(path.read_text())


def vitrine(root):
    world = read(root / "mundo/runtime.json")
    scene = read(root / "scenes/vitrine.scene.json")
    field = read(root / "mundo/environment.campo.json")
    grass = read(root / "mundo/grama.json")
    profiles = []
    for species in ("espruce_s3", "pinheiro_branco_s5"):
        prop = next(p for p in field["props"] if species in p["scene"])
        with (root / prop["scene"]).open() as f:
            # The profile precedes the multi-million vertex bake.
            start = f.read(100000).split('"profile":', 1)[1].lstrip()
            profile, _ = json.JSONDecoder().raw_decode(start)
        profiles.append(dict(id=profile["id"], rules=profile["rules"][:2]))
    return dict(
        light=scene["light"],
        wind=scene["wind"],
        profiles=profiles,
        landscape=dict(
            planet=world["document"],
            pose=grass["center"],
            seed=grass["seed"],
            blade_height=grass["blade_height_meters"],
            root_color=grass["blade_root_color"],
            tip_color=grass["color"],
        ),
    )


def smooth(x):
    x = min(1, max(0, x))
    return x * x * (3 - 2 * x)


def river(z):
    return 15.8 + (4 * sin(z / 11) + 1.7 * sin(z / 5.3)) * smooth(abs(z) / 9)


def fork(x):
    return -25 - 5 * sin(x / 9) + 1.5 * sin(x / 4)


def ground(x, z):
    # Two spring-fed arms, a wide downstream pool, and a dry cut behind
    # the narrow bank at the first bucket position.
    a = abs(x - river(z))
    b = hypot(max(0, x - river(z)), z - fork(x))
    pool = hypot((x - 16) * 0.85, z - 32)
    d = min(a - 4.3 - 0.45 * sin(z * 0.66), b - 2.5, pool - 9)
    level = 2.02 - 0.003 * z + 0.002 * max(0, -x)
    relief = (
        0.36 * sin(x / 4 + z / 7)
        + 0.21 * cos(z / 2.8)
        + 0.07 * sin(1.8 * x + z) * cos(z)
    )
    edge = smooth((max(abs(x), abs(z)) - 25) / 26)
    rise = edge * (5.7 + 2.4 * sin(z / 9 + x / 8) + 1.6 * cos(x / 6 - z / 7))
    pad = smooth((max(abs(z - 6) - 12, abs(x + 10) - 17)) / 6)
    h = 2.5 + pad * (rise + relief + 0.22)
    h = min(h, level + (d + 0.6) * 0.49 + 0.06 * sin(x + z * 1.3))
    h = max(h, level - 1.65 + 0.16 * sin(x * 0.5 + z / 4))
    # A shallow, empty former stream bed. Leave the last metre intact.
    ditch = hypot(x - 10.29 + 0.33 * sin(z / 2), max(0, abs(z - 4) - 4.2))
    h = min(h, 1.35 + 0.61 * ditch)
    if -27 < x < 2:
        h += 0.32 * exp(-(((x + 14) / 2) ** 2) - ((z - 14) / 2.4) ** 2)
    return h, max(0, level - h) if d < -0.15 else 0, d, ditch


def terrain(e, source):
    landscape = dict(source["landscape"], turf="relva", soil="terra", tree_density=0.52)
    site = dict(
        id="vale",
        cells=[SIZE, SIZE],
        cell_size=STEP,
        origin=[-HALF, FLOOR, -HALF],
        layers=[dict(material="terra", thickness=2.5 - FLOOR)],
        walls=False,
        chunks={},
        water={},
        landscape=landscape,
    )
    e["sites"] = [site]
    rock, clay, earth, sand, gravel, humus = e["materials"]
    earth.update(color=[0.27, 0.137, 0.064], repose_degrees=43)
    clay.update(color=[0.39, 0.158, 0.081], resistance_kpa=38)
    sand.update(color=[0.44, 0.334, 0.202])
    gravel.update(color=[0.25, 0.245, 0.213])
    e["materials"].append(
        dict(
            earth,
            id="relva",
            color=[0.092, 0.131, 0.038],
            surface=dict(grain=0.53, size_m=0.61, stones=0.01),
        )
    )
    for cz in range(SIZE // 32):
        for cx in range(SIZE // 32):
            bed, water = bytearray(), bytearray()
            for j in range(32):
                for i in range(32):
                    x = (cx * 32 + i + 0.5) * STEP - HALF
                    z = (cz * 32 + j + 0.5) * STEP - HALF
                    h, depth, bank, ditch = ground(x, z)
                    base = -5.4 + 0.64 * sin(x / 5 + z / 4) + 0.25 * cos(z)
                    loam = 1.18 + 0.27 * cos(x / 3 + z / 2)
                    cap = 6
                    if bank < 1.05 or ditch < 1.8:
                        cap = 3 if cos(z / 2 + x * 0.7) > -0.35 else 4
                    elif (abs(z - 14) < 2.6 and -31 < x < 4) or (
                        abs(z) < 2.4 and abs(x) < 3.5
                    ):
                        cap = 5
                    cover = 0.32 if cap == 6 else 0.13
                    layers = [
                        (0, base - FLOOR),
                        (1, h - base - loam),
                        (2, loam - cover),
                        (cap, cover),
                    ]
                    bed.append(len(layers))
                    for material, thickness in layers:
                        bed.extend(struct.pack("<Bf", material, thickness))
                    water.extend(struct.pack("<f", depth))
            key = f"{cx},{cz}"
            site["chunks"][key] = base64.b64encode(bed).decode()
            if any(water):
                site["water"][key] = base64.b64encode(water).decode()
    e["water"].update(
        shallow_color=[0.059, 0.262, 0.24],
        deep_color=[0.012, 0.088, 0.117],
        opacity=0.58,
        mesh_budget=40,
        damping=0.998,
        sources=[
            dict(centre=[river(-45), -45], radius=2, rate=1.2),
            dict(centre=[-45, fork(-45)], radius=1.4, rate=0.55),
            dict(centre=[river(45), 45], radius=2, rate=-1.75),
        ],
    )
    e["loose"].update(radius=0.105, capacity=6000)
    # Sandbox power is opt-in for these two tools only. Keep the finite
    # bucket, material mass and the actual height of the moving cutting edge.
    bucket, blade = e["tools"]
    blade["blade"].pop("grade_y", None)
    blade.update(power_assist=True, strength=1.0)
    # Raise the retaining face by 45 cm without moving its cutting lip.
    blade["shape"].update(centre=[0.065, 0.225, 0], half_extents=[2.25, 0.975, 0.18])
    bucket.update(power_assist=True, strength=1.0, capacity_m3=4.8)
    bucket["shape"].update(centre=[-0.06, 0.55, 0], half_extents=[0.74, 0.49, 1.06])
    bucket["edge"].update(start=[-0.8, -0.06, -1.06], end=[-0.8, -0.06, 1.06])


def machines(m):
    dozer = read(QUARRY / "excavator.controls.json")
    excavator = dozer.pop("alternate")
    dozer.update(spawn=[-26, 3.43, 14], cab=[-0.13, 2.01, 0.15], render_width=1280)
    # Joint angles relative to the chassis. No absolute elevation target.
    dozer["axes"][0].update(min=-32, max=32)
    dozer["poses"] = [[angle, None, None, None] for angle in (-12, -9, 18, -17)]
    excavator.update(
        alternate=dozer,
        # The route only steers the same beam as the player. The intact
        # bank, original river, springs and drain belong to the scene.
        iris=dict(
            site="vale",
            material="terra",
            spawn=[river(5), 5],
            bed=0.35,
            crest=3.8,
            radius=3.25,
            route=[
                [12, 5],
                [9, 6],
                [6.5, 8.5],
                [5, 12],
                [4, 17],
                [4.5, 21],
                [6, 24],
                [9, 27],
                [13, 29],
            ],
        ),
        cab=[1.34, 1.59, 0.78],
        render_width=1280,
        poses=[
            [None, 9, -12, 32],
            [None, -14, -15, 30],
            [None, -11, -14, -27],
            [None, 14, -12, -32],
            [None, 9, -14, 105],
            [None, -18, -17, 30],
            [None, -22, -20, 27],
            [None, -29, -26, 26],
            [75, 14, -12, -32],
        ],
    )
    for axis, limits in zip(
        excavator["axes"][1:], [(-48, 54, 13), (-78, 75, 23), (-84, 123, 45)]
    ):
        axis.update(min=limits[0], max=limits[1], speed=limits[2])
    m["bodies"] = []
    used = {p["template"] for a in m["assemblies"] for p in a["parts"]}
    templates = {t["id"]: t for t in m["body_templates"] if t["id"] in used}
    m["body_templates"] = list(templates.values())
    digger = m["assemblies"][0]
    parts = {p["id"]: p for p in digger["parts"]}
    links = {p["id"]: p for p in digger["links"]}
    drives = {t["id"]: t for t in m["link_templates"]}
    boom = deepcopy(drives["lanca"])
    boom["id"] = "principal"
    m["link_templates"].append(boom)
    links["pe_lanca"]["template"] = boom["id"]
    for joint, torque in [
        (boom, 3500000),
        (drives["braco"], 1650000),
        (drives["cacamba"], 570000),
        (drives["giro"], 1100000),
        (drives["lanca"], 1200000),
    ]:
        joint["motor"]["max_force"] = torque
    # A long reach needs restoring moment in every slew direction.
    # The ballast turns with the house. The low, wide base stays on the tracks.
    templates["chassi"].update(
        mass_kg=52000, shape=dict(kind="box", half_extents=[1.85, 0.30, 1.38])
    )
    house = templates["casa"]
    house["mass_kg"] = 38000
    house["parts"].append(
        dict(
            shape=dict(kind="box", half_extents=[0.66, 0.65, 1.25]),
            offset=[-2.17, 0.13, 0],
        )
    )
    # Both vehicles use the longer shoes for a stable contact patch.
    crawler = templates["esteira"]
    crawler.update(mass_kg=11000, restitution=0)
    crawler["shape"]["half_extents"] = [2.62, 0.4, 0.39]
    for cleat in crawler["parts"]:
        cleat["offset"][0] *= 1.31
        cleat["shape"]["half_extents"][2] *= 1.30
    for side, z in (("esq", 1.76), ("dir", -1.76)):
        parts[side]["offset"] = [0, -0.5, z]
        links["solda_" + side]["start"]["offset"] = parts[side]["offset"]
    templates["estrutura"]["mass_kg"] = 10500
    templates["lamina"].update(mass_kg=2450, restitution=0)
    templates["lamina"]["parts"].append(
        dict(
            shape=dict(kind="box", half_extents=[0.14, 0.225, 2.25]),
            offset=[0, 0.975, 0],
        )
    )
    for name, x, half, mass, child in [
        ("lanca", 5, 3.5, 2150, "braco"),
        ("braco", 10.6, 2.1, 1060, "cacamba"),
    ]:
        templates[name]["shape"]["half_extents"][0] = half
        templates[name]["mass_kg"] = mass
        parts[name]["offset"][0] = x
        links["pe_" + name]["end"]["offset"][0] = -half
        links["pe_" + child]["start"]["offset"][0] = half
    parts["cacamba"]["offset"] = [12.7, 0.21, 0]
    links["pe_cacamba"]["end"]["offset"] = [0, 1.04, 0]
    bucket = templates["cacamba"]
    bucket["mass_kg"] = 1340
    bucket["shape"]["half_extents"] = [0.8, 0.06, 1.17]
    for p, half, offset in zip(
        bucket["parts"],
        [[0.06, 0.55, 1.17]] + [[0.8, 0.46, 0.055]] * 2,
        [[0.74, 0.49, 0], [0, 0.4, 1.115], [0, 0.4, -1.115]],
    ):
        p["shape"]["half_extents"] = half
        p["offset"] = offset
    return excavator, templates


# Body-local paint groups. Keep contact geometry on the existing body templates.
PAINT = (0.98, 0.407, 0.022)
GOLD = (1, 0.62, 0.072)
FRAME = (0.041, 0.048, 0.052)
TIRE = (0.021, 0.026, 0.031)
EDGE = (0.155, 0.164, 0.179)
CHROME = (0.46, 0.515, 0.53)
GLASS = (0.048, 0.127, 0.163)
LAMP = (1, 0.93, 0.67)


class Model:
    def __init__(self):
        self.groups = {}

    def mesh(self, color, points, faces):
        g = self.groups.setdefault(color, dict(positions=[], triangles=[]))
        start = len(g["positions"])
        g["positions"].extend([[round(v, 5) for v in p] for p in points])
        g["triangles"].extend([[start + i for i in f] for f in faces])

    def solid(self, color, ends):
        n = len(ends) // 2
        faces = []
        for i in range(n):
            j = (i + 1) % n
            faces.extend([(i, j, j + n), (i, j + n, i + n)])
        for i in range(1, n - 1):
            faces.extend([(0, i + 1, i), (n, n + i, n + i + 1)])
        self.mesh(color, ends, faces)

    def plate(self, color, outline, z, w):
        self.solid(color, [(x, y, z + dz) for dz in (-w, w) for x, y in outline])

    def box(self, color, x, y, z, a, b, c):
        self.plate(
            color,
            [(x - a, y - b), (x + a, y - b), (x + a, y + b), (x - a, y + b)],
            z,
            c,
        )

    def rod(self, color, a, b, r, n=10, end=None):
        def cross(u, v):
            return [u[i - 2] * v[i - 1] - u[i - 1] * v[i - 2] for i in range(3)]

        def unit(v):
            norm = sqrt(sum(x * x for x in v))
            return [x / norm for x in v]

        axis = unit([v - u for u, v in zip(a, b)])
        right = unit(cross(axis, [0, 1, 0] if abs(axis[1]) < 0.9 else [1, 0, 0]))
        up = cross(axis, right)
        ends = []
        for p, radius in [(a, r), (b, end or r)]:
            for i in range(n):
                t = 2 * pi * i / n
                ends.append(
                    [
                        v + radius * (u * cos(t) + w * sin(t))
                        for v, u, w in zip(p, right, up)
                    ]
                )
        self.solid(color, ends)

    def publish(self, assets, body):
        body["visuals"] = []
        for i, (color, geometry) in enumerate(self.groups.items()):
            name = f"{body['id']}_{i}"
            assets.append(dict(id=name, geometry=geometry))
            body["visuals"].append(dict(asset=name, color=color))


def cab(g, x, y, z, w):
    g.plate(
        GLASS,
        [
            (x - 0.61, y - 0.62),
            (x + 0.67, y - 0.62),
            (x + 0.50, y + 0.6),
            (x - 0.61, y + 0.6),
        ],
        z,
        w,
    )
    g.box(FRAME, x, y + 0.64, z, 0.73, 0.055, w + 0.09)
    g.box(GOLD, x, y + 0.72, z, 0.74, 0.04, w + 0.11)
    g.box(PAINT, x, y - 0.54, z, 0.67, 0.10, w + 0.04)
    for side in (-1, 1):
        j = z + side * w
        g.rod(FRAME, (x + 0.68, y - 0.56, j), (x + 0.51, y + 0.64, j), 0.048)
        for dx in (-0.60, -0.17):
            g.box(FRAME, x + dx, y, j, 0.044, 0.63, 0.04)
        for dy in (-0.2, 0.52):
            g.box(FRAME, x, y + dy, j, 0.60, 0.028, 0.035)
        g.box(CHROME, x - 0.04, y - 0.34, j + 0.057 * side, 0.09, 0.021, 0.024)
        g.box(FRAME, x + 0.61, y + 0.83, j * 0.95, 0.075, 0.08, 0.125)
        g.box(LAMP, x + 0.69, y + 0.83, j * 0.95, 0.015, 0.055, 0.09)
        g.rod(
            FRAME, (x + 0.55, y + 0.45, j), (x + 0.68, y + 0.40, j + 0.26 * side), 0.018
        )
        g.box(EDGE, x + 0.68, y + 0.31, j + 0.26 * side, 0.027, 0.115, 0.08)
    g.rod(PAINT, (x - 0.5, y + 0.75, z), (x - 0.5, y + 0.96, z), 0.082)


def visuals(assets, templates):
    for name, template in templates.items():
        g = Model()
        if name == "esteira":
            g.plate(
                TIRE,
                [
                    (-2, -0.12),
                    (-1.75, -0.39),
                    (1.72, -0.39),
                    (2, -0.16),
                    (2, 0.16),
                    (1.72, 0.39),
                    (-1.75, 0.39),
                    (-2, 0.12),
                ],
                0,
                0.27,
            )
            for side in (-1, 1):
                for i in range(17):
                    x = -1.76 + i * 0.22
                    g.box(EDGE, x, side * 0.389, 0, 0.095, 0.027, 0.324)
                    g.box(FRAME, x, side * 0.43, 0, 0.022, 0.015, 0.306)
                for y in (-0.17, 0, 0.17):
                    g.box(EDGE, side * 1.99, y, 0, 0.027, 0.06, 0.32)
            for x in (-1.65, -1.11, -0.67, -0.22, 0.22, 0.67, 1.11, 1.65):
                r = 0.326 if abs(x) > 1.4 else 0.21
                g.rod(EDGE, (x, r - 0.33, -0.294), (x, r - 0.33, 0.294), r, 16)
                g.rod(FRAME, (x, r - 0.33, -0.304), (x, r - 0.33, 0.304), r * 0.8, 14)
                g.rod(PAINT, (x, r - 0.33, -0.316), (x, r - 0.33, 0.316), r * 0.38)
            g.box(FRAME, 0, 0.11, 0, 1.26, 0.13, 0.307)
            for group in g.groups.values():
                for point in group["positions"]:
                    point[0] *= 1.31
                    point[2] *= 1.30
        elif name in ("chassi", "estrutura"):
            g.box(FRAME, 0, 0, 0, *template["shape"]["half_extents"])
            if name == "chassi":
                g.rod(EDGE, (0, 0.18, 0), (0, 0.47, 0), 1.16, 32)
                g.rod(TIRE, (0, 0.29, 0), (0, 0.39, 0), 1.18, 32)
            else:
                cab(g, -0.9, 1.57, 0, 0.77)
                g.box(PAINT, 0.72, 0.99, 0, 1.05, 0.39, 0.81)
                g.box(TIRE, 1.79, 1, 0, 0.035, 0.33, 0.68)
                for i in range(8):
                    g.box(EDGE, 1.84, 0.74 + i * 0.078, 0, 0.025, 0.019, 0.66)
                for side in (-1, 1):
                    for i in range(10):
                        g.box(
                            FRAME,
                            0.35 + i * 0.12,
                            1.04,
                            side * 0.82,
                            0.028,
                            0.215,
                            0.019,
                        )
                    g.box(GOLD, 0, 0.69, side * 1.22, 1.68, 0.06, 0.36)
                g.rod(TIRE, (1.05, 1.22, -0.52), (1.05, 2.25, -0.52), 0.073)
        elif name == "motor":
            g.box(PAINT, 0, 0, 0, 1.77, 0.23, 1.04)
        elif name == "lamina":
            g.plate(
                PAINT,
                [
                    (-0.13, -0.71),
                    (0.25, -0.71),
                    (0.08, -0.27),
                    (0.08, 0.36),
                    (0.12, 0.92),
                    (0.24, 1.16),
                    (-0.13, 1.16),
                ],
                0,
                2.25,
            )
            g.box(EDGE, 0.217, -0.68, 0, 0.054, 0.07, 2.26)
            g.box(GOLD, 0.055, 1.17, 0, 0.19, 0.04, 2.26)
            for side in (-1, 1):
                z = side * 0.83
                g.box(FRAME, -1.04, -0.09, z, 0.96, 0.14, 0.13)
                g.rod(PAINT, (-1.72, 0.06, z), (-0.12, 0.45, z * 2), 0.11)
                g.box(GOLD, -0.12, 0.225, z * 2.65, 0.21, 0.975, 0.058)
        elif name == "vidro":
            cab(g, 0, 0.025, 0, 0.49)
        elif name == "casa":
            g.box(PAINT, -0.08, -0.015, 0, 1.65, 0.49, 1.22)
            g.box(FRAME, -0.08, -0.45, 0, 1.7, 0.12, 1.24)
            g.plate(
                PAINT,
                [
                    (-1.84, -0.28),
                    (-0.68, -0.28),
                    (-0.68, 1.04),
                    (-1.57, 1.04),
                    (-1.84, 0.75),
                ],
                0,
                1.24,
            )
            g.plate(
                PAINT,
                [
                    (-2.83, -0.22),
                    (-2.52, -0.52),
                    (-1.52, -0.52),
                    (-1.52, 0.78),
                    (-2.62, 0.78),
                    (-2.83, 0.54),
                ],
                0,
                1.25,
            )
            g.box(FRAME, -2.84, 0.22, 0, 0.022, 0.236, 1.2)
            for i in range(-3, 4):
                g.box(GOLD, -2.87, 0.22, i * 0.20, 0.012, 0.09, 0.055)
            g.box(EDGE, -1.19, 1.07, 0, 0.35, 0.054, 1.08)
            for side in (-1, 1):
                z = side * 1.25
                for i in range(8):
                    g.box(TIRE, -1.53 + i * 0.093, 0.45, z, 0.025, 0.26, 0.012)
                g.box(LAMP, -2.87, 0.34, side * 1.02, 0.026, 0.066, 0.11)
                g.box(GOLD, 0.45, -0.15, z, 0.98, 0.046, 0.016)
                for x in (-0.74, 0.08):
                    g.rod(FRAME, (x, 0.4, z), (x, 1.44, z), 0.023)
                g.rod(FRAME, (-0.74, 1.44, z), (0.08, 1.44, z), 0.023)
            g.rod(FRAME, (-1.06, 1, -0.79), (-1.06, 1.86, -0.79), 0.085)
        elif name in ("lanca", "braco"):
            a = template["shape"]["half_extents"][0]
            h = 0.26 if name == "lanca" else 0.18
            g.plate(
                PAINT,
                [(-a, -h), (a, -h), (a, 0.84 * h), (-0.15 * a, 1.62 * h), (-a, h)],
                0,
                h,
            )
            for side in (-1, 1):
                z = side * (h + 0.035)
                g.rod(GOLD, (-a + 0.18, -h * 0.62, z), (a - 0.22, -h * 0.62, z), 0.033)
                g.rod(FRAME, (-a, h * 0.66, z), (a, h * 0.5, z), 0.028)
                g.rod(
                    EDGE,
                    (a * side, 0, -h - 0.06),
                    (a * side, 0, h + 0.06),
                    h * 1.04,
                    16,
                )
                g.rod(
                    CHROME, (a * side, 0, -h - 0.08), (a * side, 0, h + 0.08), h * 0.51
                )
                g.rod(
                    FRAME,
                    (a * side * 0.8, h * 0.6, 0),
                    (a * side * 0.8, h * 1.98, 0),
                    0.085,
                )
            g.rod(PAINT, (-a * 0.8, h * 1.98, 0), (0.16 * a, h * 1.98, 0), 0.132)
            g.rod(CHROME, (0.16 * a, h * 1.98, 0), (a * 0.8, h * 1.98, 0), 0.08)
        elif name == "cacamba":
            g.box(EDGE, 0, 0, 0, 0.8, 0.06, 1.17)
            g.box(FRAME, 0.74, 0.49, 0, 0.06, 0.55, 1.17)
            for side in (-1, 1):
                g.plate(
                    EDGE,
                    [
                        (-0.8, -0.05),
                        (0.8, -0.05),
                        (0.8, 1.04),
                        (-0.2, 0.92),
                        (-0.8, 0.29),
                    ],
                    side * 1.115,
                    0.055,
                )
                g.box(FRAME, 0.28, 0.96, side * 0.29, 0.45, 0.17, 0.082)
            g.rod(CHROME, (0, 1.04, -0.43), (0, 1.04, 0.43), 0.102)
            for i in range(7):
                g.plate(
                    CHROME,
                    [(-1.04, -0.06), (-0.65, -0.06), (-0.65, 0.095)],
                    (i - 3) * 0.34,
                    0.082,
                )
        g.publish(assets, template)


def conifer(assets, profile, scale, name, rng):
    stem, limb = profile["rules"]
    rand = rng.uniform
    height = rand(*stem["length_m"].values()) * scale
    radius = stem["shape"]["radius"] * scale
    pine = profile["id"] == "pinus_strobus"
    bark = (0.105, 0.063, 0.034)
    foliage = [(0.018, 0.054, 0.028), (0.029, 0.088, 0.044), (0.065, 0.143, 0.053)]
    if pine:
        foliage = [(0.026, 0.065, 0.037), (0.058, 0.12, 0.051), (0.121, 0.185, 0.058)]
    g = Model()
    foot = -height / 2
    g.rod(bark, (0, foot - 0.24, 0), (0, -foot, 0), radius, 9, radius * 0.038)
    for i in range(6):
        angle = pi * i / 3
        g.rod(
            bark,
            (0, foot + radius * 1.8, 0),
            (radius * 3 * cos(angle), foot - 0.15, radius * 3 * sin(angle)),
            radius * 0.6,
            5,
            radius * 0.18,
        )
    count = rng.randint(*limb["count"].values())
    start = max(0.11, limb["insertion"]["min"])
    # Branch fans aggregate twigs, with irregular drooping tips and lit upper surfaces.
    for i in range(count):
        u = i / count
        y = foot + (start + u * (1 - start)) * height
        a = i * limb["azimuth_step"] + rand(-0.26, 0.26)
        length = (
            rand(*limb["length_m"].values())
            * scale
            * (1 - u) ** (0.51 if pine else 0.74)
        )
        length *= rand(0.69, 1.03)
        sag = length * rand(-0.20, 0.11) if pine else -length * rand(0.12, 0.47)
        width = length * (0.48 if pine else 0.32)
        c, s = cos(a), sin(a)

        def point(t, across, up):
            return (
                length * t * c - width * across * s,
                y + sag * t + up * width,
                length * t * s + width * across * c,
            )

        points = [point(0, 0, 0), point(0.51, 0, 0.56), point(1, 0, 0.13)]
        faces = []
        for sign in (-1, 1):
            last = 0
            for j, (along, across) in enumerate(
                (
                    (0.19, 0.95),
                    (0.53, 0.63),
                    (0.44, 0.98),
                    (0.82, 0.38),
                    (0.74, 0.59),
                    (1, 0.06),
                )
            ):
                points.append(point(along, across * sign, rand(-0.5, 0.08)))
                n = len(points) - 1
                f = (1, last, n)
                faces.append(f if sign > 0 else f[::-1])
                last = n
            faces.append((1, last, 2) if sign > 0 else (1, 2, last))
        g.mesh(foliage[min(2, int(2 * u + rng.random()))], points, faces)
    body = dict(
        id=name,
        shape=dict(kind="cylinder", radius=radius, half_height=height / 2),
        mass_kg=round(pi * radius**2 * height * stem["density"] / 3),
        piece=dict(foundation=True),
    )
    g.publish(assets, body)
    return body


def forest(m, assets, source):
    rng = random.Random(source["landscape"]["seed"])
    variants = [
        conifer(assets, source["profiles"][i % 2], scale, f"pinheiro{i}", rng)
        for i, scale in enumerate([0.58, 0.62, 0.76, 0.81, 0.96, 1.02])
    ]
    m["body_templates"].extend(variants)
    for _ in range(1400):
        x, z = rng.uniform(-46, 46), rng.uniform(-46, 46)
        if -33 < x < 23 and -12 < z < 21:
            continue
        if hypot(x, z) < 19 or (-13 < x < 13 and z > 15 and z < 28):
            continue
        h, _, bank, _ = ground(x, z)
        if bank < 1.7 or any(
            hypot(x - p["position"][0], z - p["position"][2]) < 5.3 for p in m["bodies"]
        ):
            continue
        tree = rng.choice(variants)
        y = h + tree["shape"]["half_height"] - 0.12
        m["bodies"].append(
            dict(
                id=f"arvore{len(m['bodies'])}", template=tree["id"], position=[x, y, z]
            )
        )
        if len(m["bodies"]) == 92:
            break


def configure_water(scene, controls, mode):
    earth = scene["earthwork"]
    site = earth["sites"][0]
    if mode == "river":
        return
    if mode == "off":
        earth.pop("water")
        site.pop("water")
        return
    scene["version"] = 163
    water = earth["water"]
    if mode == "visual":
        water.pop("sources")
        water.update(visual_only=True)
        return
    scene["name"] = "Vale das Águas"
    # An orange float makes the current visible and occupies a small part of
    # the water column. Its displacement geometry is independent of the mesh.
    radius = 0.50
    mechanics = scene["mechanics"]
    mechanics["body_templates"].append(
        dict(
            id="boia",
            shape=dict(kind="sphere", radius=radius),
            mass_kg=215,
            color=[1, 0.205, 0.022],
        )
    )
    mechanics["bodies"].append(
        dict(id="boia_rio", template="boia", position=[river(2.0), 2.25, 2])
    )
    water.update(
        metering=True,
        displacers=[dict(site=site["id"], body="boia_rio", radius=radius)],
    )

    if mode == "weather":
        scene.update(name="Vale do Clima", version=164)
        earth["weather"] = dict(
            site=site["id"],
            intensity_mm_h=144,
            duration_s=90,
            air_c=11,
            humidity=0.95,
            particles=7500,
            canopies=[
                dict(centre=[body["position"][0], body["position"][2]],
                     radius_m=2.15, interception=0.72, capacity_mm=0.7, drip_mm_h=24)
                for body in mechanics["bodies"] if body["template"].startswith("pinheiro")
            ],
            soils=[dict(material="relva", capacity_mm=1.2,
                        infiltration_mm_h=96, seepage_mm_h=8)],
        )

    # Adjacent transverse sections in the meadow, downstream of the fork.
    def cell(x):
        return round((x + HALF) / STEP)

    controls["iris"]["gauges"] = [
        dict(name=name, axis="z", face=cell(13), start=cell(left), end=cell(right))
        for name, left, right in [("Canal", -2, 12), ("Rio", 12, 29)]
    ]


def build(output, source, water_mode="river"):
    scene = read(QUARRY / "quarry.scene.json")
    scene.update(
        name="Vale dos Rios", version=161, wind=source["wind"], meshes=dict(assets=[])
    )
    scene["camera"].update(
        position=[-1.9, 11, 14.4], target=[6.3, 3.8, 0], fov_degrees=49
    )
    scene["light"] = deepcopy(source["light"])
    scene["light"]["atmosphere"].update(density=0.0016)
    scene["light"]["shadow"].update(
        center=[2, 3, 0], extent=45, resolution=2048, receiver_plane_bias=True
    )
    # A buried floor catches bodies below bedrock. The berm marks the work limit.
    scene["entities"][0]["transform"].update(
        position=[0, FLOOR - 0.25, 0], size=[96, 0.5, 96]
    )
    scene["entities"][1]["transform"]["position"] = [-38, ground(-38, 36)[0] + 1.1, 36]
    terrain(scene["earthwork"], source)
    controls, templates = machines(scene["mechanics"])
    assets = scene["meshes"]["assets"]
    visuals(assets, templates)
    forest(scene["mechanics"], assets, source)
    controls["iris"]["cutaway"] = [
        a["id"] for a in assets if a["id"].startswith("pinheiro")
    ]
    configure_water(scene, controls, water_mode)
    entry = "scenes/vale.scene.json"
    project = dict(version=1, name=scene["name"], entry_scene=entry, scenes=[entry])
    if water_mode == "weather":
        project["scenes"].append("scenes/neve.scene.json")
    (output / "scenes").mkdir(parents=True, exist_ok=True)
    (output / entry).write_text(json.dumps(scene, separators=(",", ":")) + "\n")
    if water_mode == "weather":
        scene["name"] = "Vale do Clima · Neve e degelo"
        scene["earthwork"]["weather"].update(
            intensity_mm_h=180, duration_s=45, air_c=-6,
            after_c=10, transition_s=10, melt_mm_h_per_c=24,
        )
        (output / project["scenes"][1]).write_text(json.dumps(scene, separators=(",", ":")) + "\n")
    (output / "controles.json").write_text(json.dumps(controls, indent=2) + "\n")
    (output / "ignis.project.json").write_text(json.dumps(project, indent=2) + "\n")
    if sys.platform == "darwin":
        launcher = output / "Jogar.command"
        launcher.write_text(
            '#!/bin/sh\ncd "$(dirname "$0")" || exit 1\n'
            'exec /Applications/Ignis.app/Contents/MacOS/launch --root "$PWD" '
            "--scene scenes/vale.scene.json --machine-controls controles.json\n"
        )
        launcher.chmod(0o755)
        if water_mode == "weather":
            snow = output / "Neve e degelo.command"
            snow.write_text(launcher.read_text().replace(entry, project["scenes"][1]))
            snow.chmod(0o755)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--vitrine",
        type=Path,
        help="Read profiles from a live Vitrine instead of the bundled subset",
    )
    parser.add_argument(
        "--water",
        choices=["river", "lab", "weather", "visual", "off"],
        default="river",
        help="River simulation, instrumented river, weather valley, fixed surface or dry site",
    )
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    names = {
        "river": "ignis-vale-dos-rios",
        "lab": "ignis-vale-das-aguas",
        "weather": "ignis-vale-clima",
        "visual": "ignis-vale-visual",
        "off": "ignis-vale-seco",
    }
    build(
        args.output or ROOT.parent / names[args.water],
        vitrine(args.vitrine) if args.vitrine else read(SOURCE),
        args.water,
    )
