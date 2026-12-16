"""Author a local, editable lake scene with live water, trees and atmospheric media."""
import base64
import json
from math import sin, cos, hypot
import random
import struct

from build_river_valley import Model, ROOT, SOURCE, conifer, read


def ground(x, z):
    shore = hypot((x - 1) * 0.84, (z - 1) * 1.43) - 7.2 + 0.47 * sin(0.9 * x + z)
    return min(0.72, max(-1.7, 0.52 * shore)) + max(0, shore - 5) * (
        0.11 + 0.064 * sin(x * 0.6) * cos(z * 0.3)
    )


def lake(source):
    site = dict(
        id="lake", cells=[64, 64], cell_size=0.5, origin=[-16, -3, -16],
        layers=[dict(material="soil", thickness=3)], chunks={}, water={},
        landscape=dict(source["landscape"], turf="turf", soil="soil", tree_density=0.62),
    )
    for k in range(2):
        for j in range(2):
            bed, water = bytearray(), bytearray()
            for iz in range(32):
                for ix in range(32):
                    h = ground(16 * j + ix / 2 - 15.75, 16 * k + iz / 2 - 15.75)
                    bed.extend(struct.pack("<BBfBf", 2, 0, h + 2.8, int(h > 0.12), 0.2))
                    water.extend(struct.pack("<f", max(0, -h)))
            key = f"{j},{k}"
            site["chunks"][key] = base64.b64encode(bed).decode()
            site["water"][key] = base64.b64encode(water).decode()
    return dict(
        materials=[
            dict(id="soil", color=[0.24, 0.144, 0.061], repose_degrees=85),
            dict(id="turf", color=[0.083, 0.145, 0.043], repose_degrees=85),
        ],
        sites=[site],
        water=dict(shallow_color=[0.08, 0.32, 0.31], deep_color=[0.014, 0.097, 0.125],
                   opacity=0.91, clarity_m=1.7),
    )


def cabin(assets):
    g = Model()
    logs = (0.26, 0.095, 0.04)
    beams = (0.086, 0.038, 0.02)
    roof = (0.11, 0.13, 0.15)
    stone = (0.27, 0.25, 0.21)
    g.box(stone, 0, 0.46, 0, 2.15, 0.46, 1.7)
    g.plate(logs, [(-2, 0.9), (2, 0.9), (2, 3), (0, 4.25), (-2, 3)], 0, 1.55)
    for side in (-1, 1):
        x = side * 1.22
        g.box(beams, x, 2.04, 1.57, 0.47, 0.54, 0.055)
        for i in (-1, 1):
            for j in (-1, 1):
                g.box((1, 0.64, 0.23), x + i * 0.18, 2.04 + j * 0.22, 1.63, 0.15, 0.19, 0.02)
        g.box(beams, 1.94 * side, 1.94, 1.56, 0.08, 1.05, 0.1)
        outline = [(0, 4.21), (side * 2.4, 2.71), (side * 2.4, 2.9), (0, 4.4)]
        g.plate(roof, outline[::side], 0, 1.92)
    g.box(beams, 0, 1.9, 1.57, 0.43, 1, 0.1)
    g.box(stone, -1.05, 4.06, -0.4, 0.27, 0.92, 0.27)
    g.box(beams, -1.05, 4.98, -0.4, 0.34, 0.09, 0.34)
    # A landing gives a scale cue and silhouettes crossing the lake mist.
    for i in range(23):
        g.box((0.28, 0.15, 0.075), 0, 0.85 - i * 0.018, 1.95 + 0.23 * i, 0.92, 0.055, 0.106)
    for x in (-0.84, 0.84):
        for i in range(3):
            g.rod(beams, (x, -0.95, 4.6 + i * 1.25), (x, 1.13 - 0.12*i, 4.6 + i * 1.25), 0.105)
    body = dict(id="cabin")
    g.publish(assets, body)
    return body


def author():
    scene = read(ROOT / "examples/wind-smoke.scene.json")
    source = read(SOURCE)
    scene.pop("particles")
    scene.update(name="Morning at Pine Lake", version=162, light=source["light"],
                 earthwork=lake(source), meshes=dict(assets=[], instances=[]))
    scene["camera"].update(position=[4.6, 3.15, 11.8], target=[-1.2, 2.5, -3.6], fov_degrees=51)
    scene["light"].update(direction=[-0.24, -0.91, -0.39], ambient=0.47,
                          direct_intensity=1.46, direct_color=[1, 0.81, 0.60])
    scene["light"]["atmosphere"].update(density=0.0035, color=[0.56, 0.69, 0.8])
    scene["light"]["shadow"].update(center=[0, 2, 0], extent=28, resolution=2048)
    scene["wind"]["field"].update(mean=[1.35, 0, 0.08])
    scene["wind"]["field"]["turbulence"].update(rms_speed=0.42, advection=[1.35, 0, 0.08])
    assets = scene["meshes"]["assets"]
    instances = scene["meshes"]["instances"]
    rng = random.Random(714)

    def place(model, x, y, z, angle):
        for v in model["visuals"]:
            instances.append(dict(id=f"detail_{len(instances)}", asset=v["asset"],
                                  position=[x, y, z], scale=1, color=v["color"],
                                  rotation=[0, sin(angle / 2), 0, cos(angle / 2)]))

    place(cabin(assets), -4.2, 0, -6.8, 0)
    canopy = []
    for i in range(3):
        tree = conifer(assets, source["profiles"][i % 2], 0.36 + 0.094 * i, f"fir{i}", rng)
        half = tree["shape"]["half_height"]
        # Mesh origins on the ground are shared with the canopy map.
        for asset in assets[-len(tree["visuals"]):]:
            for p in asset["geometry"]["positions"]:
                p[1] += half
        canopy.append(tree["visuals"][0]["asset"])
        for _ in range(32):
            x, z = rng.uniform(-15.7, 15.7), rng.uniform(-15.7, 15.7)
            if z > 1 and -9 < x < 10 or -9 < x < 2 and -11 < z < -1 or ground(x, z) < 0.46:
                continue
            place(tree, x, ground(x, z), z, rng.random() * 6.28)
    scene["mist"] = dict(
        distance_m=49, quality="balanced",
        automatic=dict(enabled=True, canopy_assets=canopy, canopy_radius_m=4.2,
                       humidity=0.91, cooling_c=3.2, density=0.143, height_m=2.65,
                       forest=0.72, scale_m=2.6, variation=0.9, color=[0.53, 0.66, 0.81]),
        zones=[
            dict(id="Chimney", kind="smoke", center=[-5.25, 5.04, -7.2],
                 size=[1.12, 1.3, 1.12], color=[0.165, 0.185, 0.215], density=1.05,
                 rise_mps=1.65, cooling=0.42, release=True, spread=0.29, lifetime_s=6,
                 scale_m=1.3, variation=0.94),
            dict(id="Hot spring", kind="steam", center=[3.8, 0.08, 1.3],
                 size=[1.4, 1.1, 1.4], color=[0.92, 0.96, 1], density=0.39,
                 rise_mps=1.05, cooling=0.44, release=True, spread=0.5, lifetime_s=2.9,
                 scale_m=0.7, variation=0.96, wind=0.46),
            dict(id="Clear shore", mode="exclude", center=[2.8, 1, 5.6], size=[7, 6, 5]),
        ],
    )
    out = ROOT / "artifacts/mist/morning.scene.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(scene, separators=(",", ":")) + "\n")
    print(out)


if __name__ == "__main__":
    author()
