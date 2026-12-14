# Nível de detalhe da simulação

NPCs longe de quem está jogando pensam menos vezes, e os chunks onde não há ninguém perto
dormem. A cena define tudo por dados, em `simulation_lod` (cena 148). Sem esse campo, todos os
NPCs rodam completos em todos os ticks, como antes.

## Documento

```json
"simulation_lod": {
  "chunk_meters": 32,
  "players": true,
  "observers": ["camera_rig"],
  "bands": [
    {"within_meters": 48, "think_every_ticks": 1},
    {"within_meters": 128, "think_every_ticks": 4},
    {"within_meters": 224, "think_every_ticks": 15, "movement": true}
  ]
}
```

- `chunk_meters`: lado do chunk no plano do chão, de 4 a 1024 m (padrão 32).
- `players`: os jogadores são observadores (padrão `true`). No multiplayer o host simula todos
  os jogadores, então cada jogador remoto também mantém acordado o mundo ao redor dele.
- `observers`: outras entidades que mantêm o mundo acordado, até 64, por exemplo uma câmera de
  cena, um ponto de missão ou um cerco.
- `bands`: de 1 a 8 faixas, em ordem crescente de distância.
  - `within_meters`: alcance da faixa.
  - `think_every_ticks`: de 1 a 600 (padrão 1).
  - `movement`: se o NPC continua andando para o último objetivo entre um pensamento e outro
    (padrão `true`).

## Regras

- A distância é medida do observador mais próximo até o chunk do NPC, então o chunk inteiro muda
  de faixa junto.
- Um NPC que **pensa** no tick roda percepção, decisão e as habilidades que escolhe usar.
- Um NPC que **não pensa** mantém o estado e o último objetivo. Se a faixa tem `movement`, ele
  continua andando até esse objetivo.
- Uma faixa sem `movement` deixa o NPC parado onde está.
- Além da última faixa, o NPC **dorme**: não pensa nem se move.
- Os NPCs de uma faixa pensam em ticks diferentes. A escolha depende do tick e do id do NPC
  (`(tick + hash(id)) % think_every_ticks == 0`), então a carga se espalha ao longo dos ticks.
- Sem nenhum observador no tick (cena sem jogador e sem `observers`), nada é reduzido.
- A câmera do editor não é observadora: ela não faz parte do estado determinístico da
  simulação. Para uma câmera manter o mundo acordado, liste uma entidade em `observers`.

## Determinismo

As faixas são recalculadas no começo de cada tick a partir das posições, do tick e do documento.
Por isso replay, checkpoint, save portátil e o host do multiplayer escolhem os mesmos NPCs, e
nada disso precisa ser salvo. O resultado é o mesmo com qualquer número de threads
(`ignis.threads`).

## MCP e editor

- `edit_scene` com `{"op": "set_simulation_lod", "document": {...}}` define o documento, que é
  validado antes de mudar a cena. `document: null` remove o documento.
- `ignis.simulation_lod` mostra o documento e o estado do tick:
  - os observadores;
  - por faixa, quantos NPCs estão nela e quantos pensam neste tick;
  - quantos NPCs dormem;
  - os chunks acordados e dormindo;
  - com `{"npcs": true}`, a faixa de cada NPC.
- No editor, **Simulação → Nível de detalhe…** abre o mesmo estado e um formulário gerado do
  esquema do documento. **Aplicar** e **Remover** mandam o mesmo `set_simulation_lod`.

## Prova

`examples/npc-simulation-lod.scene.json` tem 25 acampamentos espalhados por 480 × 480 m, cada um
com 3 inimigos e 2 aliados lutando, e o jogador no centro. A demo `python3 scripts/show_demo.py
lod --check` mostra as faixas.

Medido em release com 14 threads, média de 240 ticks:

| | Tick |
| --- | --- |
| Sem nível de detalhe | 1,84 ms |
| Com nível de detalhe | 0,95 ms |

Com o nível de detalhe, só 19 dos 125 NPCs pensam por tick e 20 dormem. Replay, checkpoint e
save portátil batem, e o replay gravado com 14 threads bate rodando com 1, e vice-versa.
