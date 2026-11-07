"""Create a blank, independent UE project for viewing the exported Ignis tree."""
import argparse
import json
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
args = parser.parse_args()
root = args.directory.resolve()
if root.exists() and any(root.iterdir()):
    raise SystemExit("Destination is not empty; no existing project will be overwritten")
root.mkdir(parents=True, exist_ok=True)
(root / "Config").mkdir()
project = {
    "FileVersion": 3,
    "EngineAssociation": "5.8",
    "Category": "Rendering",
    "Description": "Isolated Ignis full tree appearance and runtime comparison",
    "DisableEnginePluginsByDefault": True,
    "Plugins": [{"Name": n, "Enabled": True} for n in (
        "PythonScriptPlugin", "EditorScriptingUtilities", "InterchangeEditor")],
}
(root / "IgnisTreePreview.uproject").write_text(json.dumps(project, indent=2))
(root / "Config/DefaultEngine.ini").write_text("""[/Script/EngineSettings.GameMapsSettings]
EditorStartupMap=/Game/IgnisTreeComparison/Maps/TreePreview
GameDefaultMap=/Game/IgnisTreeComparison/Maps/TreePreview

[/Script/Engine.RendererSettings]
r.GenerateMeshDistanceFields=True
r.DynamicGlobalIlluminationMethod=1
r.ReflectionMethod=1
r.Shadow.Virtual.Enable=1
r.DefaultFeature.AutoExposure=False
r.AntiAliasingMethod=4

[/Script/Engine.Engine]
bSmoothFrameRate=False

[SystemSettings]
r.VSync=0
t.MaxFPS=0
r.ScreenPercentage=100
r.EyeAdaptation.CachedLightingPreExposure=14
""")
(root / "Config/DefaultGame.ini").write_text("""[/Script/EngineSettings.GeneralProjectSettings]
ProjectName=Ignis Tree Preview
Description=One full static tree imported from Ignis.
""")
(root / ".gitignore").write_text("Binaries/\nDerivedDataCache/\nIntermediate/\nSaved/\n.vs/\n")
print(root / "IgnisTreePreview.uproject")
