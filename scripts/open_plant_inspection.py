#!/usr/bin/env python3
"""Open a plant scene with native mouse/WASD inspection flight already enabled.

Only the session gains an inspection player; the authored scene is never saved.
Use this launcher for interactive plant reviews instead of a fixed --window view.
"""
import argparse
import math
import os
import json
from pathlib import Path
import subprocess

from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', default='artifacts/moss-layer/current.scene.json')
    parser.add_argument('--eye', type=float, nargs=3, default=[65, 36, 105])
    parser.add_argument('--target', type=float, nargs=3, default=[0, 14, 0])
    parser.add_argument('--fov', type=float, default=37)
    parser.add_argument('--speed', type=float, default=8)
    parser.add_argument('--fast-speed', type=float, default=35)
    parser.add_argument('--near-clip', type=float, default=.5,
                        help='Near plane in metres; very small values reduce depth precision')
    parser.add_argument('--world-ambient', action='store_true', help='Cached world-space ambient visibility')
    parser.add_argument('--reverse-depth', action='store_true',
                        help='Experimental precise depth for opaque shared-mesh inspection')
    parser.add_argument('--quality', action='store_true', help='HDR filmic output and spatial antialiasing')
    parser.add_argument('--screen-occlusion', action='store_true',
                        help='Experimental depth-derived contact obscurance')
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--light-config', type=Path,
                        help='Session-only Light JSON inside the project')
    args = parser.parse_args()
    if args.world_ambient:
        os.environ['IGNIS_WORLD_AMBIENT'] = '1'
    if args.reverse_depth:
        os.environ['IGNIS_INSPECTION_REVERSE_Z'] = '1'
    if args.quality:
        os.environ['IGNIS_RENDER_QUALITY'] = '1'
    if args.screen_occlusion:
        os.environ['IGNIS_SCREEN_OCCLUSION'] = '1'
    light = None
    if args.light_config:
        light_path = (ROOT / args.light_config).resolve()
        if not light_path.is_relative_to(ROOT) or not light_path.is_file():
            parser.error('Choose an existing lighting configuration inside the project')
        light = json.loads(light_path.read_text())
    scene = (ROOT / args.scene).resolve()
    if not scene.is_file() or not scene.is_relative_to(ROOT):
        parser.error('Choose an existing scene inside the project root')
    direction = [b-a for a, b in zip(args.eye, args.target)]
    distance = math.sqrt(sum(v*v for v in direction))
    values = [*args.eye, *args.target, args.fov, args.speed, args.fast_speed, args.near_clip]
    if not all(math.isfinite(v) for v in values) or distance < .001:
        parser.error('Camera coordinates must be finite and eye/target distinct')
    if not 10 <= args.fov <= 120 or not .1 <= args.speed <= 5000 or not args.speed <= args.fast_speed <= 10000:
        parser.error('Invalid inspection FOV or movement speeds')
    if not .01 <= args.near_clip <= 10:
        parser.error('Near clip must be in [0.01,10] metres')
    out = ROOT / 'artifacts/plant-inspection'
    out.mkdir(parents=True, exist_ok=True)
    stamp = out / 'launch.json'
    if stamp.exists():
        previous = json.loads(stamp.read_text())
        command = subprocess.run(['ps', '-p', str(previous['pid']), '-o', 'command='],
                                 capture_output=True, text=True).stdout
        if str(previous['binary']) in command and '--mcp' in command:
            parser.error('The plant inspection window is already open; close it before reopening')
    entry = Path('/Applications/Ignis.app/Contents/MacOS/ignis')
    binary = args.binary or (entry if entry.is_file() else ROOT / 'target/release/ignis')
    c = Client(binary, window=True, detached=True, log_path=out / 'window.log',
               startup_args=('--scene', str(scene.relative_to(ROOT)), '--continuous'))
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='plant-inspection', version='1')))
        c.request('notifications/initialized', notification=True)
        if light is not None:
            c.call('set_light', light=light)
        c.call('set_viewport_performance', settings=dict(enabled=False, vsync=False))
        # A session-only controller gives the existing native flight API an owner.
        # First-person presentation hides its body; plant geometry is unchanged.
        eye_height = 1.45
        player = dict(id='plant_inspector', name='Plant inspection', body='player',
                      color=[1, .5, .08],
                      transform=dict(position=[args.eye[0], args.eye[1] + .8 - eye_height, args.eye[2]],
                                     size=[.7, 1.6, .7]),
                      character_controller=dict(max_slope_degrees=45, slide_slope_degrees=50,
                                                offset=.01, snap_distance=.2))
        c.call('edit_scene', edits=[dict(op='upsert', entity=player)])
        view = dict(actor=player['id'], mode='first_person', eye_height=eye_height,
                    yaw_degrees=math.degrees(math.atan2(direction[0], -direction[2])),
                    pitch_degrees=math.degrees(math.asin(direction[1] / distance)),
                    fov_degrees=args.fov)
        c.call('set_player_view', view=view)
        c.call('set_inspection_flight', config=dict(speed=args.speed, fast_speed=args.fast_speed,
                                                  follow_pitch=True, near_clip=args.near_clip))
        c.call('play')
        c.call('set_viewport_performance', settings=dict(enabled=True, vsync=False))
        result = dict(pid=c.process.pid, binary=str(binary), scene=str(scene.relative_to(ROOT)),
                      view=c.call('inspect_player_view'), flight=c.call('inspect_inspection_flight'),
                      controls='Click+mouse look; WASD move; Space up; C down; Shift fast; Ctrl slow; Esc release; F3 FPS',
                      lighting_override=light,
                      world_ambient_requested=os.environ.get('IGNIS_WORLD_AMBIENT') == '1',
                      reverse_depth_requested=os.environ.get('IGNIS_INSPECTION_REVERSE_Z') == '1',
                      quality_requested=os.environ.get("IGNIS_RENDER_QUALITY") == "1",
                      screen_occlusion_requested=os.environ.get('IGNIS_SCREEN_OCCLUSION') == '1',
                      source_saved=False)
        stamp.write_text(json.dumps(result, indent=2) + '\n')
        print(json.dumps(result))
    except BaseException:
        c.close()
        raise
    else:
        c.process.stdin.close()
        c.process.stdout.close()
        c.log.close()


if __name__ == '__main__':
    main()
