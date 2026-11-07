"""Import the exported snapshot additively into an open UE 5.8 project.
Run via Tools > Execute Python Script. Imports into /Game/IgnisTreeComparison.
Does not edit maps, enable Nanite, generate collisions or overwrite other content.
"""
import json
from pathlib import Path
import unreal as u

ROOT = Path(__file__).resolve().parent
DEST = "/Game/IgnisTreeComparison"
ED = u.MaterialEditingLibrary
DATA = json.loads((ROOT / "export.json").read_text())
SAMPLING = (ROOT / "sampling.ush").read_text()


def expr(mat, cls, **properties):
    e = ED.create_material_expression(mat, cls)
    for key, value in properties.items():
        e.set_editor_property(key, value)
    return e


def wire(source, output, target, input_name):
    if not ED.connect_material_expressions(source, output, target, input_name):
        raise RuntimeError(f"Cannot connect {output} to {input_name}")


def constant(mat, value):
    return expr(mat, u.MaterialExpressionConstant, r=value)


def mask(mat, source, output, channels):
    e = expr(mat, u.MaterialExpressionComponentMask,
             r="r" in channels, g="g" in channels, b="b" in channels, a="a" in channels)
    wire(source, output, e, "")
    return e


def attach(mat, source, output, prop):
    if not ED.connect_material_property(source, output, prop):
        raise RuntimeError(f"Cannot attach material property {prop}")


def task(filename, folder):
    t = u.AssetImportTask()
    t.set_editor_property("filename", str(ROOT / filename))
    t.set_editor_property("destination_path", folder)
    t.set_editor_property("automated", True)
    t.set_editor_property("save", True)
    t.set_editor_property("replace_existing", False)
    return t


def custom_input(name):
    value = u.CustomInput()
    value.set_editor_property("input_name", name)
    return value


def custom_output(name):
    value = u.CustomOutput()
    value.set_editor_property("output_name", name)
    value.set_editor_property("output_type", u.CustomMaterialOutputType.CMOT_FLOAT4)
    return value


def make_material(part, textures, resume=False):
    identifier = part["id"]
    mat = u.load_asset(DEST + "/Materials/M_" + identifier) if resume else None
    if mat:
        if not isinstance(mat, u.Material):
            raise RuntimeError("Material destination has an unexpected asset type")
        ED.delete_all_material_expressions(mat)
    else:
        mat = u.AssetToolsHelpers.get_asset_tools().create_asset(
            "M_" + identifier, DEST + "/Materials", u.Material, u.MaterialFactoryNew())
    if not mat:
        raise RuntimeError("Material destination already exists; choose another DEST or reuse the existing import")
    mat.set_editor_property("two_sided", True)
    mat.set_editor_property("tangent_space_normal", False)
    tint = "float3(%s)" % ",".join(str(x) for x in part["tint"])
    if part["kind"] == "constant":
        c = expr(mat, u.MaterialExpressionConstant3Vector,
                 constant=u.LinearColor(*part["tint"], 1.0))
        attach(mat, c, "", u.MaterialProperty.MP_BASE_COLOR)
        reflectance = part.get("reflectance") or {"roughness": 1.0, "f0": 0.0}
        attach(mat, constant(mat, reflectance["roughness"]), "", u.MaterialProperty.MP_ROUGHNESS)
        attach(mat, constant(mat, reflectance["f0"] / 0.08), "", u.MaterialProperty.MP_SPECULAR)
    else:
        inputs = {"ColorTex": (expr(mat, u.MaterialExpressionTextureObject, texture=textures[0]), ""),
                  "ResponseTex": (expr(mat, u.MaterialExpressionTextureObject, texture=textures[1]), "")}
        vertex = expr(mat, u.MaterialExpressionVertexColor)
        inputs["Vrgb"] = (vertex, "")
        inputs["Valpha"] = (vertex, "A")
        for index in range(8 if part["kind"] == "anatomical" else 3):
            inputs[f"UV{index}"] = (expr(mat, u.MaterialExpressionTextureCoordinate,
                                         coordinate_index=index), "")
        anti = part["anti_tiling"]
        params = ("true" if anti else "false", str(anti["seed"]) + "u" if anti else "0u",
                  str(anti["blend_power"]) if anti else "4.0",
                  "true" if anti and anti["rotate"] else "false")
        def sample(uv):
            return f"sampling.fetch(ColorTex,ColorTexSampler,ResponseTex,ResponseTexSampler,{uv},{','.join(params)})"
        body = "IgnisSample result; result.color=0;result.response=0;\n"
        if part["kind"] == "anatomical":
            body += "float weights[6]={UV6.x,UV6.y,UV7.x,UV7.y,Vrgb.r,Vrgb.g};\nfloat total=0;\n"
            for i in range(6):
                body += f"{{IgnisSample s={sample('UV'+str(i))};float w=max(0.0,weights[{i}]);result.color+=s.color*w;result.response+=s.response*w;total+=w;}}\n"
            body += "result.color/=max(total,1e-20);result.response/=max(total,1e-20);\n"
            e = part["evolution"]
            young = "float3(%s)" % ",".join(str(x) for x in e["young_color"])
            mature = "float3(%s)" % ",".join(str(x) for x in e["mature_color"])
            body += f"result.color.rgb*=lerp({young},{mature},Vrgb.b)*(1.0-0.35*{e['wetness']});\n"
            body += "result.response.a=saturate(0.5+(result.response.a-0.5)*Valpha*4.0);\n"
            body += f"result.response.r=clamp(result.response.r-{e['mature_roughness']}+lerp({e['young_roughness']},{e['mature_roughness']},Vrgb.b)-0.2*{e['wetness']},0.2,1.0);\n"
        else:
            tx, ty = part["tile_size"]
            body += "float3 p=float3(UV0.xy,UV1.x);float3 n=float3(UV1.y,UV2.xy);float3 restFace=cross(ddx(p),ddy(p));if(dot(restFace,restFace)>1e-25)n=restFace;float3 weights=pow(abs(n),4.0);weights/=max((weights.x+weights.y+weights.z),1e-20);\n"
            for i, uv in enumerate((f"p.yz/float2({tx},{ty})", f"p.xz/float2({tx},{ty})", f"p.xy/float2({tx},{ty})")):
                body += f"{{IgnisSample s={sample(uv)};result.color+=s.color*weights[{i}];result.response+=s.response*weights[{i}];}}\n"
            body += f"result.color.rgb*=1.0-{part['edge_darkening']}*(1.0-Valpha);\n"
        # Primary float4: color + normalized height. Additional output preserves roughness/metal/AO.
        body += f"Response=result.response;return float4(result.color.rgb*{tint},result.response.a);"
        shader = expr(mat, u.MaterialExpressionCustom, code=SAMPLING + body,
                      output_type=u.CustomMaterialOutputType.CMOT_FLOAT4,
                      inputs=[custom_input(name) for name in inputs],
                      additional_outputs=[custom_output("Response")])
        for name, (node, output) in inputs.items():
            wire(node, output, shader, name)
        attach(mat, mask(mat, shader, "", "rgb"), "", u.MaterialProperty.MP_BASE_COLOR)
        for channel, prop in (("r", u.MaterialProperty.MP_ROUGHNESS),
                              ("g", u.MaterialProperty.MP_METALLIC),
                              ("b", u.MaterialProperty.MP_AMBIENT_OCCLUSION)):
            attach(mat, mask(mat, shader, "Response", channel), "", prop)
        # Surface-gradient bump in world centimetres. Geometry and silhouettes are unchanged.
        bump = expr(mat, u.MaterialExpressionCustom,
                    code=f"float3 dx=ddx(P),dy=ddy(P);float3 r1=cross(dy,N),r2=cross(N,dx);float det=dot(dx,r1);float h=(H-0.5)*{part['height_m'] * 100.0};return normalize(abs(det)*N-sign(det)*(ddx(h)*r1+ddy(h)*r2));",
                    output_type=u.CustomMaterialOutputType.CMOT_FLOAT3,
                    inputs=[custom_input(n) for n in ("P", "N", "H")])
        wire(expr(mat, u.MaterialExpressionWorldPosition), "", bump, "P")
        wire(expr(mat, u.MaterialExpressionVertexNormalWS), "", bump, "N")
        wire(mask(mat, shader, "", "a"), "", bump, "H")
        attach(mat, bump, "", u.MaterialProperty.MP_NORMAL)
    ED.layout_material_expressions(mat)
    ED.recompile_material(mat)
    u.EditorAssetLibrary.save_loaded_asset(mat)
    return mat


def run(resume=False):
    if u.EditorAssetLibrary.does_directory_exist(DEST) and not resume:
        raise RuntimeError(f"{DEST} already exists. Import stops to preserve it; change DEST for an independent comparison.")
    existing = [u.load_asset(DEST + "/Meshes/" + p["id"]) for p in DATA["parts"]]
    if any(existing) and not all(isinstance(m, u.StaticMesh) for m in existing):
        raise RuntimeError("Partial geometry import requires inspection before resuming")
    if not all(existing):
        # Configure Interchange before the large import; avoid its default Nanite build.
        pipeline = u.InterchangeGenericAssetsPipeline()
        mesh_pipeline = pipeline.get_editor_property("mesh_pipeline")
        mesh_pipeline.set_editor_property("build_nanite", False)
        mesh_pipeline.set_editor_property("generate_lightmap_u_vs", False)
        mesh_pipeline.set_editor_property("collision", False)
        common = pipeline.get_editor_property("common_meshes_properties")
        common.set_editor_property("recompute_normals", False)
        common.set_editor_property("use_full_precision_u_vs", True)
        common.set_editor_property("remove_degenerates", False)
        params = u.ImportAssetParameters()
        params.set_editor_property("is_automated", True)
        params.set_editor_property("replace_existing", False)
        params.set_editor_property("override_pipelines", [u.SoftObjectPath(pipeline.get_path_name())])
        manager = u.InterchangeManager.get_interchange_manager_scripted()
        result = manager.import_asset(DEST + "/Meshes", manager.create_source_data(str(ROOT / "ancestral-tree.glb")), params)
        if not result or isinstance(result, tuple) and not result[0]:
            raise RuntimeError("Interchange geometry import failed")
    for part in DATA["parts"]:
        mesh = u.load_asset(DEST + "/Meshes/" + part["id"])
        if not isinstance(mesh, u.StaticMesh):
            raise RuntimeError("Geometry import did not create the expected mesh")
        u.EditorAssetLibrary.save_loaded_asset(mesh)
    imports = []
    for part in DATA["parts"]:
        if part["kind"] != "constant":
            imports += [task(part["id"] + suffix + ".png", DEST + "/Textures")
                        for suffix in ("_color", "_response")
                        if not u.EditorAssetLibrary.does_asset_exist(DEST + "/Textures/" + part["id"] + suffix)]
    u.AssetToolsHelpers.get_asset_tools().import_asset_tasks(imports)
    assets = [u.load_asset(path) for path in u.EditorAssetLibrary.list_assets(DEST, recursive=True)]
    meshes = [a for a in assets if isinstance(a, u.StaticMesh)]
    if len(meshes) != len(DATA["parts"]):
        raise RuntimeError(f"Expected {len(DATA['parts'])} separate meshes; got {len(meshes)}. Review Interchange import settings.")
    for part in DATA["parts"]:
        matches = [m for m in meshes if m.get_name() == part["id"]]
        if len(matches) != 1:
            raise RuntimeError("Cannot identify mesh " + part["id"] + "; refusing to guess")
        mesh = matches[0]
        textures = []
        if part["kind"] != "constant":
            for suffix, srgb in (("_color", True), ("_response", False)):
                texture = u.load_asset(DEST + "/Textures/" + part["id"] + suffix)
                if not isinstance(texture, u.Texture2D):
                    raise RuntimeError("Texture import failed")
                texture.set_editor_property("srgb", srgb)
                texture.set_editor_property("compression_settings", u.TextureCompressionSettings.TC_DEFAULT if srgb else u.TextureCompressionSettings.TC_VECTOR_DISPLACEMENTMAP)
                texture.set_editor_property("address_x", u.TextureAddress.TA_WRAP)
                texture.set_editor_property("address_y", u.TextureAddress.TA_WRAP)
                u.EditorAssetLibrary.save_loaded_asset(texture)
                textures.append(texture)
        material = make_material(part, textures, resume=resume)
        # No simplification, generated collision, lightmap atlas, recomputed normals or Nanite.
        subsystem = u.get_editor_subsystem(u.StaticMeshEditorSubsystem)
        if subsystem:  # Editor subsystems are absent in Python commandlets.
            settings = subsystem.get_lod_build_settings(mesh, 0)
            desired = {"use_full_precision_u_vs": True, "generate_lightmap_u_vs": False,
                       "recompute_normals": False}
            if any(settings.get_editor_property(k) != v for k, v in desired.items()):
                for key, value in desired.items():
                    settings.set_editor_property(key, value)
                subsystem.set_lod_build_settings(mesh, 0, settings)
            nanite = subsystem.get_nanite_settings(mesh)
            if nanite.get_editor_property("enabled"):
                nanite.set_editor_property("enabled", False)
                subsystem.set_nanite_settings(mesh, nanite, True)
        mesh.set_material(0, material)
        u.EditorAssetLibrary.save_loaded_asset(mesh)
    u.log("Ignis full botanical snapshot imported. No map modified. Add the three meshes at one shared origin, scale 1.")


if __name__ == "__main__":
    run()
