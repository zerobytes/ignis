#!/usr/bin/env python3
"""Author a seeded birch landscape on the existing native 20 km terrain.

Cold scene construction only. Tree source/LOD packages and terrain physics are
reused; this does not create a streaming system or run a validation suite.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path
import random
import time

from build_representative_forest import Grid, grove
from verify_lab import Client, ROOT, SCENE_VERSION


def tile_terrain(scene, grids, assets, meters):
    """Partition existing triangles without changing their positions/diagonals.

    Small native assets let the existing atmospheric compiler/culler operate by
    region. Physics uses the same triangles, rather than a separate coarse floor.
    """
    if not math.isfinite(meters) or meters <= 0:
        raise ValueError('Terrain tile spacing must be finite and positive')
    source_ids = {g.instance['asset'] for g in grids}
    instance_ids = {g.instance['id'] for g in grids}
    scene['meshes']['assets'] = [a for a in scene['meshes']['assets'] if a['id'] not in source_ids]
    scene['meshes']['instances'] = [i for i in scene['meshes']['instances'] if i['id'] not in instance_ids]
    scene['collision_meshes'] = [i for i in scene['collision_meshes'] if i not in instance_ids]
    published = []

    def cuts(axis):
        output = [0]
        target = axis[0] + meters
        for index, value in enumerate(axis[1:-1], 1):
            if value >= target:
                output.append(index)
                target = value + meters
        output.append(len(axis) - 1)
        return output

    for grid in grids:
        source = assets[grid.instance['asset']]
        geometry = source['geometry']
        xs, zs = cuts(grid.xs), cuts(grid.zs)
        for iz, (z0, z1) in enumerate(zip(zs, zs[1:])):
            for ix, (x0, x1) in enumerate(zip(xs, xs[1:])):
                width = x1 - x0 + 1
                indices = [row*grid.width+col for row in range(z0, z1+1) for col in range(x0, x1+1)]
                positions = [geometry['positions'][i] for i in indices]
                triangles = []
                for row in range(z1-z0):
                    for col in range(x1-x0):
                        a = row*width+col
                        triangles.extend([[a, a+width, a+1], [a+1, a+width, a+width+1]])
                identifier = f'{grid.instance["id"]}_tile_{ix}_{iz}'
                tile = dict(positions=positions, triangles=triangles)
                if geometry.get('material_coordinates') is not None:
                    tile['material_coordinates'] = [geometry['material_coordinates'][i] for i in indices]
                scene['meshes']['assets'].append(dict(source, id=identifier, geometry=tile))
                scene['meshes']['instances'].append(dict(grid.instance, id=identifier, asset=identifier))
                scene['collision_meshes'].append(identifier)
                published.append(identifier)
    return published


def build(recipe, compile_native=True):
    paths = {key: (ROOT / recipe[key]).resolve() for key in
             ('terrain_scene', 'terrain_placement', 'tree_scene', 'tree_lods', 'output')}
    if any(not path.is_relative_to(ROOT) for path in paths.values()):
        raise ValueError('Scene inputs/output must belong to this checkout')
    count = recipe['trees']
    spacing = recipe['minimum_spacing_meters']
    heights = recipe['height_range_meters']
    if (type(count) is not int or count < 1 or not math.isfinite(spacing) or spacing <= 0
            or len(heights) != 2 or not 0 < heights[0] <= heights[1]
            or not 0 <= recipe['maximum_slope_degrees'] < 85):
        raise ValueError('Invalid population, spacing, height or slope')
    if not paths['tree_lods'].is_file():
        raise ValueError('Compile the birch IGL2 package before building this scene')
    terrain_bytes = paths['terrain_scene'].read_bytes()
    scene = json.loads(terrain_bytes)
    placement = json.loads(paths['terrain_placement'].read_text())
    tree_bytes = paths['tree_scene'].read_bytes()
    tree = json.loads(tree_bytes)
    tree_instances = [i for i in tree['meshes']['instances'] if i['id'] != 'birch_ground']
    tree_ids = {i['asset'] for i in tree_instances}
    tree_assets = [a for a in tree['meshes']['assets'] if a['id'] in tree_ids]
    if len(tree_instances) != 2 or len(tree_assets) != 2:
        raise ValueError('The chosen birch source must contain its original wood/crown pair')
    if any(i['position'] != [0, 0, 0] or i['scale'] != 1 or
           i['rotation'] != [0, 0, 0, 1] for i in tree_instances):
        raise ValueError('Tree source needs identity transforms; do not flatten the canonical source')
    assets = {a['id']: a for a in scene['meshes']['assets']}
    instances = {i['id']: i for i in scene['meshes']['instances']}
    if tree_ids.intersection(assets):
        raise ValueError('Terrain input already contains this tree')
    grids = [Grid(instances[i], assets[instances[i]['asset']]) for i in placement['terrain_instances']]
    bounds = placement['bounds_xz']
    lower, upper = bounds['min'], bounds['max']
    if upper[0] - lower[0] != 20000 or upper[1] - lower[1] != 20000:
        raise ValueError('This recipe requires the published 20 x 20 km region')

    def sample(x, z):
        samples = [g.sample(x, z) for g in grids
                   if g.bounds[0] <= x <= g.bounds[2] and g.bounds[1] <= z <= g.bounds[3]]
        return max((p for p in samples if p is not None), default=None)

    ymin = min(p[1] for a in tree_assets for p in a['geometry']['positions'])
    ymax = max(p[1] for a in tree_assets for p in a['geometry']['positions'])
    source_height = ymax - ymin
    minimum_cos = math.cos(math.radians(recipe['maximum_slope_degrees']))
    rng = random.Random(recipe['seed'])
    occupied = defaultdict(list)
    objects = scene['meshes'].setdefault('objects', [])
    scene['meshes']['assets'].extend(tree_assets)
    bins = Counter()
    accepted = attempts = 0
    while accepted < count:
        attempts += 1
        if attempts > max(100000, count * 500):
            raise ValueError('Requested population does not fit the recipe; adjust spacing/slope/density')
        x, z = rng.uniform(lower[0] + 20, upper[0] - 20), rng.uniform(lower[1] + 20, upper[1] - 20)
        # Broad, continuous seeded woodland patches across the entire domain.
        # There is no camera-dependent density or separately populated centre square.
        field = grove(x * .16, z * .16, recipe['seed'])
        probability = .015 + .985 * max(0, min(1, (field - .37) / .4)) ** 2
        if rng.random() > probability:
            continue
        surface = sample(x, z)
        if surface is None:
            continue
        y, cosine = surface
        if y <= 3 or y > recipe['tree_line_meters'] or cosine < minimum_cos:
            continue
        if any((x-c['center'][0])**2+(z-c['center'][1])**2 < c['radius_meters']**2
               for c in placement.get('clearings', [])):
            continue
        cell = math.floor(x / spacing), math.floor(z / spacing)
        if any((x-px)**2+(z-pz)**2 < spacing**2
               for dx in (-1, 0, 1) for dz in (-1, 0, 1)
               for px, pz in occupied.get((cell[0]+dx, cell[1]+dz), ())):
            continue
        occupied[cell].append((x, z))
        scale = rng.uniform(*heights) / source_height
        yaw = rng.uniform(0, math.tau)
        position = [round(x, 4), round(y - ymin * scale - .1, 4), round(z, 4)]
        rotation = [0, math.sin(yaw / 2), 0, math.cos(yaw / 2)]
        # One geometric species; mild tint/height/yaw variation, original materials.
        tint = rng.uniform(.88, 1.0)
        members = []
        for part, source in enumerate(tree_instances):
            identifier = f'birch-{accepted:06d}-{part}'
            members.append(identifier)
            scene['meshes']['instances'].append(dict(id=identifier, asset=source['asset'],
                position=position, rotation=rotation, scale=scale,
                color=[c*tint for c in source['color']], playback=None))
        objects.append(dict(id=f'birch-{accepted:06d}', members=members))
        bins[math.floor(x / 1000), math.floor(z / 1000)] += 1
        accepted += 1

    terrain_tiles = tile_terrain(scene, grids, assets, recipe['terrain_tile_meters'])
    scene['version'] = SCENE_VERSION
    x, z = recipe['observer_xz']
    ground = sample(x, z)
    if ground is None:
        raise ValueError('Observer lies outside the physical terrain')
    eye = [x, ground[0] + recipe['observer_clearance_meters'], z]
    player = next(e for e in scene['entities'] if e.get('body') == 'player')
    player['transform']['position'] = [eye[0], eye[1] - 1.65 + player['transform']['size'][1]/2, eye[2]]
    yaw, pitch = map(math.radians, (recipe['view_yaw_degrees'], recipe['view_pitch_degrees']))
    forward = [math.sin(yaw)*math.cos(pitch), math.sin(pitch), -math.cos(yaw)*math.cos(pitch)]
    scene['camera'] = dict(position=eye, target=[p+f*1000 for p, f in zip(eye, forward)],
                           fov_degrees=recipe['fov_degrees'])
    # Warm directional response and layered blue distance, without background blur.
    # Existing atmospheric shortcuts currently require no environment/shadow pass.
    scene['light'] = dict(direction=[.5, -.82, -.35], ambient=.23,
        direct_intensity=1.2, direct_color=[1., .91, .73],
        atmosphere=dict(density=.00006, color=[.70, .80, .93], sun_color=[1., .77, .42],
            sun_strength=.16, layers=dict(sky_color=[.70, .80, .93],
                mountain_color=[.012, .035, .075], detail_start=1500., detail_end=9000., influence=1.),
            reduce_details=True, silhouette_error_px=.5, color_error=.002))
    out = paths['output']
    out.mkdir(parents=True, exist_ok=True)
    destination = out / 'world.scene.json'
    temporary = out / 'world.scene.pending'
    with temporary.open('w') as stream:
        json.dump(scene, stream, separators=(',', ':'))
    temporary.replace(destination)
    report = dict(extent_meters=[20000, 20000], area_square_kilometers=400, trees=count,
        tree_components=count*len(tree_instances), seed=recipe['seed'], placement_attempts=attempts,
        source_tree_triangles=sum(len(a['geometry']['triangles']) for a in tree_assets),
        terrain_triangles=sum(len(assets[instances[i]['asset']]['geometry']['triangles'])
                              for i in placement['terrain_instances']),
        terrain_source_sha256=hashlib.sha256(terrain_bytes).hexdigest(),
        tree_source_sha256=hashlib.sha256(tree_bytes).hexdigest(),
        lod_sha256=hashlib.sha256(paths['tree_lods'].read_bytes()).hexdigest(),
        terrain_collision_instances=scene['collision_meshes'], tree_collision=False,
        terrain_tiles=len(terrain_tiles),
        streaming=False, initial_camera=scene['camera'],
        view=dict(actor=player['id'], mode='first_person', eye_height=1.65,
            yaw_degrees=recipe['view_yaw_degrees'], pitch_degrees=recipe['view_pitch_degrees'],
            fov_degrees=recipe['fov_degrees']),
        flight=dict(speed=100., fast_speed=600., follow_pitch=True, near_clip=1.),
        population_per_square_kilometer={f'{x},{z}': n for (x, z), n in sorted(bins.items())},
        recipe=recipe)
    (out / 'population.json').write_text(json.dumps(report, indent=2) + '\n')
    if compile_native:
        c = Client(ROOT / 'target/release/ignis', log_path=out / 'preparation.log',
                   startup_args=('--scene', str(destination.relative_to(ROOT)), '--continuous'))
        try:
            c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                        clientInfo=dict(name='horizon-birch-world-builder', version='1')))
            c.request('notifications/initialized', notification=True)
            c.call('pause')
            started = time.monotonic()
            c.call('edit_scene', edits=[dict(op='compile_distant_meshes')])
            report['atmospheric_compile_seconds'] = time.monotonic() - started
            c.call('save_scene', path=str(destination.relative_to(ROOT)))
        finally:
            c.close()
        (out / 'population.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({k: report[k] for k in ('extent_meters', 'trees', 'tree_components', 'terrain_triangles')}
                     | dict(scene=str(destination))))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--recipe', type=Path, default=ROOT / 'examples/horizon-birch-world.recipe.json')
    parser.add_argument('--trees', type=int, help='Override population; constrained by space and hardware')
    parser.add_argument('--seed', type=int)
    parser.add_argument('--prepare-only', action='store_true', help='Write the scene without native atmospheric compilation')
    args = parser.parse_args()
    settings = json.loads(args.recipe.read_text())
    for key in ('trees', 'seed'):
        value = getattr(args, key)
        if value is not None:
            settings[key] = value
    build(settings, compile_native=not args.prepare_only)
