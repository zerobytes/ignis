#!/usr/bin/env python3
"""Wind authoring tools over MCP: presets, field edits, arrows, editor panel.

Usage: python3 scripts/verify_wind_tools.py [--binary target/release/ignis]
Writes artifacts/wind/tools/{verification.json,*.png}.
"""
import argparse
import json
from pathlib import Path
from verify_lab import Client, ROOT

OUT = ROOT / 'artifacts/wind/tools'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/ignis')
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    c = Client(args.binary, log_path=OUT / 'runtime.log')
    report = {'checks': [], 'presets': {}}

    def wind(**operation):
        return c.call('wind', operation=operation)

    try:
        c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                 'clientInfo': {'name': 'wind-tools', 'version': '1'}})
        c.request('notifications/initialized', notification=True)
        c.call('load_scene', path='examples/wind-leaves.scene.json')
        bodies = len(wind(op='inspect')['document']['bodies'])
        for preset in ('calm', 'breeze', 'gale', 'storm', 'whirlwind'):
            r = wind(op='preset', preset=preset, heading_degrees=30.)
            v = wind(op='sample', positions=[[0., 1., 0.], [10., 1., 0.]], time_seconds=1.)
            report['presets'][preset] = {
                'terms_per_sample': r['gpu_grid']['shape']['field_terms_per_sample'],
                'grid_active': r['gpu_grid']['active'],
                'velocity_mps': v['velocity_mps'],
            }
            assert len(r['document']['bodies']) == bodies
            assert r['gpu_grid']['active'] == (preset != 'calm')
        report['checks'].append('every preset admits, keeps the free bodies and drives the GPU grid')
        mean = report['presets']['breeze']['velocity_mps'][0]
        assert mean[0] > 0 and mean[2] > 0, mean

        field = wind(op='inspect')['document']['field']
        field['mean'] = [0., 0., -5.]
        assert wind(op='set_field', field=field)['document']['field']['mean'] == [0., 0., -5.]
        bad = dict(field, mean=[500., 0., 0.])
        c.call('wind', operation={'op': 'set_field', 'field': bad}, expected_error=True)
        assert wind(op='inspect')['document']['field']['mean'] == [0., 0., -5.]
        report['checks'].append('set_field edits only the field; an invalid field changes nothing')

        wind(op='preset', preset='breeze')
        c.call('set_debug_view', wind=True)
        frame = c.call('capture', path='artifacts/wind/tools/arrows.png', width=1280, height=800)
        report['route_guides_with_arrows'] = frame.get('route_guide_count')
        c.call('set_debug_view', wind=False)
        assert c.call('inspect')['debug_view']['wind'] is False
        report['checks'].append('wind arrows toggle through set_debug_view')

        wind(op='open', open=True)
        c.call('capture_editor', path='artifacts/wind/tools/panel.png', width=1440, height=900)
        report['checks'].append('editor wind panel renders')
    finally:
        c.close()
    (OUT / 'verification.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
