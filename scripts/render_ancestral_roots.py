"""Offline Cycles presentation of the native Ignis tree, with unchanged mesh positions.

Run Blender headless with --factory-startup --python-exit-code 1.
Stages build/preview/final replace the same current scene and output paths.
The source remains the native botanical recipe, not this render scene.
"""
import argparse
import json
import math
import sys
import time
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts/ancestral-roots'


def aim(obj, target):
    obj.rotation_euler = (Vector(target) - obj.location).to_track_quat('-Z', 'Y').to_euler()


def render_device(scene):
    # Factory-startup preferences are process-local, not stored in the .blend.
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'METAL'
    prefs.get_devices()
    devices = []
    for device in prefs.devices:
        device.use = device.type == 'METAL'
        devices.append(dict(name=device.name, type=device.type, enabled=device.use))
    if not any(device['enabled'] for device in devices):
        raise RuntimeError('Metal GPU unavailable for the requested offline render')
    scene.cycles.device = 'GPU'
    print('Render devices:', json.dumps(devices), flush=True)
    return devices


def atmosphere(scene):
    bpy.context.view_layer.use_pass_mist = True
    scene.world.mist_settings.start = 160
    scene.world.mist_settings.depth = 240
    scene.world.mist_settings.falloff = 'LINEAR'
    tree = bpy.data.node_groups.get('Distant aerial perspective')
    if tree is None:
        tree = bpy.data.node_groups.new('Distant aerial perspective', 'CompositorNodeTree')
        tree.interface.new_socket(name='Image', in_out='OUTPUT', socket_type='NodeSocketColor')
    tree.nodes.clear()
    scene.compositing_node_group = tree
    layers = tree.nodes.new('CompositorNodeRLayers')
    mix = tree.nodes.new('ShaderNodeMix')
    mix.data_type = 'RGBA'
    mix.blend_type = 'MIX'
    mix.inputs[7].default_value = (.14, .18, .22, 1)
    tree.links.new(layers.outputs['Mist'], mix.inputs[0])
    tree.links.new(layers.outputs['Image'], mix.inputs[6])
    output = tree.nodes.new('NodeGroupOutput')
    tree.links.new(mix.outputs[2], output.inputs['Image'])


def material(name):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    tree = mat.node_tree
    tree.nodes.clear()
    output = tree.nodes.new('ShaderNodeOutputMaterial')
    return mat, tree, output


def bark_material():
    cfg = json.loads((OUT / 'bark.json').read_text())
    resolution = cfg['resolution']
    pixels = np.fromfile(OUT / 'bark.rgba32f', dtype='<f4')
    image = bpy.data.images.new('Native Ignis bark field', width=resolution, height=resolution, alpha=True, float_buffer=True)
    image.colorspace_settings.name = 'Non-Color'
    image.alpha_mode = 'CHANNEL_PACKED'
    image.pixels.foreach_set(pixels)
    image.pack()
    mat, tree, output = material('Native bark field · anatomical render bridge')
    n, links = tree.nodes, tree.links
    pbr_image = None
    if cfg.get('pbr_map'):
        pbr_image = bpy.data.images.new('Native roughness occlusion metalness', width=resolution, height=resolution, alpha=True, float_buffer=True)
        pbr_image.colorspace_settings.name = 'Non-Color'
        pbr_image.alpha_mode = 'CHANNEL_PACKED'
        pbr_image.pixels.foreach_set(np.fromfile(OUT / cfg['pbr_map'], dtype='<f4'))
        pbr_image.pack()
    colors, heights, roughness = [], [], []
    for index in range(6):
        attr = n.new('ShaderNodeAttribute')
        attr.attribute_name = f'AnatomicalChart{index}'
        uv = n.new('ShaderNodeSeparateXYZ')
        links.new(attr.outputs['Vector'], uv.inputs[0])
        tex = n.new('ShaderNodeTexImage')
        tex.image = image
        tex.extension = 'REPEAT'
        tex.interpolation = 'Linear'
        links.new(attr.outputs['Vector'], tex.inputs['Vector'])
        weighted = n.new('ShaderNodeVectorMath')
        weighted.operation = 'SCALE'
        links.new(tex.outputs['Color'], weighted.inputs[0])
        links.new(uv.outputs['Z'], weighted.inputs['Scale'])
        colors.append(weighted.outputs[0])
        height = n.new('ShaderNodeMath')
        height.operation = 'MULTIPLY'
        links.new(tex.outputs['Alpha'], height.inputs[0])
        links.new(uv.outputs['Z'], height.inputs[1])
        heights.append(height.outputs[0])
        if pbr_image is not None:
            pbr = n.new('ShaderNodeTexImage')
            pbr.image = pbr_image
            pbr.extension = 'REPEAT'
            links.new(attr.outputs['Vector'], pbr.inputs['Vector'])
            channels = n.new('ShaderNodeSeparateColor')
            links.new(pbr.outputs['Color'], channels.inputs[0])
            weighted_roughness = n.new('ShaderNodeMath')
            weighted_roughness.operation = 'MULTIPLY'
            links.new(channels.outputs[0], weighted_roughness.inputs[0])
            links.new(uv.outputs['Z'], weighted_roughness.inputs[1])
            roughness.append(weighted_roughness.outputs[0])
    def add(sockets, vector=False):
        result = sockets[0]
        for value in sockets[1:]:
            node = n.new('ShaderNodeVectorMath' if vector else 'ShaderNodeMath')
            node.operation = 'ADD'
            links.new(result, node.inputs[0])
            links.new(value, node.inputs[1])
            result = node.outputs[0]
        return result
    color_socket = add(colors, True)
    height_socket = add(heights)
    roughness_socket = add(roughness) if roughness else None
    moss = cfg.get('moss')
    bump_distance = cfg['height_m'] * 1.09
    if moss and moss['coverage'] > 0:
        attr = n.new('ShaderNodeAttribute'); attr.attribute_name = 'NativeMossField'
        components = n.new('ShaderNodeSeparateXYZ'); links.new(attr.outputs['Vector'], components.inputs[0])
        mask, variation, micro = components.outputs['X'], components.outputs['Y'], components.outputs['Z']
        def math_node(operation, a, b):
            node = n.new('ShaderNodeMath'); node.operation = operation
            for index, value in enumerate([a, b]):
                if isinstance(value, (float, int)): node.inputs[index].default_value = value
                else: links.new(value, node.inputs[index])
            return node.outputs[0]
        pigment = n.new('ShaderNodeMixRGB'); pigment.blend_type = 'MIX'
        links.new(variation, pigment.inputs[0]); pigment.inputs[1].default_value = (*moss['dark'], 1); pigment.inputs[2].default_value = (*moss['light'], 1)
        coat = n.new('ShaderNodeMixRGB'); coat.blend_type = 'MIX'
        links.new(mask, coat.inputs[0]); links.new(color_socket, coat.inputs[1]); links.new(pigment.outputs[0], coat.inputs[2]); color_socket = coat.outputs[0]
        inverse = math_node('SUBTRACT', 1., mask)
        carrier = max(cfg['height_m'], 1e-12)
        bark = math_node('MULTIPLY', math_node('SUBTRACT', height_socket, .5), cfg['bark_height_m'] * 1.09 / carrier)
        fine = math_node('MULTIPLY', math_node('SUBTRACT', micro, .5), moss['micro_height_m'] / carrier)
        height_socket = math_node('ADD', .5, math_node('ADD', math_node('MULTIPLY', bark, inverse), math_node('MULTIPLY', fine, mask)))
        base_rough = roughness_socket if roughness_socket is not None else cfg['roughness']
        roughness_socket = math_node('ADD', math_node('MULTIPLY', base_rough, inverse), math_node('MULTIPLY', moss['roughness'], mask))
        bump_distance = cfg['height_m']
    principled = n.new('ShaderNodeBsdfPrincipled')
    tint = n.new('ShaderNodeVectorMath'); tint.operation = 'MULTIPLY'
    links.new(color_socket, tint.inputs[0])
    source = json.loads((OUT/'current.ignis-botany').read_text()); tint.inputs[1].default_value = source['settings']['bark_color']
    links.new(tint.outputs[0], principled.inputs['Base Color'])
    if roughness_socket is not None: links.new(roughness_socket, principled.inputs['Roughness'])
    else: principled.inputs['Roughness'].default_value = cfg['roughness']
    principled.inputs['Specular IOR Level'].default_value = .28
    bump = n.new('ShaderNodeBump'); bump.inputs['Distance'].default_value = bump_distance; bump.inputs['Strength'].default_value = .8
    links.new(height_socket, bump.inputs['Height']); links.new(bump.outputs['Normal'], principled.inputs['Normal']); links.new(principled.outputs[0], output.inputs['Surface'])
    return mat



def export_material_maps(scene):
    """Export the native fixed field; no new texture synthesis in Blender."""
    source = json.loads((OUT / 'current.ignis-botany').read_text())
    cfg = json.loads((OUT / 'bark.json').read_text())
    size = cfg['resolution']
    field = np.fromfile(OUT / 'bark.rgba32f', dtype='<f4').reshape(size, size, 4)
    linear = np.clip(field[:, :, :3] * source['settings']['bark_color'], 0, 1)
    srgb = np.where(linear <= .0031308, linear * 12.92, 1.055 * linear ** (1 / 2.4) - .055)
    channels = {'basecolor': srgb, 'height': np.repeat(field[:, :, 3:4], 3, axis=2)}
    if cfg.get('pbr_map'):
        pbr = np.fromfile(OUT / cfg['pbr_map'], dtype='<f4').reshape(size, size, 4)
        channels['roughness'] = np.repeat(pbr[:, :, 0:1], 3, axis=2)
        channels['occlusion'] = np.repeat(pbr[:, :, 1:2], 3, axis=2)
    view = scene.view_settings
    transform, look, exposure = view.view_transform, view.look, view.exposure
    view.view_transform = 'Raw'
    view.look = 'None'
    view.exposure = 0
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_depth = '16'
    for name, rgb in channels.items():
        rgba = np.concatenate((rgb, np.ones((size, size, 1), dtype=np.float32)), axis=2)
        image = bpy.data.images.new(f'Export {name}', width=size, height=size, alpha=True, float_buffer=True)
        image.colorspace_settings.name = 'Non-Color'
        image.pixels.foreach_set(np.asarray(rgba, dtype=np.float32).ravel())
        image.save_render(str(OUT / f'{name}.png'), scene=scene)
        bpy.data.images.remove(image)
    view.view_transform = transform
    view.look = look
    view.exposure = exposure
    report = dict(resolution=size, tile_size_m=source['settings']['surface']['material']['tile_size'], height_m=cfg['height_m'], basecolor='sRGB including instance bark tint', data_maps='linear 16-bit PNG; height normalized, roughness and authored indirect occlusion', evolution='template field; surface age/growth remain in native procedural source', files=[f'{name}.png' for name in channels])
    (OUT / 'maps.json').write_text(json.dumps(report, indent=2) + '\n')


def leaves_material():
    mat, tree, output = material('Ivory leaves · thin leaf look development')
    n, links = tree.nodes, tree.links
    noise = n.new('ShaderNodeTexNoise')
    noise.inputs['Scale'].default_value = 4
    noise.inputs['Detail'].default_value = 2
    ramp = n.new('ShaderNodeValToRGB')
    ramp.color_ramp.elements[0].color = (.54, .59, .48, 1)
    ramp.color_ramp.elements[1].color = (.86, .88, .83, 1)
    links.new(noise.outputs['Fac'], ramp.inputs[0])
    p = n.new('ShaderNodeBsdfPrincipled')
    links.new(ramp.outputs[0], p.inputs['Base Color'])
    p.inputs['Roughness'].default_value = .64
    p.inputs['Specular IOR Level'].default_value = .25
    translucent = n.new('ShaderNodeBsdfTranslucent')
    links.new(ramp.outputs[0], translucent.inputs['Color'])
    mix = n.new('ShaderNodeMixShader')
    mix.inputs[0].default_value = .12
    links.new(p.outputs[0], mix.inputs[1])
    links.new(translucent.outputs[0], mix.inputs[2])
    links.new(mix.outputs[0], output.inputs['Surface'])
    return mat


def earth_material():
    mat, tree, output = material('Moss and forest earth · presentation ground')
    n, links = tree.nodes, tree.links
    coord = n.new('ShaderNodeTexCoord')
    noise = n.new('ShaderNodeTexNoise')
    links.new(coord.outputs['Object'], noise.inputs['Vector'])
    noise.inputs['Scale'].default_value = .45
    noise.inputs['Detail'].default_value = 4
    ramp = n.new('ShaderNodeValToRGB')
    ramp.color_ramp.elements[0].position = .27
    ramp.color_ramp.elements[0].color = (.026, .018, .009, 1)
    ramp.color_ramp.elements[1].position = .66
    ramp.color_ramp.elements[1].color = (.085, .13, .032, 1)
    links.new(noise.outputs['Fac'], ramp.inputs[0])
    fine = n.new('ShaderNodeTexNoise')
    links.new(coord.outputs['Object'], fine.inputs['Vector'])
    fine.inputs['Scale'].default_value = 38
    fine.inputs['Detail'].default_value = 3
    bump = n.new('ShaderNodeBump')
    bump.inputs['Distance'].default_value = .025
    bump.inputs['Strength'].default_value = .5
    links.new(fine.outputs['Fac'], bump.inputs['Height'])
    p = n.new('ShaderNodeBsdfPrincipled')
    links.new(ramp.outputs[0], p.inputs['Base Color'])
    links.new(bump.outputs['Normal'], p.inputs['Normal'])
    p.inputs['Roughness'].default_value = .95
    links.new(p.outputs[0], output.inputs[0])
    return mat


def import_native():
    records = json.loads((OUT / 'bridge.json').read_text())
    objects = []
    bounds = []
    for record in records:
        part = record['part']
        points = np.fromfile(OUT / f'{part}.positions', dtype='<f4').reshape(-1, 3)
        triangles = np.fromfile(OUT / f'{part}.triangles', dtype='<u4').reshape(-1, 3)
        # Determinant-positive rotation: Ignis (x,y,z) -> Blender (x,-z,y).
        points = points[:, [0, 2, 1]].copy()
        points[:, 1] *= -1
        bounds.append([points.min(0).tolist(), points.max(0).tolist()])
        mesh = bpy.data.meshes.new(f'Native {part}')
        mesh.vertices.add(len(points))
        mesh.vertices.foreach_set('co', points.ravel())
        mesh.loops.add(triangles.size)
        mesh.loops.foreach_set('vertex_index', triangles.ravel())
        mesh.polygons.add(len(triangles))
        mesh.polygons.foreach_set('loop_start', np.arange(0, triangles.size, 3, dtype=np.int32))
        mesh.polygons.foreach_set('loop_total', np.full(len(triangles), 3, dtype=np.int32))
        mesh.polygons.foreach_set('use_smooth', np.ones(len(triangles), dtype=np.bool_))
        mesh.update()
        if part == 'wood':
            data = np.memmap(OUT / 'wood.charts', dtype='<f4', mode='r', shape=(triangles.size, 6, 3))
            for index in range(6):
                attr = mesh.attributes.new(f'AnatomicalChart{index}', 'FLOAT_VECTOR', 'CORNER')
                attr.data.foreach_set('vector', np.asarray(data[:, index, :]).ravel())
            if (OUT / 'wood.moss').exists():
                moss_field = np.fromfile(OUT / 'wood.moss', dtype='<f4')
                attr = mesh.attributes.new('NativeMossField', 'FLOAT_VECTOR', 'POINT')
                attr.data.foreach_set('vector', moss_field)
            mesh.materials.append(bark_material())
        else:
            mesh.materials.append(leaves_material())
        obj = bpy.data.objects.new(f'Ignis · {part}', mesh)
        bpy.context.collection.objects.link(obj)
        obj.pass_index = 1
        objects.append(obj)
        print('Imported', record, flush=True)
    return objects, bounds


def build():
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj, do_unlink=True)
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'METAL'
    prefs.get_devices()
    for device in prefs.devices:
        device.use = device.type == 'METAL'
    scene.cycles.device = 'GPU'
    scene.cycles.use_denoising = True
    scene.cycles.denoising_input_passes = 'RGB_ALBEDO_NORMAL'
    scene.cycles.max_bounces = 8
    scene.cycles.diffuse_bounces = 4
    scene.cycles.glossy_bounces = 4
    scene.cycles.transmission_bounces = 6
    scene.cycles.caustics_reflective = False
    scene.cycles.caustics_refractive = False
    scene.cycles.use_adaptive_sampling = True
    scene.cycles.seed = 321
    scene.render.resolution_x = 4096
    scene.render.resolution_y = 2730
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_depth = '16'
    scene.view_settings.view_transform = 'AgX'
    scene.view_settings.look = 'AgX - Medium High Contrast'
    scene.view_settings.exposure = 0.
    scene.world.use_nodes = True
    scene.world.node_tree.nodes['Background'].inputs['Color'].default_value = (.32, .43, .57, 1)
    scene.world.node_tree.nodes['Background'].inputs['Strength'].default_value = .28
    plant, bounds = import_native()
    export_material_maps(scene)
    bpy.ops.mesh.primitive_plane_add(size=2200, location=(0, 0, -.04))
    ground = bpy.context.object
    ground.name = 'Presentation ground'
    ground.data.materials.append(earth_material())
    camera_data = bpy.data.cameras.new('Whole tree camera')
    camera = bpy.data.objects.new('Whole tree camera', camera_data)
    bpy.context.collection.objects.link(camera)
    camera.location = (38, -125, 31)
    target = (0, 0, 11)
    aim(camera, target)
    camera_data.lens = 56
    camera_data.clip_end = 4000
    camera_data.dof.use_dof = False
    scene.camera = camera
    sun_data = bpy.data.lights.new('Warm afternoon sun', 'SUN')
    sun = bpy.data.objects.new('Warm afternoon sun', sun_data)
    bpy.context.collection.objects.link(sun)
    sun.location = (-45, -35, 55)
    aim(sun, (0, 0, 5))
    sun_data.energy = 2.6
    sun_data.color = (1., .87, .69)
    sun_data.angle = math.radians(2)
    # A broad patch of open sky gives the trunk readable shadow-side detail.
    data = bpy.data.lights.new('Open sky fill', 'AREA')
    fill = bpy.data.objects.new('Open sky fill', data)
    bpy.context.collection.objects.link(fill)
    fill.location = (15, -32, 28)
    aim(fill, (0, 0, 7))
    data.shape = 'DISK'
    data.size = 38
    data.energy = 20000
    data.color = (.65, .80, 1.)
    # Distant low hills establish depth without distracting from the asset.
    rng = np.random.default_rng(321)
    for index in range(7):
        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=3, radius=1, location=(-210+index*75, 330+rng.uniform(-35, 35), -9))
        hill = bpy.context.object
        hill.name = f'Background hill {index}'
        hill.scale = (rng.uniform(65, 100), rng.uniform(45, 75), rng.uniform(12, 25))
        hill.data.materials.append(ground.data.materials[0])
        for poly in hill.data.polygons:
            poly.use_smooth = True
    bpy.context.view_layer.update()
    bpy.context.preferences.filepaths.save_version = 0
    report = dict(blender=bpy.app.version_string, engine='Cycles / Metal', geometry='Unchanged native positions and triangles, rigid Y-up rotation only', material_bridge=json.loads((OUT/'bark.json').read_text()), bounds_blender=bounds, camera=list(camera.location), target=target, sun=dict(energy=sun_data.energy, angle_degrees=2, color=list(sun_data.color)), sky_fill=dict(watts=data.energy, size_m=data.size), runtime_quality_demonstrated=False)
    (OUT/'render.json').write_text(json.dumps(report, indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'current.blend'), compress=True)
    return scene


def render(scene, final=False, detail=False, output_name=None):
    devices = render_device(scene)
    atmosphere(scene)
    if not detail:
        scene.camera.location = (38, -125, 31)
        aim(scene.camera, (0, 0, 11))
        scene.camera.data.lens = 56
        bpy.data.objects['Open sky fill'].data.energy = 20000
    scene.render.resolution_percentage = 100 if final else 32
    scene.cycles.samples = 512 if final else 64
    scene.cycles.adaptive_threshold = .008 if final else .035
    if final and not detail:
        bpy.context.preferences.filepaths.save_version = 0
        bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'current.blend'), compress=True)
    start = time.monotonic()
    bpy.ops.render.render()
    image = bpy.data.images['Render Result']
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_depth = '16'
    stem = output_name or ('roots-detail' if detail else 'hero' if final else 'preview')
    image.save_render(str(OUT/f'{stem}.png'), scene=scene)
    if final:
        scene.render.image_settings.file_format = 'OPEN_EXR'
        scene.render.image_settings.color_depth = '32'
        scene.render.image_settings.exr_codec = 'ZIP'
        image.save_render(str(OUT/f'{stem}.exr'), scene=scene)
    result = dict(render=output_name or ('detail' if detail else 'final' if final else 'preview'), seconds=time.monotonic()-start, samples=scene.cycles.samples, adaptive_threshold=scene.cycles.adaptive_threshold, resolution_percentage=scene.render.resolution_percentage)
    report = json.loads((OUT/'render.json').read_text())
    report.setdefault('renders', {})[result['render']] = result
    report['devices'] = devices
    report['aerial_perspective'] = dict(method='compositor Mist pass', start_m=160, depth_m=240, volumetric_scattering=False)
    (OUT/'render.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(result), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--stage', choices=['build', 'preview', 'final', 'detail', 'bark', 'all'], default='build')
    parser.add_argument('--directory', type=Path, default=OUT)
    args = parser.parse_args(sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else [])
    OUT = args.directory.resolve()
    if args.stage in ['build', 'all']:
        scene = build()
        render(scene)
        if args.stage == 'all':
            render(scene, True)
            scene.camera.location = (20, -45, 20)
            aim(scene.camera, (0, 0, 3))
            scene.camera.data.lens = 38
            scene.render.resolution_x = 3000
            scene.render.resolution_y = 2000
            render(scene, True, True)
            scene.camera.location = (-7, -15, 8)
            aim(scene.camera, (-1, 0, 4.5))
            scene.camera.data.lens = 60
            scene.render.resolution_x = 2400
            scene.render.resolution_y = 1800
            render(scene, True, True, 'bark-close')
    else:
        bpy.ops.wm.open_mainfile(filepath=str(OUT/'current.blend'))
        scene = bpy.context.scene
        if args.stage == 'detail':
            scene.camera.location = (20, -45, 20)
            aim(scene.camera, (0, 0, 3))
            scene.camera.data.lens = 38
            scene.render.resolution_x = 3000
            scene.render.resolution_y = 2000
        if args.stage == 'bark':
            scene.camera.location = (-7, -15, 8)
            aim(scene.camera, (-1, 0, 4.5))
            scene.camera.data.lens = 60
            scene.render.resolution_x = 2400
            scene.render.resolution_y = 1800
            render(scene, True, True, 'bark-close')
        else:
            render(scene, args.stage in ['final', 'detail'], args.stage == 'detail')
