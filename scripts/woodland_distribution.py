"""Cold woodland placement: dense stands with bounded local trunk spacing.

Only point distribution. The caller supplies terrain/habitat and publishes its
own assets; no species, rendering, camera or simulation dependency.
"""
from collections import defaultdict
import math
import random


def ellipse_distance(x, z, shape):
    dx, dz = x-shape['center'][0], z-shape['center'][1]
    angle = shape['angle']
    u = (math.cos(angle)*dx+math.sin(angle)*dz)/shape['radii'][0]
    v = (-math.sin(angle)*dx+math.cos(angle)*dz)/shape['radii'][1]
    theta = math.atan2(v, u)
    phase = shape['phase']
    boundary = (1 + .18*math.sin(theta*3+phase)
                + .13*math.sin(theta*5-phase) + .07*math.sin(theta*11+phase*2))
    return math.hypot(u, v)/boundary


def distribute(count, seed, bounds, habitat, settings):
    minimum, maximum = settings['neighbor_distance_meters']
    stands = settings['stands']
    glade_min, glade_max = settings['clearing_radius_meters']
    if (not all(math.isfinite(v) for v in (minimum, maximum, glade_min, glade_max))
            or not 0 < minimum < maximum or not 0 < glade_min <= glade_max
            or type(stands) is not int or stands < 1 or count < stands*2):
        raise ValueError('Woodlands need valid distances/clearings and at least two trees per stand')
    rng = random.Random(seed)
    cells = defaultdict(list)
    points, forests, nearest = [], [], []
    attempts = 0
    weights = [rng.uniform(.65, 1.35) for _ in range(stands)]
    available = count-stands*2
    quotas = [2+int(available*w/sum(weights)) for w in weights]
    for index in range(count-sum(quotas)):
        quotas[index % stands] += 1
    # The same spatial index enforces the minimum and maintains actual 3D
    # nearest-neighbour distances while accepting points, including first seeds.
    cell_size = maximum

    def nearby(x, z):
        cx, cz = math.floor(x/cell_size), math.floor(z/cell_size)
        for dx in (-1, 0, 1):
            for dz in (-1, 0, 1):
                yield from cells.get((cx+dx, cz+dz), ())

    def candidate(x, z, forest):
        nonlocal attempts
        attempts += 1
        x, z = round(x, 4), round(z, 4)
        if (not bounds[0][0]+20 < x < bounds[1][0]-20
                or not bounds[0][1]+20 < z < bounds[1][1]-20
                or ellipse_distance(x, z, forest) > 1
                or any(ellipse_distance(x, z, clearing) < 1 for clearing in forest['clearings'])):
            return None
        y = habitat(x, z)
        if y is None:
            return None
        p = (x, y, z)
        # Horizontal separation >= minimum also guarantees 3D separation.
        if any(math.hypot(x-points[i][0], z-points[i][2]) < minimum for i in nearby(x, z)):
            return None
        return p

    def insert(p):
        index = len(points)
        nearest.append(math.inf)
        for other in nearby(p[0], p[2]):
            distance = math.dist(p, points[other])
            nearest[index] = min(nearest[index], distance)
            nearest[other] = min(nearest[other], distance)
        points.append(p)
        cells[math.floor(p[0]/cell_size), math.floor(p[2]/cell_size)].append(index)
        return index

    for quota in quotas:
        forest = None
        for _ in range(10000):
            x = rng.uniform(bounds[0][0]+700, bounds[1][0]-700)
            z = rng.uniform(bounds[0][1]+700, bounds[1][1]-700)
            if habitat(x, z) is None or any(math.hypot(x-f['center'][0], z-f['center'][1]) < 1800 for f in forests):
                continue
            radius = max(300., math.sqrt(quota*minimum**2*4/math.pi)+glade_max)
            clearing = dict(center=[x, z], radii=[rng.uniform(glade_min, glade_max),
                            rng.uniform(glade_min, glade_max)], angle=rng.uniform(0, math.tau), phase=rng.uniform(0, math.tau))
            forest = dict(center=[x, z], radii=[radius*rng.uniform(.9, 1.25), radius*rng.uniform(.8, 1.1)],
                          angle=rng.uniform(0, math.tau), phase=rng.uniform(0, math.tau), clearings=[clearing])
            # Overlapping, offset lobes make open meadows and passages rather
            # than repeating the same isolated oval hole in every woodland.
            for _ in range(rng.randint(1, 3)):
                direction = rng.uniform(0, math.tau)
                offset = rng.uniform(glade_max*.55, radius*.65)
                forest['clearings'].append(dict(
                    center=[x+math.cos(direction)*offset, z+math.sin(direction)*offset],
                    radii=[rng.uniform(glade_min, glade_max)*rng.uniform(.8, 1.5),
                           rng.uniform(glade_min, glade_max)],
                    angle=rng.uniform(0, math.tau), phase=rng.uniform(0, math.tau)))
            # Establish a nearby pair before admitting a stand; an isolated seed
            # cannot satisfy the requested maximum neighbour distance.
            pair = None
            for _ in range(400):
                angle = rng.uniform(0, math.tau)
                distance = max(clearing['radii'])*rng.uniform(1.2, 1.7)
                first = candidate(x+math.cos(angle)*distance, z+math.sin(angle)*distance, forest)
                if first is None:
                    continue
                angle = rng.uniform(0, math.tau)
                distance = rng.uniform(minimum*1.05, maximum*.9)
                second = candidate(first[0]+math.cos(angle)*distance, first[2]+math.sin(angle)*distance, forest)
                if second is not None and minimum <= math.dist(first, second) <= maximum:
                    pair = first, second
                    break
            if pair:
                break
            forest = None
        if forest is None:
            raise ValueError('Cannot place the requested stands in this terrain/habitat')
        first_index = len(points)
        active = [insert(p) for p in pair]
        # Seed several irregularly scattered growth fronts, not equally spaced
        # points on a ring. Every seed is paired, preserving the neighbour bound.
        fronts = min(7, quota//2)
        for _front in range(1, fronts):
            for _ in range(150):
                angle = rng.uniform(0, math.tau)
                distance = math.sqrt(rng.uniform(.12, .85))
                first = candidate(forest['center'][0]+math.cos(angle)*distance*forest['radii'][0],
                                  forest['center'][1]+math.sin(angle)*distance*forest['radii'][1], forest)
                if first is None:
                    continue
                direction = rng.uniform(0, math.tau)
                step = rng.uniform(minimum*1.05, maximum*.9)
                second = candidate(first[0]+math.cos(direction)*step,
                                   first[2]+math.sin(direction)*step, forest)
                if second is not None and minimum <= math.dist(first, second) <= maximum:
                    active.extend(insert(p) for p in (first, second))
                    break
        while len(points)-first_index < quota and active:
            slot = rng.randrange(len(active))
            parent = points[active[slot]]
            accepted = False
            for _ in range(28):
                angle = rng.uniform(0, math.tau)
                distance = rng.uniform(minimum*1.001, maximum*.98)
                p = candidate(parent[0]+math.cos(angle)*distance, parent[2]+math.sin(angle)*distance, forest)
                if p is None or math.dist(parent, p) > maximum:
                    continue
                active.append(insert(p))
                accepted = True
                break
            if not accepted:
                active[slot] = active[-1]
                active.pop()
        if len(points)-first_index != quota:
            raise ValueError('Woodland cannot fit its population; enlarge its domain or relax habitat settings')
        forest['trees'] = quota
        forest['first_tree'] = first_index
        forest['bounds_xz'] = [
            [min(p[k] for p in points[first_index:]) for k in (0, 2)],
            [max(p[k] for p in points[first_index:]) for k in (0, 2)]]
        forests.append(forest)
    if not all(minimum <= distance <= maximum for distance in nearest):
        raise ValueError('The woodland placement cannot be published with isolated or overlapping trunks')
    return points, dict(stands=forests, candidate_attempts=attempts,
                       neighbor_distance_meters=dict(min=min(nearest), max=max(nearest),
                           mean=sum(nearest)/len(nearest)),
                       distance_definition='3D nearest trunk base; minimum also enforced in horizontal projection')
