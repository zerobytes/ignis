#!/usr/bin/env python3
"""Live show of the link and program demos in a native window, driven over MCP.

Usage:
    python3 scripts/show_demo.py links      # the six link cases (links-arsenal)
    python3 scripts/show_demo.py programs   # the program arsenal (programs-arsenal)
    python3 scripts/show_demo.py ice        # the influence ice cubes (influence-ice-cube)

Options: --binary PATH (default target/debug/ignis), --pace SECONDS (scale of the
pauses, default 1), --check (no window: step the clock instead of waiting and
print the receipts, for a quick check from a terminal).

Each case reloads its scene, places the camera and triggers the same commands
an MCP client would; receipts and events are printed as they arrive.
"""
import argparse
import json
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify_lab import ROOT, Client  # noqa: E402

TICK_RATE = 60


class Show:
    def __init__(self, binary, window, pace):
        self.window, self.pace = window, pace
        log = ROOT / "artifacts/show-demo.log"
        log.parent.mkdir(exist_ok=True)
        self.client = Client(binary, window=window, log_path=log, detached=window)
        self.client.request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                           "clientInfo": {"name": "show-demo", "version": "1"}})
        self.client.request("notifications/initialized", notification=True)
        self.cursor = {"receipts": 0, "mechanics": 0, "programs": 0}

    def call(self, op, **arguments):
        reply = self.client.request("tools/call", {"name": "engine_command",
                                                   "arguments": {"command": {"op": op, **arguments}}})
        result = reply.get("result", reply)
        if result.get("isError") or "error" in reply:
            print("  ERRO", op, json.dumps(reply)[:400], flush=True)
            return None
        return json.loads(result["content"][0]["text"])

    def act(self, *actions):
        return self.call("mechanics", operation={"op": "act", "actions": list(actions)})

    def program(self, **operation):
        return self.call("programs", operation=operation)

    def wait(self, seconds):
        """Real time in the window; simulated ticks without it."""
        if self.window:
            time.sleep(seconds * self.pace)
        else:
            self.call("step", ticks=max(1, round(seconds * TICK_RATE)))
        self.report()

    def scene(self, path, title, camera=None, target=None):
        print(f"== {title}", flush=True)
        self.call("pause")
        self.call("load_scene", path=path)
        self.cursor = {"receipts": 0, "mechanics": 0, "programs": 0}
        if self.window:
            if camera:
                self.call("set_camera", camera={"position": camera, "target": target, "fov_degrees": 55})
            self.call("play")
            time.sleep(2 * self.pace)

    def report(self):
        r = self.call("influence", operation={"op": "receipts", "after": self.cursor["receipts"]})
        if r:
            for x in r["receipts"]:
                parts = ", ".join(f"{'+'.join(c['natures'])} {c['applied']}" for c in x["components"])
                print(f"  recibo t{x.get('tick')} {x['target']} <- {x.get('causer') or x.get('cause')}: {parts}", flush=True)
            self.cursor["receipts"] = r["last"]
        p = self.program(op="events", after=self.cursor["programs"])
        if p:
            for e in p["events"]:
                if e["kind"] in ("started", "rejected", "finished", "cancelled"):
                    reason = f" ({e['reason']})" if e.get("reason") else ""
                    print(f"  programa t{e['tick']} {e['program']} {e['kind']}{reason}", flush=True)
            self.cursor["programs"] = p["last"]

    def close(self):
        self.client.process.kill()


def links(show):
    scene = "examples/links-arsenal.scene.json"
    show.scene(scene, "1. nunchaku: o guerreiro gira a corrente sem se acertar", [3.5, 2.2, -1.5], [0.2, 0.8, 0.7])
    show.act({"action": "grab", "holder": "guerreiro", "socket": "mao", "target": "nunchaku.bastao1", "template": "pegada"})
    show.wait(1.5)
    show.act({"action": "impulse", "body": "nunchaku.bastao2", "impulse": [0, -0.3, 4.5]})
    show.wait(3)
    show.act({"action": "drop", "holder": "guerreiro"})
    show.wait(2)

    show.scene(scene, "2. cadeira na haste: o lutador acerta o orc", [11.5, 2.2, -1.5], [8.2, 0.8, 0.7])
    show.act({"action": "grab", "holder": "lutador", "socket": "mao", "target": "cadeira", "template": "haste", "reach": 2})
    show.wait(1.5)
    show.act({"action": "impulse", "body": "cadeira", "impulse": [0, 0.2, 2.5]})
    show.wait(3)
    show.act({"action": "drop", "holder": "lutador"})
    show.wait(2)

    show.scene(scene, "3. kusarigama no orc", [-13, 4, 2.3], [-8, 0.8, 2.3])
    show.program(op="activate", actor="ninja", program="kusarigama", target="orc_kusarigama")
    show.wait(5)

    show.scene(scene, "4. kusarigama no pilar: a lâmina crava e a corrente fica", [-11, 5, 7], [-12, 0.8, 0])
    show.program(op="activate", actor="ninja", program="kusarigama", direction=[-1, 0.08, 0])
    show.wait(5)

    show.scene(scene, "5. vara de pesca: arremesso e recolhimento", [5, 2.8, -5.5], [0.3, 0.5, -10.5])
    show.act({"action": "grab", "holder": "pescador", "socket": "mao", "target": "vara.cabo", "template": "pegada"})
    show.wait(1.5)
    show.act({"action": "impulse", "body": "vara.anzol", "impulse": [0, 0.4, -0.5]})
    show.wait(5)
    show.act({"action": "reel", "rope": "vara.linha", "speed": 3})
    show.wait(5)

    show.scene(scene, "6. anel: o soco com e sem o anel no dedo", [11, 2.5, -9.5], [8, 0.8, -7.4])
    show.program(op="activate", actor="mago", program="soco", target="orc_anel")
    show.wait(2)
    show.act({"action": "detach", "link": "anel_no_dedo"})
    show.wait(1.5)
    show.program(op="activate", actor="mago", program="soco", target="orc_anel")
    show.wait(2)


def programs(show):
    scene = "examples/programs-arsenal.scene.json"
    show.scene(scene, "1. bola de fogo no orc1 (explosão e queimadura)", [-3, 4, 2], [2.5, 0.9, 10])
    show.program(op="activate", actor="mago", program="bola_de_fogo", target="orc1")
    show.wait(5)

    show.scene(scene, "2. granada: segurar e soltar em direção ao orc3", [-2, 5, 6], [-6, 0.9, 0])
    show.program(op="activate", actor="mago", program="granada", direction=[-1, 0, 0])
    show.wait(0.7)
    show.program(op="release", actor="mago", program="granada")
    show.wait(4)

    show.scene(scene, "3. cura em cadeia nos aliados", [-2, 4, 3], [-5, 0.9, -4])
    show.program(op="activate", actor="mago", program="cura_em_cadeia", target="aliado1")
    show.wait(2)

    show.scene(scene, "4. roubo de vida no orc4", [2, 3, 3], [2, 0.9, -1])
    show.program(op="activate", actor="mago", program="roubo_de_vida", target="orc4")
    show.wait(2)

    show.scene(scene, "5. anzol no lago e recolhimento", [0, 4, 3], [6, 0, -9])
    show.program(op="activate", actor="mago", program="anzol", direction=[0.6, 0, -0.8])
    show.wait(3)
    show.program(op="activate", actor="mago", program="anzol")
    show.wait(4)

    show.scene(scene, "6. fuzil 7,62 contra o alvo a 300 m", [1.5, 1.6, -2], [0, 0.9, 20])
    show.program(op="activate", actor="mago", program="fuzil_762", direction=[0, 0, 1])
    show.wait(1)


def ice(show):
    show.scene("examples/influence-ice-cube.scene.json", "cubos de gelo: humano, homem das neves e cavaleiro",
               [4, 3, -9], [4, 0.9, 0])
    show.act(*[{"action": "throw", "id": f"cubo{i}", "template": "cubo_gelo",
                "origin": {"kind": "entity", "id": "arremessador", "offset": [x, 0.7, 1]},
                "direction": [0, 0, 1], "speed": 10, "ignore_entity": "arremessador"}
               for i, x in enumerate((-4, 0, 4))])
    show.wait(2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("demo", choices=["links", "programs", "ice"])
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/ignis")
    parser.add_argument("--pace", type=float, default=1.0)
    parser.add_argument("--check", action="store_true", help="no window; step the clock instead")
    args = parser.parse_args()
    show = Show(args.binary.resolve(), not args.check, args.pace)
    try:
        {"links": links, "programs": programs, "ice": ice}[args.demo](show)
        print("fim", flush=True)
        if not args.check:
            time.sleep(3 * args.pace)
    finally:
        show.close()
