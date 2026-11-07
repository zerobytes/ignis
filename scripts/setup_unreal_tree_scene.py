"""Author the isolated full-tree viewing scene in the user's new Unreal project.
Run after import_unreal.py. Does not modify another project or an existing map.
"""
import json
from pathlib import Path
import unreal as u

ROOT = Path(__file__).resolve().parent.parent / "artifacts/unreal-tree"
DEST = "/Game/IgnisTreeComparison"
MAP = DEST + "/Maps/TreePreview"
DATA = json.loads((ROOT / "export.json").read_text())
exists = u.EditorAssetLibrary.does_asset_exist(MAP)
if exists and not globals().get("UPDATE", False):
    raise RuntimeError("TreePreview already exists; use explicit UPDATE to revise this authored scene")
levels = u.get_editor_subsystem(u.LevelEditorSubsystem)
if not (levels.load_level(MAP) if exists else levels.new_level(MAP)):
    raise RuntimeError("Cannot open the preview map")
actors = u.get_editor_subsystem(u.EditorActorSubsystem)


def spawn(cls, name, position=(0, 0, 0), rotation=None):
    position = position if isinstance(position, u.Vector) else u.Vector(*position)
    matching = [a for a in actors.get_all_level_actors() if a.get_actor_label() == name]
    if len(matching) > 1:
        raise RuntimeError("Ambiguous preview actor " + name)
    actor = matching[0] if matching else actors.spawn_actor_from_class(cls, position, rotation or u.Rotator())
    actor.set_actor_location(position, False, False)
    actor.set_actor_rotation(rotation or u.Rotator(), False)
    actor.set_actor_label(name)
    return actor


for part in DATA["parts"]:
    asset = u.load_asset(DEST + "/Meshes/" + part["id"])
    if not isinstance(asset, u.StaticMesh):
        raise RuntimeError("Imported tree part missing: " + part["id"])
    actor = spawn(u.StaticMeshActor, part["id"])
    actor.static_mesh_component.set_static_mesh(asset)
    actor.static_mesh_component.set_collision_enabled(u.CollisionEnabled.NO_COLLISION)

# A plain floor and physically lit sky keep the tree easy to inspect.
floor_mat = u.load_asset(DEST + "/Materials/M_PreviewGround")
if floor_mat:
    u.MaterialEditingLibrary.delete_all_material_expressions(floor_mat)
else:
    floor_mat = u.AssetToolsHelpers.get_asset_tools().create_asset(
        "M_PreviewGround", DEST + "/Materials", u.Material, u.MaterialFactoryNew())
color = u.MaterialEditingLibrary.create_material_expression(floor_mat, u.MaterialExpressionConstant3Vector)
color.set_editor_property("constant", u.LinearColor(0.11, 0.16, 0.075, 1))
u.MaterialEditingLibrary.connect_material_property(color, "", u.MaterialProperty.MP_BASE_COLOR)
rough = u.MaterialEditingLibrary.create_material_expression(floor_mat, u.MaterialExpressionConstant)
rough.set_editor_property("r", 0.95)
u.MaterialEditingLibrary.connect_material_property(rough, "", u.MaterialProperty.MP_ROUGHNESS)
u.MaterialEditingLibrary.recompile_material(floor_mat)
u.EditorAssetLibrary.save_loaded_asset(floor_mat)
ground = spawn(u.StaticMeshActor, "Neutral ground", (0, 0, -2))
ground.static_mesh_component.set_static_mesh(u.load_asset("/Engine/BasicShapes/Plane.Plane"))
ground.static_mesh_component.set_material(0, floor_mat)
ground.set_actor_scale3d(u.Vector(2000, 2000, 1))

sun = spawn(u.DirectionalLight, "Sun", rotation=u.Rotator(pitch=-40, yaw=145, roll=0))
sun.light_component.set_mobility(u.ComponentMobility.MOVABLE)
sun.light_component.set_editor_property("intensity", 50000.0)
sun.light_component.set_editor_property("atmosphere_sun_light", True)
spawn(u.SkyAtmosphere, "Sky atmosphere")
sky = spawn(u.SkyLight, "Sky fill")
sky.light_component.set_mobility(u.ComponentMobility.MOVABLE)
sky.light_component.set_editor_property("intensity", 1.0)
sky.light_component.set_editor_property("real_time_capture", True)
post = spawn(u.PostProcessVolume, "Fixed exposure")
post.set_editor_property("unbound", True)
settings = post.get_editor_property("settings")
settings.set_editor_property("override_auto_exposure_method", True)
settings.set_editor_property("auto_exposure_method", u.AutoExposureMethod.AEM_MANUAL)
settings.set_editor_property("override_auto_exposure_bias", True)
settings.set_editor_property("auto_exposure_bias", -14.0)
settings.set_editor_property("override_auto_exposure_apply_physical_camera_exposure", True)
settings.set_editor_property("auto_exposure_apply_physical_camera_exposure", False)
post.set_editor_property("settings", settings)

eye = u.Vector(6500, -10500, 3600)
target = u.Vector(0, 0, 1400)
rotation = u.MathLibrary.find_look_at_rotation(eye, target)
start = spawn(u.PlayerStart, "Preview start", eye, rotation)
# The fixed camera guarantees the initial runtime framing.
# The editor view is positioned here as well; the map also has a close camera.
u.EditorLevelLibrary.set_level_viewport_camera_info(eye, rotation)
full = spawn(u.CameraActor, "Full tree camera", eye, rotation)
full.camera_component.set_editor_property("field_of_view", 60.7)
full.set_editor_property("auto_activate_for_player", u.AutoReceiveInput.PLAYER0)
close_eye = u.Vector(900, 1600, 700)
close_target = u.Vector(0, 0, 400)
close = spawn(u.CameraActor, "Ignis close comparison", close_eye,
              u.MathLibrary.find_look_at_rotation(close_eye, close_target))
close.camera_component.set_editor_property("field_of_view", 60.7)
if not levels.save_current_level():
    raise RuntimeError("Cannot save preview scene")
u.EditorAssetLibrary.save_directory(DEST, only_if_is_dirty=True, recursive=True)
def vector(v):
    return [v.x, v.y, v.z]
records = []
for actor in actors.get_all_level_actors():
    origin, extent = actor.get_actor_bounds(False)
    records.append({"name": actor.get_actor_label(), "position": vector(actor.get_actor_location()),
                    "rotation": str(actor.get_actor_rotation()), "bounds_origin": vector(origin),
                    "bounds_extent": vector(extent)})
(ROOT / "unreal-scene.json").write_text(json.dumps(records, indent=2))
u.log("Created TreePreview: one full tree, three original components, neutral ground, sky and fixed exposure. Nanite remains off.")
