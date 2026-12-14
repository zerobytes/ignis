#!/usr/bin/env python3
"""Move a planet environment's wind field into its scene's world wind.

Since environment version 3 the field is the scene's `wind` document (the one
world wind, shared by the simulation, the GPU grid and the grass); the
environment keeps only `wind.origin` (where the field's frame sits on the
planet) and `wind.grass_response`.

Usage:
    python3 scripts/migrate_planet_wind.py PROJECT/world/mundo.environment.json \
        PROJECT/scenes/Mundo.scene.json [--dry-run]

The scene must have a calm wind (no field yet) or the same field. Groundcover
masks are keyed on the environment, so prepare them again afterwards
(`PreparePlanetGroundcover`).
"""
import argparse
import json
from pathlib import Path

SCENE_VERSION = 116  # wind::SCENE_VERSION
ENVIRONMENT_VERSION = 3


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('environment', type=Path)
    parser.add_argument('scene', type=Path)
    parser.add_argument('--dry-run', action='store_true')
    args = parser.parse_args()
    environment = json.loads(args.environment.read_text())
    scene = json.loads(args.scene.read_text())
    wind = environment.get('wind')
    if not wind or 'field' not in wind:
        print(f'{args.environment}: no wind field to move')
        return
    field = wind.pop('field')
    current = scene.get('wind', {}).get('field')
    if current not in (None, {}, field):
        raise SystemExit(f'{args.scene} already has a different wind field; merge them by hand')
    scene.setdefault('wind', {'version': 1})['field'] = field
    scene['version'] = max(scene.get('version', 0), SCENE_VERSION)
    environment['version'] = max(environment.get('version', 1), ENVIRONMENT_VERSION)
    if args.dry_run:
        print(json.dumps({'environment': environment['wind'], 'scene_wind': scene['wind']}, indent=2))
        return
    args.environment.write_text(json.dumps(environment, indent=2) + '\n')
    args.scene.write_text(json.dumps(scene, indent=2) + '\n')
    print(f'Moved the wind field into {args.scene}; prepare the groundcover again.')


if __name__ == '__main__':
    main()
