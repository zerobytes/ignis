"""Open the isolated Unreal tree scene, reusing the installed engine and project."""
import argparse
import json
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--editor", action="store_true")
parser.add_argument("--fixed-camera", action="store_true", help="Keep the presentation camera instead of native free flight")
parser.add_argument("--width", type=int, default=1600)
parser.add_argument("--height", type=int, default=900)
parser.add_argument("--project", type=Path, default=Path("/Volumes/Zero/EpicGames/Unreal Projects/IgnisTreePreview/IgnisTreePreview.uproject"))
parser.add_argument("--engine", type=Path, default=Path("/Volumes/Zero/EpicGames/Downloads/UE_5.8/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor"))
args = parser.parse_args()
if not args.project.is_file() or not args.engine.is_file():
    raise SystemExit("Prepare the preview project and choose an installed Unreal executable first")
if args.width < 320 or args.height < 240:
    raise SystemExit("Viewport is too small for inspection")
root = Path(__file__).resolve().parent.parent / "artifacts/unreal-tree"
root.mkdir(parents=True, exist_ok=True)
console = "Slate.bAllowNotifications 0,stat fps,stat unit"
if not args.editor and not args.fixed_camera:
    console += ",ToggleDebugCamera"
command = [str(args.engine), str(args.project), "/Game/IgnisTreeComparison/Maps/TreePreview",
           "-windowed", f"-ResX={args.width}", f"-ResY={args.height}", "-NoVSync", "-NoSound",
           "-NoSplash", "-Silent",
           "-ExecCmds=" + console,
           "-abslog=" + str(root / "unreal-game.log")]
if not args.editor:
    command.append("-game")
with (root / "unreal-launch.log").open("w") as log:
    process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
(root / "launch.json").write_text(json.dumps({"pid": process.pid, "command": command,
    "project": str(args.project), "requested_render_resolution": [args.width, args.height],
    "editor": args.editor, "free_camera": not args.editor and not args.fixed_camera}, indent=2))
print(f"Opened IgnisTreePreview, PID {process.pid}")
