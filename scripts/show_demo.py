#!/usr/bin/env python3
"""Live show of the link and program demos in a native window, driven over MCP.

Usage:
    python3 scripts/show_demo.py links      # the six link cases (links-arsenal)
    python3 scripts/show_demo.py programs   # the program arsenal (programs-arsenal)
    python3 scripts/show_demo.py ice        # the influence ice cubes (influence-ice-cube)
    python3 scripts/show_demo.py sources    # sources, statuses and displacement (sources-arsenal)
    python3 scripts/show_demo.py controls   # player slots, stimuli, interruption (program-controls)
    python3 scripts/show_demo.py flight     # sweeps and guided projectiles (program-flight)
    python3 scripts/show_demo.py reactions  # passives, reactions, procs, marks, listeners (program-reactions)
    python3 scripts/show_demo.py values     # curves, random, crits, falloff, zones, armour (program-values)
    python3 scripts/show_demo.py melee      # combos, block and posture, parry, evasion (program-melee)
    python3 scripts/show_demo.py shooting   # fire rate, magazine, reload, recoil, aiming (program-shooting)
    python3 scripts/show_demo.py summons    # summons, walls and traps (program-summons)
    python3 scripts/show_demo.py fields     # fire spreading on grass, water, smoke (program-fields)
    python3 scripts/show_demo.py smoke      # smoke between a guard and the player blocks sight
    python3 scripts/show_demo.py breakable  # a crate splinters and a wall falls when their bars reach zero
    python3 scripts/show_demo.py movement   # hook, swing, glide, swim and mount (program-movement)
    python3 scripts/show_demo.py items      # inventory, equipped sword, arrows, building (program-items)
    python3 scripts/show_demo.py cues       # particles, sounds and animation labels on program events (program-cues)
    python3 scripts/show_demo.py components # registered entity components: authored, set by MCP and by programs (components)
    python3 scripts/show_demo.py aim        # aim sources: camera, arrow, lock-on, cursor, socket, memory, lead, ricochet (program-aim)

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
        self.cursor = {"receipts": 0, "mechanics": 0, "programs": 0, "stimuli": 0}

    def call(self, op, **arguments):
        reply = self.client.request("tools/call", {"name": "engine_command",
                                                   "arguments": {"command": {"op": op, **arguments}}})
        result = reply.get("result", reply)
        if result.get("isError") or "error" in reply:
            message = (result.get("structuredContent") or {}).get("message") or json.dumps(reply)[:400]
            print("  recusado:", op, message, flush=True)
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
        self.cursor = {"receipts": 0, "mechanics": 0, "programs": 0, "stimuli": 0}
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
                if e["kind"] in ("activated", "rejected", "cancelled", "equipped", "status_applied",
                                 "status_removed", "status_refused", "displaced"):
                    what = e["program"] or e.get("status") or e.get("source") or ""
                    reason = f" ({e['reason']})" if e.get("reason") else ""
                    if e["kind"] == "displaced":
                        what = f"{e['value']:.1f} m"
                    print(f"  programa t{e['tick']} {e['actor']} {e['kind']} {what}{reason}", flush=True)
            self.cursor["programs"] = p["last"]
        s = self.program(op="stimuli", after=self.cursor["stimuli"])
        if s:
            for x in s["stimuli"]:
                where = ", ".join(f"{v:.1f}" for v in x["position"])
                print(f"  estímulo t{x['tick']} {x['kind']} {x['radius']:.1f} m em ({where}) de {x['origin']}",
                      flush=True)
            self.cursor["stimuli"] = s["last"]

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


def sources(show):
    scene = "examples/sources-arsenal.scene.json"
    show.scene(scene, "1. rifle no chão: pegar concede \"atirar\" com os números da arma", [3, 3, -4], [0, 0.9, 7])
    show.program(op="activate", actor="atirador", program="atirar", direction=[0, 0, 1])
    show.act({"action": "grab", "holder": "atirador", "socket": "mao", "target": "rifle", "template": "pegada", "reach": 3})
    show.wait(1)
    show.program(op="activate", actor="atirador", program="atirar", direction=[0, 0, 1])
    show.wait(1.5)
    show.act({"action": "drop", "holder": "atirador"})
    show.wait(1)

    show.scene(scene, "2. espada × machado: o mesmo golpe, outros parâmetros", [13, 3, -3], [10, 0.9, 1])
    show.program(op="activate", actor="guerreiro", program="golpe", direction=[0, 0, 1])
    show.wait(1.5)
    show.program(op="equip", actor="guerreiro", slot="mao", source="machado")
    show.wait(0.5)
    show.program(op="activate", actor="guerreiro", program="golpe", direction=[0, 0, 1])
    show.wait(1.5)

    show.scene(scene, "3. talento: a bola de fogo explode numa área maior", [-6, 6, 1], [-12, 0.9, 9])
    show.program(op="activate", actor="piromante", program="bola_de_fogo", target="orc_perto")
    show.wait(2.5)
    show.program(op="equip", actor="piromante", slot="talento", source="ignicao")
    show.program(op="activate", actor="piromante", program="bola_de_fogo", target="orc_perto")
    show.wait(2.5)

    show.scene(scene, "4. silêncio, atordoamento, imunidade, veneno, lentidão e raiz", [23, 5, -5], [22, 0.9, 3])
    show.program(op="activate", actor="feiticeiro", program="silenciar", target="duelista")
    show.wait(0.5)
    show.program(op="activate", actor="duelista", program="faisca", target="feiticeiro")
    show.program(op="activate", actor="duelista", program="chute", target="guardiao")
    show.wait(1)
    show.program(op="activate", actor="feiticeiro", program="atordoar", target="duelista")
    show.wait(0.5)
    show.program(op="activate", actor="duelista", program="chute", target="guardiao")
    show.program(op="apply_status", target="guardiao", status="inabalavel")
    show.wait(0.5)
    show.program(op="activate", actor="feiticeiro", program="atordoar", target="guardiao")
    show.wait(0.5)
    show.program(op="activate", actor="feiticeiro", program="envenenar", target="guardiao")
    show.wait(1)
    show.call("set_input", input={"x": 0, "z": 1})
    show.wait(1)
    show.program(op="activate", actor="feiticeiro", program="lentidao", target="jogador")
    show.wait(1.5)
    show.program(op="activate", actor="feiticeiro", program="enraizar", target="jogador")
    show.wait(1.5)
    show.call("set_input", input={"x": 0, "z": 0})

    show.scene(scene, "5. empurrar, puxar, investida, teleporte e troca", [34, 9, -6], [34, 0.9, 5])
    show.program(op="activate", actor="ladino", program="empurrao", target="orc_empurra")
    show.wait(1)
    show.program(op="activate", actor="ladino", program="puxao", target="orc_puxa")
    show.wait(1)
    show.program(op="activate", actor="ladino", program="investida", direction=[1, 0, 0])
    show.wait(1)
    show.program(op="activate", actor="ladino", program="teleporte", point=[32, 0, 12])
    show.wait(1)
    show.program(op="activate", actor="ladino", program="troca", target="orc_puxa")
    show.wait(1.5)

    show.scene(scene, "6. forma de urso: outro corpo, força e loadout enquanto durar", [-19, 3, -4], [-22, 0.9, 1])
    show.program(op="activate", actor="druida", program="forma_urso")
    show.wait(1.5)
    show.program(op="activate", actor="druida", program="patada", direction=[0, 0, 1])
    show.wait(1.5)
    show.program(op="activate", actor="druida", program="voltar")
    show.wait(1.5)


def controls(show):
    scene = "examples/program-controls.scene.json"
    show.scene(scene, "teclas 1–5 do jogador: o mesmo comando que a janela envia", [0, 12, -12], [0, 0, 5])
    show.call("select_entity", id="orc")
    show.program(op="use", actor="jogador", slot=1)  # bola de fogo no orc selecionado
    show.wait(1.5)
    show.program(op="use", actor="jogador", slot=2)  # meditar (canal); andar cancela
    show.wait(1)
    show.call("set_input", input={"x": 0, "z": 1})
    show.wait(0.3)
    show.call("set_input", input={"x": 0, "z": 0})
    show.program(op="use", actor="jogador", slot=4)  # furtividade: som próprio a 25%
    show.wait(0.5)
    show.program(op="perception", actor="jogador")
    show.call("select_entity", id=None)
    show.program(op="use", actor="jogador", slot=3)  # clarão para a frente da câmera: cega o orc
    show.wait(2)
    print("  percepção do orc:", show.program(op="perception", actor="orc")["perception"], flush=True)
    show.program(op="activate", actor="xama", program="ritual")
    show.program(op="activate", actor="guardiao", program="ritual_firme")
    show.wait(0.5)
    show.call("select_entity", id="xama")
    show.program(op="use", actor="jogador", slot=5)  # chute interrompe o xamã
    show.wait(1)
    show.call("select_entity", id="guardiao")
    show.program(op="use", actor="jogador", slot=5)  # o guardião não é interrompível
    show.wait(1)
    sheet = show.program(op="sheet", actor="jogador", program="bola_de_fogo")
    print("  ficha da bola de fogo:", {k: sheet[k] for k in ("usable", "roles", "expects", "evidence", "range", "affordable")},
          flush=True)


def flight(show):
    scene = "examples/program-flight.scene.json"
    shots = [
        ("espada: arco de 140° entre os ticks 6 e 14, uma vez por alvo", {"program": "espada", "direction": [0, 0, 1]}),
        ("soco: volume no socket da mão", {"program": "soco", "direction": [0, 0, 1]}),
        ("flecha que perfura dois e para no terceiro", {"program": "flecha_perfurante", "direction": [0, 0, 1]}),
        ("orbe teleguiado: sai reto e curva até o alvo", {"program": "orbe_teleguiado", "target": "alvo", "direction": [0, 0, 1]}),
        ("ricochete na parede", {"program": "ricochete", "direction": [-1, 0, 0.35]}),
        ("bumerangue: acerta na ida e volta à mão", {"program": "bumerangue", "direction": [-1, 0, 0.15]}),
        ("leque de cinco estilhaços", {"program": "leque", "direction": [0, 0, -1]}),
    ]
    for title, op in shots:
        show.scene(scene, title, [0, 18, -14], [0, 0, 2])
        show.program(op="activate", actor="jogador", **op)
        show.wait(2)


def reactions(show):
    scene = "examples/program-reactions.scene.json"
    show.scene(scene, "passiva de cura, espinhos (cadeia de no máximo 2), proc de sangramento", [0, 14, -10], [0, 0, 4])
    show.program(op="activate", actor="orc", program="machado", target="jogador")
    show.wait(0.5)
    for _ in range(4):
        show.program(op="activate", actor="jogador", program="golpe", target="orc")
        show.wait(0.3)
    print("  à mão:", show.program(op="activate", actor="jogador", program="espinhos", target="orc"), flush=True)
    show.wait(0.3)
    show.program(op="activate", actor="jogador", program="marcar", target="orc_marcado")
    show.wait(0.3)
    print("  marcas que o aliado vê:", show.program(op="marks", observer="aliado")["marks"], flush=True)
    show.program(op="activate", actor="jogador", program="chuva_de_flechas")
    show.wait(0.3)
    show.program(op="activate", actor="jogador", program="apito")  # listener: o guarda fica alerta
    show.wait(0.5)
    show.call("set_input", input={"x": 0, "z": 1})  # entrar no lago: encharcado
    show.wait(1.5)
    show.call("set_input", input={"x": 0, "z": 0})
    show.wait(1)


def values(show):
    scene = "examples/program-values.scene.json"
    show.scene(scene, "crítico, dano variável, queda por distância, zonas, dispersão e armadura", [0, 18, -10], [2, 0, 8])
    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    for _ in range(6):
        a(program="golpe_critico", target="perto")  # 30% de crítico (atributo critico)
        show.wait(0.1)
    for _ in range(3):
        a(program="dano_variavel", target="perto")  # 8..12
        show.wait(0.1)
    a(program="tiro_com_queda", target="perto")
    a(program="tiro_com_queda", target="longe")
    show.wait(0.3)
    a(program="granada", point=[10.5, 0.9, 12])  # centro forte, borda fraca
    show.wait(0.3)
    a(program="tiro_cabeca", direction=[1, 0, 1])
    show.wait(0.5)
    a(program="tiro_corpo", direction=[1, 0, 1])
    show.wait(0.5)
    a(program="rajada", direction=[0, 0, 1])  # cinco balas com dispersão de 6°
    show.wait(0.8)
    a(program="perfurante", target="blindado")  # armadura 100 - penetração 50
    show.program(op="activate", actor="aprendiz", program="perfurante", target="blindado")  # sem penetração
    show.wait(0.5)


def melee(show):
    scene = "examples/program-melee.scene.json"
    show.scene(scene, "combo, bloqueio com postura, aparo e esquiva", [1.5, 7, -7], [1.5, 0.5, 1.5])
    a = lambda target, program="combo_espada", actor="jogador": show.program(
        op="activate", actor=actor, program=program, target=target
    )
    for _ in range(3):  # corte, revés, estocada: 10, 14, 25
        a("boneco")
        show.wait(0.2)
    show.wait(0.8)
    a("escudeiro", "erguer_escudo", "escudeiro")
    for _ in range(5):  # o escudo segura 80%; o equilíbrio cai até quebrar e atordoar
        show.wait(0.75)
        a("escudeiro")
    show.wait(0.5)
    a("duelista", "aparar", "duelista")
    show.wait(0.05)
    a("duelista")  # aparado: o jogador fica atordoado e perde o combo
    show.wait(0.1)
    a("duelista")
    show.wait(2)
    a("acrobata", "esquivar", "acrobata")
    show.wait(0.05)
    a("acrobata")  # i-frames: nada passa
    show.wait(0.5)
    a("acrobata")  # fora da janela: o revés acerta
    show.wait(0.5)


def shooting(show):
    scene = "examples/program-shooting.scene.json"
    show.scene(scene, "cadência, pente, recarga, recuo e mira", [4, 6, -6], [0, 1, 8])
    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    show.call("set_player_view", view={"actor": "jogador", "yaw_degrees": 0, "pitch_degrees": 0,
                                       "eye_height": 1.6, "fov_degrees": 70, "mode": "first_person"})
    a(program="fuzil", direction=[0, 0, 1])  # 10 tiros/s; o recuo abre a dispersão e sobe a câmera
    show.wait(1.0)
    kick = show.program(op="hud", actor="jogador")["kick"]
    pitch = show.call("inspect_player_view")["camera"]
    print("recuo na câmera:", [round(v, 2) for v in kick], "alvo da câmera", [round(v, 2) for v in pitch["target"]])
    show.wait(2.2)  # o pente de 30 acaba e o canal para
    print("depois de parar:", show.program(op="hud", actor="jogador")["kick"])
    show.call("set_player_view", view=None)
    a(program="recarregar")  # 1,5 s, sem atirar; a reserva enche o pente
    show.wait(1.7)
    a(program="mirar")  # mira: dispersão x0,25 e metade da velocidade
    a(program="fuzil", direction=[0, 0, 1])
    show.wait(1.5)
    show.program(op="release", actor="jogador", program="fuzil")
    a(program="mirar")
    show.wait(0.5)


def summons(show):
    scene = "examples/program-summons.scene.json"
    show.scene(scene, "invocações, muro e armadilhas", [7, 10, -6], [0, 0.5, 6])
    a = lambda actor="jogador", **op: show.program(op="activate", actor=actor, **op)
    a(program="invocar_lobos")  # dois lobos do lado do jogador, por 10 s
    show.wait(0.6)
    a(program="invocar_lobos")  # limite 3: o mais antigo vai embora
    show.wait(0.6)
    show.program(op="order", actor="jogador", order={"kind": "attack", "target": "orc_dois"})  # os lobos vão ao orc
    show.wait(1.5)
    show.program(op="order", actor="jogador", order={"kind": "follow"})  # e voltam para perto do jogador
    show.wait(1.5)
    a(program="muro_de_gelo", direction=[0, 0, 1])  # corpo fixo por 5 s
    show.wait(0.3)
    a(actor="orc", program="flecha", direction=[0, 0, -1])  # para no muro
    show.wait(0.8)
    a(program="armadilha", point=[0, 0.2, 8])  # arma em meio segundo
    show.wait(0.8)
    a(actor="orc", program="avancar", direction=[0, 0, -1])  # pisa na armadilha
    show.wait(1.2)
    a(program="armadilha", point=[5, 0.2, 10])  # embaixo do orc parado: dispara ao armar
    show.wait(1.2)
    show.wait(8)  # os lobos expiram


def fields(show):
    scene = "examples/program-fields.scene.json"
    show.scene(scene, "fogo alastrando na grama, água apagando, fumaça cegando", [6, 16, -8], [6, 0, 6])
    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    a(program="bola_de_fogo", direction=[6.5, 0, 6])  # cai na grama e acende
    show.wait(4)  # o fogo passa de touceira em touceira, queima o orc e apaga no lago (vapor)
    a(program="bomba_de_fumaca", point=[2, 0, 13])  # o vigia fica quase cego
    show.wait(1)
    a(program="balde", point=[0, 0, 6])  # uma poça apaga o que ainda queima ali
    show.wait(2)


def breakable(show):
    scene = "examples/influence-breakable.scene.json"
    bodies = lambda: sorted(b["id"] for b in show.call("mechanics", operation={"op": "inspect"}).get("bodies", []) if not b["id"].startswith("pg"))
    show.scene(scene, "corpos destrutíveis: o caixote racha em lascas, o muro cai", [8, 7, -4], [1.5, 0.5, 5])
    a = lambda d: show.program(op="activate", actor="jogador", program="pedrada", direction=d)
    for _ in range(2):
        a([0, 0, 1])  # pedras no caixote: a durabilidade zera no segundo golpe
        show.wait(0.7)
    print("depois do caixote:", bodies())
    for _ in range(4):
        a([3, 0, 6])  # o muro fixo cai no quarto golpe, sem lascas
        show.wait(0.7)
    print("depois do muro:", bodies())


def smoke(show):
    scene = "examples/program-smoke.scene.json"
    reason = lambda: (show.call("inspect")["npcs"]["guarda"].get("memory") or {}).get("source", "nada")
    show.scene(scene, "fumaça entre o guarda e o jogador bloqueia a visão", [9, 9, -6], [0, 0.5, 5])
    show.wait(0.7)
    print("guarda sem fumaça:", reason())
    show.program(op="activate", actor="jogador", program="bomba_de_fumaca", point=[0, 0, 5])
    show.wait(0.9)  # a memória do guarda (30 ticks) acaba e a fumaça esconde o jogador
    print("guarda com fumaça no meio:", reason())
    show.wait(4.4)  # a fumaça dura 4 s
    print("guarda depois da fumaça:", reason())


def cues(show):
    scene = "examples/program-cues.scene.json"
    show.scene(scene, "deixas: faíscas, fumaça e som nos eventos", [6, 6, -5], [0, 1, 5])
    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    a(program="bola_de_fogo", direction=[0, 0, 1])  # sopro ao lançar; faíscas e estalo no impacto
    show.wait(1.2)  # o orc queimando solta fumaça
    a(program="bola_de_fogo", direction=[0, 0, 1])  # em recarga: a deixa "recusado" pisca a barra
    show.wait(1.0)
    a(program="bola_de_fogo", direction=[0, 0, 1])
    show.wait(2.5)
    print(json.dumps(show.program(op="hud", actor="jogador"), ensure_ascii=False)[:400])


def forms(show):
    scene = "examples/program-forms.scene.json"
    show.scene(scene, "formas com colisor: urso, rato e o túnel baixo", [7, 6, -8], [0, 0.8, 2])
    a = lambda program: show.program(op="activate", actor="jogador", program=program)
    a("virar_urso")  # cresce com os pés no chão
    show.wait(2.5)  # o urso acaba e o jogador volta ao tamanho próprio
    show.call("set_input", input={"x": 0, "z": 1})  # de pé, o teto do túnel barra
    show.wait(2.0)
    show.call("set_input", input={"x": 0, "z": -1})
    show.wait(0.35)
    show.call("set_input", input={"x": 0, "z": 0})
    a("virar_rato")
    show.wait(0.2)
    show.call("set_input", input={"x": 0, "z": 1})  # o rato passa por baixo
    show.wait(2.5)
    show.call("set_input", input={"x": 0, "z": 0})
    a("virar_urso")  # sem espaço no túnel: recusado
    show.wait(2.2)  # o rato acaba, mas o jogador só cresce fora do túnel
    print("formas", json.dumps(show.program(op="inspect")["forms"]))
    show.call("set_input", input={"x": 0, "z": -1})
    show.wait(2.5)
    show.call("set_input", input={"x": 0, "z": 0})
    print("formas", json.dumps(show.program(op="inspect")["forms"]))


def npc(show):
    scene = "examples/program-npc.scene.json"
    show.scene(scene, "NPCs usando programas: mago, xamãs, granadeiro e canalizador", [0, 14, -10], [0, 0.9, 8])
    show.wait(0.8)  # o xamã cura o orc ferido; o canalizador drena o jogador; o mago se aproxima
    show.call("set_input", input={"x": -1, "z": 0, "mode": "run"})  # sai da vista do canalizador
    show.wait(1.2)
    show.call("set_input", input={"x": 0, "z": 0})
    show.call("emit_noise", origin={"kind": "entity", "id": "jogador"}, radius=20)  # o granadeiro só ouve
    show.wait(1.5)
    at = show.call("inspect")["runtime_positions"]
    d = [at["orc_ferido"][0] - at["jogador"][0], 0, at["orc_ferido"][2] - at["jogador"][2]]
    show.program(op="activate", actor="jogador", program="bola_de_fogo", direction=d)  # queima o ferido
    show.wait(2.5)  # o xamã purifica a queimadura e cura; o segundo xamã respeita a reserva
    for e in show.program(op="events", after=0)["events"]:
        if e["kind"] in ("activated", "cancelled") and e["actor"] != "jogador":
            print("npc", e["tick"], e["kind"], e["actor"], e["program"], (e.get("aim") or {}).get("kind"), e.get("targets"))


def senses(show):
    scene = "examples/program-senses.scene.json"
    reason = lambda who: (show.call("inspect")["npcs"][who].get("memory") or {}).get("source", "nada")
    show.scene(scene, "sentidos: invisível, camuflado, cego, som, surdo, clarão e marca", [0, 16, -12], [0, 0.9, 5])
    a = lambda program, **o: show.program(op="activate", actor="jogador", program=program, **o)
    a("estalo")  # o guarda de costas ouve
    show.wait(0.1)
    print("sentido guarda_c", reason("guarda_c"))
    show.wait(0.8)  # o batedor vê e marca o jogador; o guarda atrás do muro passa a vê-lo pela marca
    print("sentido guarda_a", reason("guarda_a"), "guarda_b", reason("guarda_b"))
    show.scene(scene, "clarão: o guarda de costas e surdo vê o brilho", [0, 16, -12], [0, 0.9, 5])
    show.program(op="apply_status", target="guarda_c", status="surdo")
    a("estalo")
    show.wait(0.1)
    print("sentido guarda_c surdo", reason("guarda_c"))
    a("clarao")
    show.wait(0.1)
    print("sentido guarda_c clarao", reason("guarda_c"))
    show.scene(scene, "invisível e camuflado", [0, 16, -12], [0, 0.9, 5])
    a("sumir")
    show.wait(0.6)
    print("sentido guarda_a invisivel", reason("guarda_a"))


def mind(show):
    scene = "examples/program-mind.scene.json"
    show.scene(scene, "mente e tática pela ficha: o sábio cura antes de atacar; o arqueiro guarda a distância do dardo", [0, 16, -10], [0, 0.9, 8])
    npcs = lambda: show.call("inspect")["npcs"]
    show.wait(3.2)  # aliado ferido: a cura pontua acima do ataque e sai primeiro
    t = npcs()["orc_arqueiro"].get("tactics") or {}
    c = (t.get("choice") or {}).get("position")
    print("tatica arqueiro distancia", c and round((c[0] ** 2 + c[2] ** 2) ** 0.5, 1))


def life(show):
    scene = "examples/program-life.scene.json"
    show.scene(scene, "reviver, linha de visão, dispel com limite, requisito de barra e lançamento fixo", [0, 14, -10], [0, 0.9, 6])
    a = lambda program, **o: show.program(op="activate", actor="jogador", program=program, **o)
    life = lambda: {k: v["units"] for k, v in show.call("inspect_vitality")["actors"].items()}
    a("rajada")  # o orc atrás do muro não é atingido
    show.wait(0.1)
    print("vida rajada", life())
    a("golpe_fatal", target="orc_a")
    a("golpe_fatal", target="orc_b")
    show.wait(0.1)
    a("ressuscitar", point=[0, 0.9, 8])  # lançamento fixo de 60 ticks, depois revive quem está morto no raio
    show.wait(1.2)
    print("vida revividos", life())
    a("envenenar", target="orc_c")
    show.wait(0.05)
    a("purgar", target="orc_c")  # tira só o status mais novo
    show.wait(0.05)
    a("folego_final")
    show.wait(0.05)
    a("folego_final")  # recusado: o fôlego já passou de metade
    show.wait(0.1)


def scale(show):
    scene = "examples/program-scale.scene.json"
    show.scene(scene, "escala: 120 atores, 64 auras e rajadas de bolas de fogo", [0, 40, -40], [0, 0, 0])
    show.wait(1.0)  # as auras passivas pulsam nos vizinhos hostis
    for volley in range(3):  # 64 bolas por rajada, metade para cada lado
        for k in range(64):
            show.program(op="activate", actor=f"a{k:03d}", program="bola", direction=[1 if (k % 12) < 6 else -1, 0, 0.1])
        show.wait(0.5)
    show.wait(1.0)
    i = show.program(op="inspect")
    print("vivos", json.dumps(i["live"]), "descartados", json.dumps(i["dropped"]))
    print("perfil por tick (µs)", json.dumps(i["profile"]["tick_us"]))


def lod(show):
    scene = "examples/npc-simulation-lod.scene.json"
    show.scene(scene, "nível de detalhe: 25 acampamentos, só os perto do jogador pensam todo tick", [0, 140, 160], [0, 0, 0])
    show.wait(1.0)
    state = show.call("extension", name="ignis.simulation_lod", params={})
    print("faixas", json.dumps(state["bands"]), "dormindo", state["asleep"], "pensando", state["thinking"], "de", state["npcs_total"],
          "chunks", json.dumps(state["chunks"]))
    assert state["active"] and state["asleep"] > 0 and state["thinking"] < state["npcs_total"]
    perf = show.call("inspect_performance")["tick"]
    print("tick médio (ms)", perf["tick_ms"]["mean"], "threads", json.dumps(perf["threads"]))


def stress(show):
    scene = "examples/npc-stress-1300.scene.json"
    show.scene(scene, "1300 NPCs em 25 acampamentos, todos lutando", [0, 140, 160], [0, 0, 0])
    show.wait(2.0)
    state = show.call("extension", name="ignis.simulation_lod", params={})
    print("NPCs", state["npcs_total"], "pensando", state["thinking"], "dormindo", state["asleep"])
    assert state["npcs_total"] == 1300
    perf = show.call("inspect_performance")["tick"]
    print("tick médio (ms)", perf["tick_ms"]["mean"], "threads", json.dumps(perf["threads"]))


def boss(show):
    scene = "examples/world-boss-raid.scene.json"
    show.scene(scene, "chefe mundial: 600 jogadores, 400 heróis, 200 lacaios e capitães invocados", [0, 70, 80], [0, 0, 0])
    for _ in range(12):  # duas invocações: a do início e a de 10 s
        show.wait(1.0)
    programs = show.program(op="inspect")
    summons = programs.get("summons") or []
    chefe = programs["cooldowns"].get("chefe", {}).get("programs", {})
    print("capitães vivos", len(summons), "recargas do chefe", json.dumps(chefe))
    assert len(summons) == 8 and "golpe_chefe" in chefe
    show.call("capture", path="artifacts/world-boss-raid.png", width=1280, height=720,
              camera={"position": [0, 45, 55], "target": [0, 0, 0], "fov_degrees": 55})
    perf = show.call("inspect_performance")["tick"]
    print("tick médio (ms)", perf["tick_ms"]["mean"], "threads", json.dumps(perf["threads"]))


def items(show):
    scene = "examples/program-items.scene.json"
    show.scene(scene, "inventário, espada equipada, flechas e construção", [8, 10, -8], [0, 0.5, 4])
    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    show.program(op="equip_item", actor="jogador", slot="mao", item="espada")  # a espada dá o golpe
    show.wait(0.2)
    a(program="golpe", direction=[1, 0, 1])  # 12 de corte no orc ao lado
    show.wait(0.6)
    for _ in range(3):  # duas flechas no inventário: a terceira é recusada
        a(program="arco", direction=[0, -0.02, 1])
        show.wait(0.5)
    a(program="construir_muro", point=[0.3, 0, 3.2], direction=[0, 0, 1])  # falta madeira
    show.wait(0.3)
    for _ in range(3):  # junto da árvore
        a(program="colher_madeira")
        show.wait(0.55)
    a(program="construir_muro", point=[0.3, 0, 3.2], direction=[0.2, 0, 1])  # 4 madeiras, grade de 1 m
    show.wait(0.4)
    a(program="construir_muro", point=[2.6, 0, 3.2], direction=[1, 0, 0.2])  # girado 90°
    show.wait(1.5)
    # Itens soltos: largar a madeira no chão e pegar de volta.
    inv = lambda: show.program(op="inventory", actor="jogador")
    show.program(op="give", actor="jogador", item="madeira", count=3)
    show.wait(0.1)
    show.program(op="drop", actor="jogador", item="madeira", count=3)
    show.wait(0.8)
    print("no chão:", show.program(op="inspect")["loose"], "inventário:", inv())
    show.program(op="pick", actor="jogador")
    show.wait(0.3)
    print("depois de pegar:", show.program(op="inspect")["loose"], "inventário:", inv())


def movement(show):
    scene = "examples/program-movement.scene.json"
    show.scene(scene, "gancho, balanço, planar, nado e montaria", [16, 12, 6], [0, 4, 14])
    a = lambda actor="jogador", **op: show.program(op="activate", actor=actor, **op)
    a(program="gancho", direction=[0, 2.5, 10])  # puxa e sobe na plataforma
    show.wait(1.4)
    a(program="impulso", direction=[0, 0, 1])  # até a borda
    show.wait(0.7)
    a(program="balanco", direction=[0, 6.6, 4.5])  # pendula sob a viga até a outra plataforma
    show.wait(1.8)
    a(program="planar")  # gravidade a 15%
    a(program="impulso", direction=[1, 0, 0])  # sai da borda e desce devagar
    show.wait(2.5)
    show.scene(scene, "montaria e nado", [-4, 10, -8], [-5, 0, 5])
    a(program="montar", target="cavalo")
    show.wait(0.3)
    a(actor="cavalo", program="galope", direction=[1, 0, 0])  # o cavaleiro vai junto
    show.wait(1.2)
    show.call("set_input", input={"x": 0, "z": 1})  # a entrada do jogador guia o cavalo
    show.wait(1.5)
    show.call("set_input", input={"x": 0, "z": 0})
    rp = show.call("inspect")["runtime_positions"]
    print("cavalo", [round(v, 1) for v in rp["cavalo"]], "jogador", [round(v, 1) for v in rp["jogador"]])
    a(program="desmontar")
    show.wait(0.5)
    for _ in range(5):  # até o lago: o campo de água funda deixa nadando
        a(program="impulso", direction=[-1, 0, 0.6])
        show.wait(0.5)


def aim(show):
    scene = "examples/program-aim.scene.json"
    camera = [0, 16, -12], [0, 0, 6]

    def ray(origin, toward):
        d = [t - o for o, t in zip(origin, toward)]
        return {"origin": origin, "direction": d}

    def health(*ids):
        v = show.call("inspect_vitality")["actors"]
        print("  vida:", ", ".join(f"{i} {v[i]['units']}" for i in ids), flush=True)

    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    show.scene(scene, "a) câmera: o que está sob a retícula, saindo do jogador", *camera)
    a(program="reticula", view=ray([0, 5, -6], [-6, 0.9, 10]))  # a câmera olha para o alvo
    show.wait(1.5)
    health("alvo")
    show.scene(scene, "b) seta do jogo, independente da câmera (analógico, seta desenhada)", *camera)
    a(program="seta", direction=[0, 0, 1], view=ray([0, 5, -6], [-6, 0.9, 10]))  # a câmera olha para outro lado
    show.wait(1.5)
    health("boneco", "alvo")
    show.scene(scene, "c) trava no ator: o orbe acompanha o corredor em voo", *camera)
    a(program="trava", target="corredor")
    show.wait(3)
    health("corredor")
    show.scene(scene, "d) cursor projetado no mundo: explosão onde o ponteiro toca o chão", *camera)
    a(program="cursor", pointer=ray([0, 16, -12], [-6, 0, 10]))
    show.wait(0.5)
    health("alvo")
    show.scene(scene, "e) socket: raio saindo do cano, para a frente do corpo", *camera)
    a(program="cano")
    show.wait(0.5)
    health("boneco")
    show.scene(scene, "g) interceptação: a flecha mira à frente do corredor", *camera)
    show.wait(1)
    a(program="lider", target="corredor")
    show.wait(2.5)
    health("corredor")
    show.scene(scene, "h) ricochete: o eco sai refletido da parede; o estilhaço, pela normal", *camera)
    a(program="ricochete", direction=[-1, 0, 0.6])
    show.wait(2)
    health("estatua")
    show.scene(scene, "f) última posição conhecida: a sentinela ataca onde viu o jogador", *camera)
    show.wait(1)  # a sentinela vê o jogador
    show.call("set_input", input={"x": 0, "z": 1})
    show.wait(1)  # o jogador vai para trás do pilar
    show.call("set_input", input={"x": 0, "z": 0})
    show.program(op="activate", actor="sentinela", program="memoria", target="jogador")
    show.wait(0.5)
    health("jogador")
    show.scene(scene, "acompanhada: o feixe segue a câmera que o jogo manda a cada momento", *camera)
    a(program="feixe", view=ray([0, 5, -6], [-6, 0.9, 10]))
    show.wait(1)
    show.program(op="aim", actor="jogador", program="feixe", view=ray([0, 5, -6], [0, 0.9, 8]))
    show.wait(1)
    health("alvo", "boneco")


def components(show):
    show.scene("examples/components.scene.json", "componentes: autorados na cena, mudados pelo MCP e por programas",
               [0, 16, -12], [0, 0, 6])
    comp = lambda **op: show.call("components", operation=op)
    print("  tipos:", list(comp(op="kinds")["kinds"]), flush=True)
    print("  na cena:", comp(op="inspect")["entities"], flush=True)
    a = lambda **op: show.program(op="activate", actor="jogador", **op)
    a(program="marcar", target="alvo")  # efeito component: tags:marca
    show.wait(0.2)
    comp(op="set", entity="estatua", component="tags:marca", value=["marcado"])  # pelo MCP
    comp(op="set", entity="boneco", component="number:ouro", value=25)
    print("  depois de marcar:", comp(op="inspect")["entities"], flush=True)
    a(program="explosao_marcados")  # só quem tem tags:marca
    show.wait(0.3)
    v = show.call("inspect_vitality")["actors"]
    print("  vida:", {k: v[k]["units"] for k in ("alvo", "boneco", "estatua")}, flush=True)
    a(program="desmarcar", target="alvo")
    comp(op="remove", entity="estatua", component="tags:marca")
    show.wait(0.2)
    print("  no fim:", comp(op="inspect")["entities"], flush=True)


def readings(show):
    scene = "examples/program-combat-readings.scene.json"
    show.scene(scene, "costas, execução, velocidade, abates, morte, escudo frontal e empurrão", [0, 12, -12], [0, 0.9, 2])
    a = lambda program, actor="jogador", **o: show.program(op="activate", actor=actor, program=program, **o)
    life = lambda: {k: v["units"] for k, v in show.call("inspect_vitality")["actors"].items()}
    a("apunhalar", target="frente")  # 50: está de frente
    a("apunhalar", target="costas")  # 500: está de costas
    a("executar", target="ferido")  # abaixo de 20%: morre
    show.wait(0.1)
    a("golpe_pelas_costas")  # só quem está de costas
    a("ceifar_feridos")  # só quem tem até metade da vida
    a("soco", target="barril")  # o barril explode ao morrer
    show.wait(0.1)
    a("golpe_da_sequencia", target="frente")  # 10 x (1 + abates)
    a("erguer_escudo", actor="escudeiro")
    show.wait(0.05)
    a("soco", target="escudeiro")  # bloqueado pela frente
    a("soco", actor="aliado", target="escudeiro")  # pelas costas passa
    a("bola_de_fogo", target="costas")
    for _ in range(3):
        show.wait(0.15)
        a("soco", actor="frente", target="jogador")  # cada golpe atrasa 20 ticks
    show.wait(1.5)
    print("vida", life())


def control(show):
    scene = "examples/program-combat-control.scene.json"
    show.scene(scene, "medo, roubar bônus, recarga, disfarce e domar", [0, 12, -10], [0, 0.9, 2])
    a = lambda program, actor="jogador", **o: show.program(op="activate", actor=actor, program=program, **o)
    life = lambda: {k: v["units"] for k, v in show.call("inspect_vitality")["actors"].items()}
    a("furia_prog", actor="orc")
    show.wait(0.1)
    a("roubar", target="orc")  # a fúria passa para o jogador
    a("medo", target="orc")  # o orc foge por um segundo
    show.wait(1.2)
    a("golpe_lento", target="orc")
    show.wait(0.1)
    a("renovar")  # zera a recarga do golpe lento
    a("golpe_lento", target="orc")
    a("domar", target="lobo")  # o lobo passa para o lado do jogador
    show.wait(0.1)
    a("varrer_inimigos", actor="lobo")  # agora morde o orc e o guarda
    a("cuidar_dos_bichos")  # cura só o lobo domado
    a("disfarce")  # o jogador conta como guarda
    show.wait(0.1)
    a("varrer_inimigos", actor="guarda")  # o guarda não o reconhece como inimigo
    show.wait(0.5)
    print("vida", life())


def threat(show):
    scene = "examples/program-combat-threat.scene.json"
    show.scene(scene, "ameaça: o chefe ataca quem gerou mais ameaça; o tanque provoca", [0, 14, -12], [0, 0.9, 4])
    a = lambda actor, program, **o: show.program(op="activate", actor=actor, program=program, **o)
    def table():
        t = show.program(op="threat", npc="chefe")
        print("  ameaça", {e["actor"]: round(e["threat"]) for e in t["entries"]}, "provocação", t["taunt"])
    show.wait(1)
    a("tanque", "postura")
    show.wait(0.2)
    a("tanque", "golpe", target="chefe")  # 100 x 6 = 600
    show.wait(0.7)
    table()
    a("dps", "golpe_forte", target="chefe")
    a("dps", "golpe", target="chefe")  # 400: ainda abaixo de 110% de 600
    show.wait(0.7)
    a("dps", "golpe_forte", target="chefe")  # 700: o chefe vira para o dps
    show.wait(0.7)
    table()
    a("cura", "curar", target="dps")  # a cura também gera ameaça
    a("tanque", "provocar", target="chefe")  # o chefe volta para o tanque
    show.wait(1)
    table()
    show.wait(3)


def netshot(show):
    scene = "examples/program-combat-netshot.scene.json"
    show.scene(scene, "tiro em rede: penetração por densidade e recuo dos atores", [6, 9, 6], [0, 0.9, 0])
    a = lambda program, d, **o: show.program(op="activate", actor="jogador", program=program, direction=d, **o)
    show.wait(1)
    a("fuzil", [0, 0, -1])  # tábua e dois bonecos
    show.wait(0.7)
    a("pistola", [0, 0, -1])  # para no primeiro boneco
    show.wait(0.7)
    a("pistola", [1, 0, 0])  # a chapa de aço segura
    show.wait(0.7)
    a("fuzil", [1, 0, 0])  # passa com metade da força
    show.wait(2)


def bodies(show):
    scene = "examples/program-combat-bodies.scene.json"
    show.scene(scene, "corpos: carregar e esconder, agarrar vivo e arremessar", [6, 8, 8], [0.5, 0.9, 0])
    a = lambda program, **o: show.program(op="activate", actor="jogador", program=program, **o)
    show.wait(1)
    a("matar", target="vitima")
    a("carregar", target="vitima")  # some de vista do guarda
    show.wait(1.5)
    a("largar")  # atrás do muro
    show.wait(1)
    a("agarrar", target="refem")
    show.wait(1)
    a("arremessar", direction=[1, 0, 0])
    show.wait(1.5)
    a("lancar", target="boneco", direction=[0, 0, 1])
    show.wait(2)


def vehicles(show):
    scene = "examples/program-vehicles.scene.json"
    show.scene(scene, "veículos: cavalo montado, carro com rodas e carroça com rota", [0, 18, -14], [2, 0, 10])
    p = lambda **o: show.program(**o)
    p(op="board", actor="cocheiro", vehicle="carroca", seat="boleia")  # a carroça sai na rota
    p(op="board", actor="passageiro", vehicle="carroca")
    p(op="activate", actor="jogador", program="montar")  # o cavalo é o mais perto
    show.wait(0.5)
    show.call("set_input", input={"x": 0, "z": -1})
    show.wait(1)
    show.call("set_input", input={"x": 1, "z": 0})
    show.wait(1.3)
    show.call("set_input", input={"x": 0, "z": 1})  # volta para o lado do carro
    show.wait(1)
    show.call("set_input", input={"x": 0, "z": 0})
    show.wait(0.3)
    p(op="activate", actor="jogador", program="descer")
    show.wait(0.5)
    p(op="board", actor="jogador", vehicle="carro")
    show.wait(0.3)
    show.call("set_input", input={"x": 0, "z": 1})
    show.wait(2.5)
    show.call("set_input", input={"x": 1, "z": 0})  # vira
    show.wait(2.5)
    show.call("set_input", input={"x": 0, "z": 0})  # freia
    show.wait(2)
    p(op="activate", actor="jogador", program="descer")
    show.wait(1)
    print("  ", json.dumps([(v["id"], v["position"], [s["occupant"] for s in v["seats"]])
                            for v in p(op="vehicles")["vehicles"]]))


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
    parser.add_argument("demo", choices=["links", "programs", "ice", "sources", "controls", "flight", "reactions", "values", "melee", "shooting", "summons", "fields", "movement", "items", "cues", "scale", "forms", "npc", "senses", "mind", "life", "aim", "components", "smoke", "breakable", "lod", "stress", "boss", "readings", "control", "threat", "netshot", "bodies", "vehicles"])
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/ignis")
    parser.add_argument("--pace", type=float, default=1.0)
    parser.add_argument("--check", action="store_true", help="no window; step the clock instead")
    args = parser.parse_args()
    show = Show(args.binary.resolve(), not args.check, args.pace)
    try:
        {"links": links, "programs": programs, "ice": ice, "sources": sources, "controls": controls, "flight": flight, "reactions": reactions, "values": values, "melee": melee, "shooting": shooting, "summons": summons, "fields": fields, "movement": movement, "items": items, "cues": cues, "scale": scale, "forms": forms, "npc": npc, "senses": senses, "mind": mind, "life": life, "aim": aim, "components": components, "smoke": smoke, "breakable": breakable, "lod": lod, "stress": stress, "boss": boss, "readings": readings, "control": control, "threat": threat, "netshot": netshot, "bodies": bodies, "vehicles": vehicles}[args.demo](show)
        print("fim", flush=True)
        if not args.check:
            time.sleep(3 * args.pace)
    finally:
        show.close()
