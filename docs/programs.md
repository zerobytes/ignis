# Programas de habilidade — Marcos 2, 5 a 33 (cena 147, programas versão 29)

Este é o contrato implementado da camada L4 do [design de habilidades](design/abilities-architecture.md).
Uma habilidade, um uso de item, um perigo ou uma interação são o mesmo objeto: um **programa**,
isto é, um grafo de **estágios**. Cada estágio diz:

- quando dispara (gatilho);
- onde age (seletor);
- como chega lá (portador);
- o que aplica (efeitos);
- o que vem em seguida.

O programa não implementa física nem fórmulas. Os corpos lançados são os da
[mecânica](design/rope-and-launched-bodies.md) (L2), e todo efeito de influência passa pelo
[pipeline de influência](influence.md) (L3), com recibo.

Código:

| Arquivo | Conteúdo |
|---|---|
| `src/programs.rs` | Documento, validação, operações MCP e o adaptador `adapt` |
| `src/programs/registry.rs` | Traits e registro por nome de formas, portadores e efeitos, com as peças nativas |
| `src/programs/sources.rs` | Fontes, conjuntos de parâmetros, patches de talento, status, formas e deslocamento (versão 2) |
| `src/physics/programs.rs` | Runtime: execuções, estágios vivos, custos, recargas, cargas e eventos, além da ordem no tick |
| `src/physics/programs_status.rs` | Loadout, variantes com patch, status vivos, movimentos forçados e aparência de forma |
| `src/programs/senses.rs` | Estímulos, campos de decisão, movimento no cast, percepção em status, slots do jogador e origem da mira (versão 3) |
| `src/physics/programs_senses.rs` | Fila de estímulos, cancelamento por movimento, interrupção, ficha de decisão e slots; ponto da varredura e estímulos de voo |
| `src/programs/automatic.rs` | Reações, marcas, listeners de dados e o sorteio determinístico (versão 5) |
| `src/physics/programs_reactions.rs` | Passivas, reações a recibos, status e meios, cadeia e orçamento, listeners e marcas |
| `src/programs/aim.rs` | Fontes de mira registráveis e as dez nativas (versão 17) |
| `src/physics/programs_aim.rs` | Mira de cada estágio: congelada ou acompanhada, e o mundo só de leitura que as fontes veem |
| `src/physics/mechanics_flight.rs` | Voo guiado de corpos pontuais: teleguiado, perfurar, quicar e voltar (versão 4) |
| `src/engine_programs.rs` | Comando `programs` |

## Documento

A cena 142 acrescenta o documento opcional `programs` (`version: 1`). Cenas sem ele carregam e
se comportam como antes, e ele é omitido ao salvar quando está vazio.

| Campo | Conteúdo |
|---|---|
| `programs` | Até 64 programas |
| `grants` | `[{entity, programs: [id]}]`: quem pode ativar o quê. Só quem recebe a concessão ativa o programa |

### Programa

| Campo | Padrão | Conteúdo |
|---|---|---|
| `id` | — | Nome livre, único |
| `tags` | `[]` | Usadas pelas recargas por tag |
| `activation` | `press` | Como o programa é acionado (abaixo) |
| `costs` | `[]` | Custos por fase, com alternativas |
| `cooldown` | nenhum | `{ticks, global_ticks, tags: [{tag, ticks}]}` |
| `charges` | nenhum | `{max, recharge_ticks}`. Com cargas, `cooldown.ticks` vira o intervalo mínimo entre usos |
| `budget` | `{max_depth: 8, max_live: 32, max_runs: 64}` | Profundidade da cadeia, estágios vivos ao mesmo tempo e total de estágios por execução |
| `range` | 100 m | Distância máxima até o alvo ou ponto pedido (até 2000) |
| `stages` | — | Até 16 estágios |

### Ativação

| `kind` | Comportamento | Gatilhos de raiz aceitos |
|---|---|---|
| `press` | Dispara na hora | `start` |
| `hold {min_ticks, max_ticks}` | `activate` começa a carregar. `release` (ou chegar a `max_ticks`) solta, com `charge = segurado / max_ticks` em 0..1. Soltar antes de `min_ticks` cancela (`released_early`) | `start`, `release` |
| `channel {pulse_ticks, max_ticks}` | Dispara `pulse` a cada `pulse_ticks` até `release`, `cancel` ou `max_ticks` | `start`, `pulse`, `release` |
| `toggle {pulse_ticks}` | Ativar liga e ativar de novo desliga (`toggled_off`). Enquanto ligado, dispara `pulse` | `start`, `pulse` |
| `recast {window_ticks, max_recasts}` | Dispara `start`. Ativar de novo dentro da janela dispara `recast`, até `max_recasts` vezes | `start`, `recast` |

Raízes são os estágios que não aparecem no `next` de nenhum outro. Uma raiz só pode usar um
gatilho de fase (`start`, `release`, `pulse`, `recast`) que a ativação admite. Um estágio filho
(armado) só pode usar os outros gatilhos.

### Custos

Formato: `{phase, bar, units: Value, fallback: [{bar, units}]}`.

- `phase` é `start` (padrão), `release`, `pulse` ou `recast`.
- `bar` é qualquer barra do documento de influência: mana, vida, fôlego, munição, o que o jogo
  definir.
- `fallback` lista alternativas em ordem. Se a barra principal não tiver saldo, a engine tenta a
  próxima. A bola de fogo da demo cobra 20 de mana ou, sem mana, 10 de vida.
- O pagamento é tudo ou nada por fase, somado por barra.
- O custo escreve direto na barra. Ele não passa por recepção nem camadas e não gera recibo, só
  `bar_changed`.
- Faltou saldo no `start`: rejeição com `cost`, sem gastar recarga nem carga.
- Faltou num pulso: a execução é cancelada com `cost`.

### Recargas e cargas

Quando a ativação é aceita, a engine grava:

- a recarga do programa;
- a recarga global do ator (`global_ticks`, vale para todos os programas dele);
- uma recarga por tag (`tags`, vale para todo programa com aquela tag).

Uma recarga qualquer em vigor rejeita com `cooldown`.

Com `charges`, cada uso consome uma carga, e uma carga volta a cada `recharge_ticks`. Sem
carga, a rejeição é `no_charges`.

## Estágio

`{id, when, select, carrier, effects, next}`. Até 8 efeitos e 8 filhos.

### Gatilhos (`when`)

| `kind` | Dispara quando |
|---|---|
| `start`, `release`, `pulse`, `recast` | A fase da ativação acontece (só raízes) |
| `impact {min_speed, hit}` | O corpo do pai bate em algo, com velocidade relativa ≥ `min_speed`. `hit` é `any` (padrão), `actor` ou `surface`. O ponto e o alvo do impacto viram a seleção herdada |
| `entered_medium {tags}`, `left_medium {tags}` | O corpo do pai entra ou sai de um meio com alguma das tags (vazio = qualquer) |
| `fuse` | A espoleta do corpo do pai disparou |
| `expired` | O corpo do pai atingiu o tempo de vida |
| `came_to_rest` | O corpo do pai parou |
| `after` | Logo depois de cada entrega do pai, com os efeitos já aplicados |
| `event {name}` | Um efeito `signal` com esse nome aconteceu na mesma execução |
| `condition {value, at_least, within_ticks}` | Verificado a cada tick depois de armado. Dispara uma vez quando `value ≥ at_least`. É descartado depois de `within_ticks` |

### Seletores (`select`)

| `kind` | Seleção |
|---|---|
| `inherit` (padrão) | A do pai. Para uma raiz, o pedido de ativação: alvo, ponto e direção |
| `caster` | O próprio ator |
| `target` | O alvo pedido na ativação (precisa de um) |
| `point` | O ponto pedido, ou a posição do alvo |
| `direction` | A direção pedida, ou do ator para o alvo ou ponto |
| `query {shape, center, filter}` | Atores dentro da forma, do mais próximo ao mais distante. `center`: `inherit`, `caster`, `target` ou `point` |

O filtro `{relation, include_caster, max_targets}` tem três partes:

- `relation` é `hostile`, `neutral` ou `allied`, segundo as `faction_relations` da cena. A
  mesma facção conta como aliada.
- `include_caster` é falso por padrão.
- `max_targets` vale 16 por padrão, com teto de 32.

Formas: `sphere {radius}`, `cone {length, angle_degrees}`, `box {half_extents}`,
`ring {inner, outer, half_height}`, `line {length, radius}`, `capsule {length, radius}`. As
formas direcionais (cone, linha, cápsula e caixa) seguem a direção da seleção.

### Portadores (`carrier`)

| `kind` | Entrega |
|---|---|
| `instant` (padrão) | Na hora, aos alvos ou ao ponto da seleção |
| `ray {range, offset}` | Hitscan pela consulta física. Entrega ao primeiro ator ou superfície atingidos |
| `body {template, speed, offset, pitch_degrees, rope}` | Lança um corpo da mecânica (detalhes abaixo) |
| `assembly {assembly, speed, offset, pitch_degrees, tether}` | Lança uma Assembly da mecânica (lâmina, nunchaku). O impacto de qualquer parte é uma entrega. O `tether` prende uma parte ao socket do ator com um Link e pode ser recolhido por `reel`. Contrato em [links.md](links.md) |
| `volume {shape, every_ticks, pulses, filter}` | Volume parado no ponto, que pulsa sobre quem estiver dentro |
| `aura {shape, every_ticks, pulses, on_target, filter}` | Volume que acompanha o ator, ou o primeiro alvo com `on_target` |
| `chain {jumps, radius, falloff, delay_ticks, filter}` | Entrega ao primeiro alvo e salta para o próximo alvo novo mais próximo dentro de `radius`, a cada `delay_ticks`. A magnitude é multiplicada por `falloff` a cada salto |

O portador `body` lança um template de `mechanics.body_templates`: point ou rigid, com gravidade,
arrasto, quique, espoleta e tempo de vida, como o template definir.

- `speed` é um Value e pode ler `charge`.
- `pitch_degrees` levanta a mira, para arremessos em arco.
- `rope {template, length}` prende o corpo ao ator com uma corda da mecânica.
- Cada impacto do corpo é uma entrega. Os demais eventos dele disparam os estágios filhos
  armados para esses eventos.
- O corpo tem id `pg{execução}.{estágio}.{run}.0`, e a corda `{corpo}.rope`. Os dois aparecem em
  `mechanics inspect` e nos eventos da mecânica.

### Efeitos (`effects`)

| `kind` | Ação |
|---|---|
| `influence {components}` | Um pacote de influência por alvo (componentes como em [influence.md](influence.md)) |
| `impulse {strength, direction}` | Impulso em corpos dinâmicos. `direction` é `away` (padrão), `along` ou `up` |
| `reel {stage, speed}` | Recolhe a corda do corpo, ou o tether da Assembly, lançado pelo estágio indicado, na mesma execução |
| `signal {name}` | Evento nomeado: dispara os estágios `event {name}` armados na mesma execução e aparece em `events` |

Os pacotes de influência carregam:

- `cause: ability`;
- `causer`: o corpo que entregou (`body:<id>`) ou o ator;
- `instigator`: o ator.

Eles passam pelo pipeline inteiro (emissor, interface, recepção e camadas) e geram recibos em
`influence receipts`.

### Contexto de valores

Todo `Value` de custo, velocidade, efeito ou condição é avaliado com os atributos do ator e mais
três nomes de contexto:

| Nome | Valor |
|---|---|
| `charge` | Fração de carga da execução (0..1). Zero fora de `hold` |
| `magnitude` | Multiplicador da entrega. 1 normalmente, reduzido por `falloff` nos saltos de uma corrente |
| `previous` | Soma das unidades efetivamente aplicadas pela entrega do pai, depois de resistências e camadas |

Quando a entrega vem de um corpo, o contexto também traz `mass`, `relative_speed` e
`kinetic_energy`.

O roubo de vida, por exemplo, é um estágio `after` que cura o ator em `previous × 0,5`: ele
devolve metade do dano que de fato entrou, não do dano pedido.

A versão 6 acrescenta distância e altura do acerto, e a versão 24 acrescenta ângulo, vida e
velocidade (ver [Leituras de combate](#leituras-de-combate--marco-28-versão-24)).

## Execução e tick

O passo dos programas roda logo depois do passo de influência, no começo do tick, nesta ordem:

1. eventos da mecânica dos corpos dos programas (impacto, meio, espoleta, parada, remoção);
2. pedidos (`activate`, `release`, `cancel`);
3. temporizadores: soltura automática, pulsos de canal e alternância, fim de janela de recast e
   condições;
4. pulsos de volumes e auras, e saltos de correntes;
5. remoção das execuções sem estágio vivo, sem escuta armada e fora de qualquer modo.

O orçamento impede programas descontrolados. Passar de `max_depth`, `max_live` ou `max_runs`
emite `budget_exceeded` e não dispara o estágio. Há também tetos globais:

- 1024 execuções, passivas incluídas;
- 2048 estágios vivos, e até 256 por programa (`max_live`);
- 1024 disparos por tick;
- 2048 status vivos e 256 movimentos;
- 1024 concessões no documento;
- 1024 eventos guardados.

Esses tetos subiram no Marco 18; antes eram 64 execuções, 256 estágios, 256 disparos e 256
status.

## Registro

Tudo que o documento nomeia é registrável. `Shape`, `Carrier` e `Effect` têm a variante
`custom {name, params}`. O nome é procurado no registro, e os parâmetros vão sem a tag para o
`compile` da peça. As peças nativas usam as mesmas chamadas:

```rust
ignis_engine::programs::registry::register(|r| {
    r.shapes.insert("losango".into(), Arc::new(MinhaForma));
    r.carriers.insert("teleporte".into(), Arc::new(MeuPortador));
    r.effects.insert("marcar".into(), Arc::new(MeuEfeito));
});
```

As três peças são traits:

- **Forma (`ShapeKind`):** compila para `contains(centro, direção, ponto)`.
- **Portador (`CarrierKind`):** compila contra a cena, para validar templates. Ele `launch`a
  num `World`, que oferece posição, atores, atitude, raycast e arremesso. O resultado traz as
  entregas imediatas, os corpos e o que fica vivo (pulsos ou corrente).
- **Efeito (`EffectKind`):** compila contra a cena, para validar naturezas e barras. Ele produz
  `Action`s primitivas: influência, impulso, recolher e sinal.

`programs inspect` lista os nomes registrados.

## Fontes, status e deslocamento — Marco 5 (versão 2)

O documento `version: 2` acrescenta cinco listas opcionais. Um documento versão 1 continua
válido; usar qualquer peça nova exige `version: 2`.

| Campo | Conteúdo |
|---|---|
| `sources` | Até 64 fontes `{id, kind, programs, params, patches}`. `kind` é um rótulo livre (`weapon`, `talent`, `form`, `item`…) |
| `patches` | Até 64 patches de talento `{id, program, ops}` |
| `statuses` | Até 64 status |
| `objects` | `[{object: {kind: template\|assembly\|entity, id}, source}]`: o que um objeto segurado concede |
| `loadouts` | `[{entity, slots: {slot: source}}]`: equipamento inicial, até 4096 (um por ator) |

### Fonte, Grant e loadout

O loadout de um ator é a lista do que ele pode ativar agora, com a origem de cada concessão:

1. formas ativas (`status:<id>`), que substituem todo o resto enquanto duram;
2. fontes de outros status (`status:<id>`);
3. objetos segurados (`held:<objeto>`): o `grab` da mecânica concede as fontes do template, da
   Assembly ou da entidade segurada, e o `drop` tira;
4. slots equipados (`slot:<slot>`);
5. `grants` do personagem (`character`).

Trocar de arma é `equip {actor, slot, source}` (sem `source` esvazia o slot). O evento
`activated` traz `source` e, em `reason`, a origem da concessão. Pedir um programa que o
loadout não concede é recusado na hora (`not granted`).

### Conjunto de parâmetros

`params` de uma fonte injeta números no programa que ela concede:

| Campo | Efeito |
|---|---|
| `values` | Lidos por `{"kind":"param","name":…,"default":…}` em qualquer valor do programa |
| `natures` | Um componente com `natures_param: "tipo"` usa as naturezas da fonte |
| `cooldown_ticks`, `range` | Substituem a recarga e o alcance do programa |

Na demo, `golpe` é um só programa: a espada traz `dano 12` de `corte` com recarga 30, e o
machado traz `dano 22` de `corte + impacto` com recarga 60.

### Patch de talento

Um patch muda parâmetros ou estágios de outro programa. Cada operação é
`{stage?, path, op: set|add|multiply|append, value}`:

- `path` é um JSON Pointer; com `stage`, é relativo ao estágio;
- `set` troca ou insere, `add` e `multiply` somam ou multiplicam números (ou embrulham um
  valor em soma ou produto), e `append` acrescenta a uma lista;
- o patch não pode trocar o `id` do programa, e cada patch sozinho precisa produzir um programa
  válido.

Os patches valem quando uma fonte ativa do ator os lista (um talento num slot, um status, uma
forma). O runtime monta e compila uma **variante** por combinação de programa e patches, uma vez
(até 64 variantes). O `activated` traz `stage: "patches:…"`.

### Status

| Campo | Efeito |
|---|---|
| `tags` | Usadas por imunidade, `dispel` e requisitos |
| `duration_ticks` | Duração; `apply_status`/efeito `status` podem trocar com `ticks` |
| `stacking` | `refresh` (padrão), `stack {max}` ou `ignore` |
| `modifiers` | `[{attribute, add, multiply}]` sobre os atributos de influência, por pilha |
| `blocks` | `all` (atordoar: bloqueia tudo, cancela execuções e movimentos), `program_tags` (silêncio), `movement` (raiz) |
| `speed_multiplier` | Lentidão: fator na velocidade de jogador e NPC |
| `immune_tags` | Recusa status com essas tags (`status_refused`, `reason: immune:<id>`) |
| `pulse` | `{every_ticks, components}`: influência periódica, vezes as pilhas, com recibo |
| `sources` | Fontes que o status concede enquanto dura |
| `form` | `{size, color, replace_loadout, collider}`: metamorfose |
| `tint` | Cor de desenho enquanto dura |

Um programa pode exigir status com `requires {status_tags, without_tags}`. A recusa vem como
`rejected` com `blocked:<status>` ou `requirement`.

### Efeitos novos

| Efeito | Ação |
|---|---|
| `status {status, ticks?}` | Aplica um status aos alvos, com o ator como instigador |
| `dispel {tags}` | Remove dos alvos os status com alguma dessas tags |
| `displace {who: caster\|targets, motion}` | Move o ator ou os alvos |

`motion` pode ser:

- `teleport {distance?, max_drop}`: vai ao ponto (ou `distance` na direção). O destino precisa
  ter chão até `max_drop` metros abaixo e não sobrepor nada; senão, recua pelo caminho até achar
  um lugar válido;
- `dash {heading: along|away|towards|to_caster, distance, ticks}`: movimento forçado. `away` é
  empurrar e `to_caster` é puxar. Vale para jogador, NPCs (corpos dinâmicos guiados por
  velocidade) e controladores de personagem, que param em obstáculos;
- `swap`: troca o ator de lugar com o primeiro alvo.

Cada movimento emite `displaced` (`actor` é quem se move, `value` é a distância e `reason` é o
tipo). Durante o movimento o ator não anda por conta própria.

### Metamorfose

Uma `form` troca, enquanto o status dura:

- o desenho (tamanho e cor da caixa, com a base no chão);
- os atributos (`modifiers`);
- o loadout (`replace_loadout`, padrão `true`: só as fontes da forma concedem).

Ao terminar (expirar ou `dispel`), tudo volta. Sem `collider`, a forma não troca o colisor; veja
[Colisor da forma](#colisor-da-forma--marco-19-versão-14).

## Jogador, percepção e decisão — Marco 6 (versão 3)

A versão 3 prepara os programas para o jogador e para a IA dos NPCs. Os conceitos vêm de
[design/npc-ability-concepts.md](design/npc-ability-concepts.md). Os NPCs ainda **não** leem
nada disto: sensores e políticas passam a usar estas peças na migração (item 7 da
[fila](design/abilities-work-queue.md)). Usar qualquer campo novo exige `version: 3`.

### Slots do jogador

`controls: [{entity, slots: [programa]}]` liga até 10 programas às teclas. Sem `controls`, a ordem
do loadout vale como slots.

`use {actor, slot, release?, cursor?}` é o que a janela manda. Ele vira a ativação resolvida, que
é a que fica gravada no replay:

- o alvo é a seleção atual, quando o estágio raiz seleciona `target`;
- o ponto é o cursor no plano da altura do ator, ou, sem cursor, a frente da câmera até o alcance
  (no máximo 10 m);
- a direção vai do ator ao ponto, ou segue a frente da câmera;
- `release` solta um programa `hold`.

`stop {actor}` cancela tudo o que está vivo do ator.

Na janela, as teclas 1–6 usam os slots (soltar a tecla solta) e X para tudo. Isso vale só quando o
jogador não tem habilidade plana naquela tecla; o caminho antigo continua igual.

### Estímulos

Um estímulo é `{sound?: {radius}, sight?: {radius, ticks, reveals}}`:

- o **som** é anônimo: diz um ponto, não quem fez;
- a **visão** dura `ticks` e exige linha de visão até o ponto; `reveals` permite que quem vê saiba
  quem emitiu (um clarão de cano), senão só o ponto.

Onde nasce:

| Onde | Quando e onde |
|---|---|
| `stage.stimulus` | Quando o estágio dispara: no lançador, se é raiz (o som do cast), ou no ponto da seleção, se é armado |
| Efeito `stimulus` | No ponto da entrega (impacto, explosão) |
| `status.stimulus` | No portador, quando aplicado |

A fila guarda até 1024 estímulos, com cota de 16 por fonte e tick (como os ruídos das
habilidades). `stimuli {after}` a lê. Um som a até 2 m do emissor é multiplicado pelo
`sound_emitted` da percepção dele (furtividade); uma explosão longe não.

### Decisão e evidência

`decision {roles, expects, evidence}` diz para que o programa serve, o que se espera dele e que
conhecimento um decisor automático precisa para escolher alvo:

- `evidence` pode ser `vision_current` (padrão, a regra das habilidades planas), `memory`,
  `sound`, `report` ou `self_only`;
- o jogador mira livre; quem aplica a evidência é a política do NPC.

`sheet {actor, program}` devolve a **ficha de decisão** sem mudar nada:

- o programa efetivo, depois dos parâmetros da fonte e dos patches;
- alcance e custos com nível e `affordable`;
- recarga, cargas e bloqueio;
- `usable`;
- `roles`, `expects`, `evidence`, `cast_movement` e `interruptible`;
- os estágios com os valores avaliados (naturezas e quantidades).

`activate` aceita `aim {kind, actor?, tick?}`, a origem da mira (`cursor`, `selection`, `vision`,
`memory`, `sound`, `report` ou `script`). Ela fica na execução e no evento `activated`.

### Cast e interrupção

- `cast_movement`, durante `hold` e `channel`, pode ser:
  - `free` (padrão);
  - `interrupt {speed_tolerance}`: andar acima da tolerância cancela, com `reason: moved`;
  - `lock`: o lançador não anda.
- `interruptible` tem padrão `true`.
- O efeito `interrupt` para o `hold` ou `channel` dos alvos (`cancelled`,
  `interrupted:<quem>`). Num programa não interrompível, ele registra `rejected`
  `protected_from:<quem>`.

### Percepção em status

`status.perception {seen_range, recognition, sight_range, hearing_range, sound_emitted}` são
multiplicadores (1 = igual, 0..10) que se combinam entre os status do portador:

- invisibilidade e camuflagem: `seen_range` e `recognition`;
- cegueira e surdez: `sight_range` e `hearing_range`;
- furtividade: `sound_emitted`.

`perception {actor}` mostra o efeito combinado.

### Demo

[`examples/program-controls.scene.json`](../examples/program-controls.scene.json) tem o jogador
com cinco slots:

1. bola de fogo, com som de cast e explosão com som e clarão;
2. meditar, canal que andar cancela;
3. clarão: granada de luz que cega (`sight_range` 0);
4. furtividade: os próprios sons a 25%;
5. chute que interrompe.

Também tem um xamã com um ritual interrompível e um guardião com um ritual que não é interrompível
e trava o movimento.

`python3 scripts/show_demo.py controls` roda a demo. Na janela, as teclas 1–5 fazem o mesmo.

## Golpes e projéteis — Marco 7 (versão 4)

Usar qualquer campo desta seção exige `version: 4`.

### Varredura (`sweep`)

O portador `sweep` leva um volume por um caminho durante uma janela de ticks: `start_ticks` e
`end_ticks`, contados do disparo do estágio, até 600. É o golpe de uma lâmina entre os dois eventos
da animação.

A cada tick, o volume vai do ponto anterior ao atual: um segmento com `radius`, medido até o centro
das entidades. Cada alvo é atingido no máximo uma vez, com recibo. O `filter` vale como nas
consultas.

| `path` | Onde está o volume |
|---|---|
| `arc {from_degrees, to_degrees, reach, height?}` | Arco ao redor do lançador, relativo à mira congelada no disparo (positivo gira de +Z para +X) |
| `socket {name}` | Socket do lançador (a mão), girado com a mira |
| `body {id}` | Um corpo de mecânica, como a peça de uma Assembly (a cabeça do nunchaku): o golpe acompanha a física |

A simulação ainda não tem ossos nem marcadores de animação. Por isso a janela é declarada em ticks,
e `socket` e `body` substituem o osso. Quando os clipes tiverem eventos, eles poderão preencher a
mesma janela.

### Projéteis

O portador `body` ganhou:

- `count` (1..16) e `spread_degrees` (0..360): disparos múltiplos distribuídos em leque ao redor da
  mira, com IDs `<run>.0`, `<run>.1` e assim por diante;
- `guidance`, só para modelos `point`:
  - `homing {to: target|point, turn_degrees_per_second}`: curva limitada para o primeiro alvo da
    seleção (congelado no lançamento e seguido) ou para o ponto;
  - `pierce`: atravessa até N entidades;
  - `bounce` e `restitution`: quica em até N superfícies;
  - `return_after_ticks`: volta ao lançador depois de N ticks, ou ao bater numa parede, e some ao
    chegar;
  - cada entidade é atingida uma vez só, também na volta;
- `flight_stimulus {stimulus, every_ticks}`: estímulo na posição de cada corpo durante o voo (o
  zumbido, o rastro luminoso), com origem `<programa>.<estágio>.flight`;
- `impact_stimulus`: estímulo em cada impacto, com origem `.impact`.

Cada impacto continua sendo uma entrega do estágio. O voo guiado fica no estado da mecânica e entra
no checkpoint, no save portátil e no replay.

### Demo

[`examples/program-flight.scene.json`](../examples/program-flight.scene.json): espada em arco, soco
no socket, flecha que perfura dois, orbe teleguiado, ricochete na parede, bumerangue e leque de cinco.
Roda com `python3 scripts/show_demo.py flight`.

## Programas automáticos — Marco 8 (versão 5)

Usar qualquer campo desta seção exige `version: 5`.

### Passivas

`activation: {kind: passive, pulse_ticks?}`:

- roda sozinha enquanto o programa está no loadout do ator (concessão, fonte ou status);
- os estágios `start` rodam uma vez, e de novo se o programa for concedido outra vez;
- com `pulse_ticks`, os estágios `pulse` rodam a cada N ticks;
- perder a concessão cancela com `reason: revoked`;
- `activate` à mão é recusado com `automatic`.

### Reações e procs

`activation: {kind: reaction}` mais `reaction {on, chance}`. Os estágios `start` rodam quando o
evento acontece ao portador:

| `on` | Evento | Alvo da reação |
|---|---|---|
| `received {polarity?, natures?, min_amount?}` | O portador recebeu influência (dano por padrão), somando o aplicado nas naturezas pedidas (prefixo: `fogo` cobre `fogo.brasa`) | Quem instigou |
| `dealt {…}` | O portador instigou influência: o proc ao acertar | Quem foi atingido |
| `status {status?, tags?, role: target\|instigator}` | Um status aplicado ao portador, ou por ele | A outra parte |
| `entered_medium {tags?}`, `left_medium {tags?}` | O centro do portador entrou ou saiu de um meio da mecânica | — |

Regras:

- **Chance:** `chance` (0..1) é sorteada de forma determinística a partir do tick, do portador, do
  programa, da outra parte e do evento. Replays e saves sorteiam igual.
- **Regras normais:** a reação segue recarga, custos, alcance e bloqueios.
- **Atraso:** a reação começa no tick seguinte ao evento.
- **Limite por tick:**
  - uma reação por portador e programa;
  - até 32 reações e listeners por tick na cena toda.
- **Cadeia:** cada ativação guarda a sua cadeia (0 à mão, 1 numa reação, 2 numa reação a uma
  reação). O que uma cadeia 2 causar não dispara nada.
- **Contagem:** o que passa do limite ou da cadeia é contado em `dropped.reactions`.

### Marcas

`status.mark {share: instigator|allies}` revela o portador a quem aplicou o status, ou também aos
aliados dele. É evidência rotulada `mark`, nunca onisciência.

- `marks {observer}` lista o que o observador vê assim: entidade, status, quem marcou, posição e
  `until`.
- O filtro das consultas ganhou `status` e `status_by_caster`. Uma chuva de flechas só nos marcados
  por quem lança é `{status: "marcado", status_by_caster: true}`.
- `decision.evidence` aceita `mark`.

### Listeners de dados

`listeners: [{id, signal, from_program?, program, actor}]`: o efeito `signal` com esse nome, de
qualquer execução, inicia `program` no tick seguinte.

- `actor` é `emitter` (padrão), `target` (o primeiro alvo da entrega) ou `entity {id}`.
- O listener é a autoridade: o programa roda mesmo sem concessão (`reason: listener`).
- Segue o mesmo limite e a mesma cadeia das reações.
- Os tipos de mira `passive`, `reaction` e `listener` são do runtime; `activate` pelo MCP não pode
  usá-los.

### Demo

[`examples/program-reactions.scene.json`](../examples/program-reactions.scene.json) mostra:

- regeneração passiva;
- espinhos no jogador e no orc: a troca para na cadeia 2;
- proc de sangramento com 50% de chance;
- `encharcar` ao entrar no lago;
- `marcar` mais a chuva de flechas só nos marcados;
- o apito, cujo sinal deixa o guarda alerta.

Roda com `python3 scripts/show_demo.py reactions`.

## Valores mais ricos — Marco 9 (versão 6)

Usar qualquer coisa desta seção num programa ou status exige `version: 6`. Os documentos de
influência recusam esses valores, porque não têm execução nem geometria.

### Valores novos

| Valor | O que faz |
|---|---|
| `curve {input, points: [[x, y], …]}` | Curva linear por partes, de 2 a 16 pontos com x crescente, plana além das pontas |
| `random {min, max}` | Uniforme em `min..max`, sorteado pelo fluxo da execução |
| `chance {chance, then, otherwise}` | `then` com a probabilidade `chance` (um valor, como um atributo `critico`), senão `otherwise`: o crítico |
| `context caster_distance` | Metros do lançador ao alvo |
| `context point_distance` | Metros do ponto da entrega (o centro da explosão) ao alvo |
| `context hit_height` | Onde, na altura do alvo, o ponto da entrega está: 0 nos pés e 1 no topo |

Exemplos:

- queda por distância: `curve(caster_distance)`;
- queda de explosão: `curve(point_distance)`;
- zona do corpo, como o tiro na cabeça: `curve(hit_height)`, com degrau perto de 0,85. Para zonas
  já ligadas às naturezas, a influência também tem o fator de interface `zone`.

Fora da entrega, as distâncias valem 0 e a altura vale 0,5. Isso vale nos custos, nas condições,
na ficha e nos pulsos de status. Nesses lugares, `random` vale o ponto médio e `chance` vale
`otherwise`.

### Fluxo aleatório por execução

Cada ativação grava uma semente: um hash do ator, do programa, do tick e do número da execução. Ela
aparece em `seed` no evento `activated` e em `inspect`. O estado do fluxo vive na execução, então
checkpoint, save portátil e replay sorteiam igual.

O fluxo é usado por:

- `random` e `chance`;
- `scatter_degrees` (0..45) do portador `body`: um desvio aleatório num cone, por corpo (a
  dispersão de uma rajada).

### Armadura e penetração

A recepção da influência (documento de influência versão 2) ganhou
`armor {armor, penetration?, scale = 100}`.

- A armadura é o atributo `armor` do perfil do alvo, menos o atributo `penetration` do perfil de
  quem instigou (ou do causador).
- O pacote mantém `scale / (scale + armadura)` da quantidade.
- Com armadura 100 e penetração 50, sobram 2/3.

### Demo

[`examples/program-values.scene.json`](../examples/program-values.scene.json) mostra:

- crítico de 30% vindo de um atributo;
- dano entre 8 e 12;
- tiro com queda, perto e longe;
- granada com queda do centro à borda;
- tiro na cabeça contra tiro no corpo;
- rajada com dispersão;
- tiro perfurante contra um alvo blindado, com e sem penetração.

Roda com `python3 scripts/show_demo.py values`.

## Corpo a corpo — Marco 10 (versão 7)

Combos, defesas e reações a barra zerada exigem `version: 7`.

### Combos

`activation {kind: combo, window_ticks, steps}`, com `steps` de 2 a 8:

- o primeiro aperto paga a recarga e dispara os estágios `start`;
- cada aperto dentro de `window_ticks` do anterior dispara os estágios `when {kind: combo, step}`
  do passo seguinte (e os `recast`), pagando os custos da fase `recast`;
- um aperto pode trazer alvo, ponto ou direção novos, que valem para os passos seguintes;
- depois do último passo, ou quando a janela fecha, o próximo aperto recomeça;
- um ator bloqueado por status (atordoado) perde o resto do combo.

`inspect` mostra o modo `combo {step, until}`.

### Defesas

Um status ganha `defense {kind, natures?, against_tags?, reduce, posture?, riposte_status?, consume}`.
A janela é a duração do status. Um programa que aplica o status no próprio lançador (`select:
caster`) é o botão de defesa.

| `kind` | Efeito sobre a influência que subtrai |
|---|---|
| `block` | Reduz em `reduce` (0..1). A parte parada, vezes `posture.factor`, vira um pacote da natureza `posture.nature` contra a barra `posture.bar` do defensor |
| `parry` | Para tudo e aplica `riposte_status` (por exemplo, atordoado) ao atacante |
| `evade` | Para tudo: os i-frames |

Detalhes:

- `natures` restringe às naturezas listadas e às suas descendentes; vazio vale para todas;
- `against_tags` restringe a programas com uma dessas tags;
- `consume` remove o status depois da primeira defesa;
- só vale para a influência entregue por programas; status e influência direta não passam por ela;
- vale a defesa ativa mais antiga do alvo.

Cada defesa gera o evento `defended`: `actor` é o atacante, `targets` é o defensor, `reason` é
`blocked`, `parried` ou `evaded` e `value` é a quantidade parada.

### Postura

A postura é uma barra comum da influência (por exemplo `equilibrio`, com capacidade). A reação
nova `on {kind: bar_zeroed, bar?}` dispara quando uma barra do portador chega a zero, e o alvo dela
é quem causou. Um programa `reaction` com esse gatilho aplica o atordoamento ao portador: a postura
quebrada.

### Demo

[`examples/program-melee.scene.json`](../examples/program-melee.scene.json) mostra:

- combo de três passos: 10, 14 e 25;
- escudo que segura 80%, com o equilíbrio caindo até quebrar e atordoar;
- aparo que atordoa o atacante e corta o combo;
- esquiva com i-frames e o golpe que acerta depois da janela.

Roda com `python3 scripts/show_demo.py melee`.

## Tiro — Marco 11 (versão 8)

A versão 8 acrescenta duas peças. O resto do tiro se monta com o que já existe.

| Peça | Como |
|---|---|
| Cadência e tiro automático | `channel {pulse_ticks}`: segurar atira a cada pulso; soltar (`release`) para |
| Pente e reserva | Duas barras próprias da influência (`pente`, `municao`); cada tiro custa 1 do pente nas fases `start` e `pulse`, e o canal para com `cost` quando o pente acaba |
| Recarga | Efeito novo `transfer {from, to, amount?}` num programa com tempo, mais um status que bloqueia a tag dos tiros enquanto dura |
| Recuo | Status empilhável que soma num atributo (`recuo`) a cada tiro e chuta a câmera (`kick`, versão 22) |
| Mira (ADS) | Programa `toggle` que renova um status: multiplica um atributo (`mira`) e reduz a velocidade |
| Dispersão | Novo `scatter` (valor, em graus) no portador `body`, somado a `scatter_degrees`, lido a cada disparo |

### `transfer`

`transfer {from, to, amount?}` move unidades entre duas barras de cada alvo:

- move no máximo `amount` (sem `amount`, tudo o que couber);
- nunca passa da capacidade da barra que recebe;
- nunca tira mais do que a barra de origem tem;
- escreve direto nas barras, como um custo: só gera `bar_changed`, sem recibo.

### `kick` (versão 22)

`kick {pitch_degrees = 0, yaw_degrees = 0, yaw_spread = 0, recovery_ticks = 8}` num status chuta
a visão do alvo a cada aplicação:

- soma `pitch_degrees` (para cima) e `yaw_degrees` (para a direita);
- soma também um yaw sorteado em ±`yaw_spread`. O sorteio usa o tick e o ator, então é
  determinístico;
- o chute volta a zero com meia-vida de `recovery_ticks`;
- os limites são ±30° por chute, ±60° acumulados e 1..600 ticks de recuperação.

A câmera do jogador (`set_player_view`) soma o chute ao pitch e ao yaw. Uma mira `camera` que lê
essa visão no disparo seguinte sobe junto. O chute aparece em `kick` no `hud` e em `kicks` no
`inspect`, e checkpoint, save portátil e replay guardam o chute. Num cliente de multiplayer, a
câmera é do cliente: ele lê `kick` no HUD do dono.

### `scatter`

O desvio é sorteado pelo fluxo da execução, num cone de `scatter_degrees + scatter` (limitado a 45°).
Na demo, `scatter` vale `(dispersao + recuo) × mira`.

### Demo

[`examples/program-shooting.scene.json`](../examples/program-shooting.scene.json) mostra:

- rajada de 10 tiros/s;
- o pente de 30 acabando;
- a recarga de 1,5 s, que tira da reserva e bloqueia os tiros enquanto dura;
- o recuo abrindo a dispersão e subindo a câmera em primeira pessoa;
- a mira estreitando a dispersão.

Medi pelo MCP o desvio médio de cinco balas:

| | Primeiras balas | Últimas balas |
|---|---|---|
| Sem mira | 0,9° | 4,4° |
| Mirando | 0,4° | 1,0° |

Roda com `python3 scripts/show_demo.py shooting`.

## Invocações, muros e armadilhas — Marco 12 (versão 9)

### Invocação

O efeito `summon {template, count = 1, ticks, limit = 0}` cria `count` atores de um template de NPC
da cena (`npc_templates`) em volta do ponto da entrega:

- os atores nascem no chão do lançador e ficam do lado dele (a facção do lançador);
- quando um lugar está ocupado, a engine tenta anéis mais largos;
- usam a capacidade de NPCs da cena;
- saem quando o tempo acaba (`expired`), quando morrem (`died`) ou quando o lançador morre
  (`owner_gone`);
- com `limit`, invocações além do limite do mesmo programa e lançador tiram as mais antigas
  (`limit`).

Eventos:

- `summoned`: `targets` são os atores novos;
- `dismissed`: `reason` diz por que o ator saiu;
- `rejected` com `summon:<motivo>`: quando nenhum lugar serviu ou a capacidade acabou.

As invocações são salvas no checkpoint e no save portátil, com a facção.

#### Ordens do dono

`order {actor, order, summon?}` passa uma ordem às invocações vivas do ator, ou só a `summon`,
a partir do tick seguinte:

- `{kind: follow}`: ficar a até 2,5 m do dono;
- `{kind: stay}`: segurar o lugar onde a ordem as encontrou;
- `{kind: attack, target}`: a invocação sempre sabe onde o alvo está, como uma marca. Os objetivos
  dela (tática, `use_program`) cuidam do ataque e, quando está parada, ela vai até o alvo. Quando o
  alvo morre ou some, a ordem volta a ser `follow`;
- `{kind: free}`: os objetivos dela decidem, como antes da primeira ordem.

As ordens de seguir e ficar se sobrepõem ao destino que os objetivos escolheram. O evento
`ordered` traz a ordem em `stage`, o alvo em `reason` e as invocações em `targets`. A ordem aparece
em `summons` no `inspect` e vai para o checkpoint, o save portátil e o replay. A demo `summons`
manda os lobos seguirem e depois atacarem o orc.

Para levar barras e perfil, o documento de influência (versão 3) aceita
`holder {subject: {kind: template, id}}`. Todo ator que nasce desse template, por gerador ou por
invocação, recebe o perfil quando aparece.

### Muro

O portador `body` aceita `fixed: true`: o corpo nasce fixo, virado para a mira, e só vale para
templates rígidos, um corpo e sem corda. O `lifetime_ticks` do template é a duração do muro. O
muro bloqueia corpos e projéteis.

### Armadilha

O portador `volume` aceita `trap {arm_checks, uses = 1}`:

- o volume verifica a cada `every_ticks`, por `pulses` verificações;
- as primeiras `arm_checks` verificações só armam;
- depois disso, entrega apenas quando há alguém que o filtro aceita dentro;
- cada entrega gasta um uso, e sem usos a armadilha some.

Com `relation: hostile`, os aliados e as invocações do lançador passam por cima sem disparar.

### Demo

[`examples/program-summons.scene.json`](../examples/program-summons.scene.json) mostra:

- dois lobos invocados, com o limite de 3 tirando o mais antigo;
- um muro que segura a flecha do orc e some depois de 5 s;
- uma armadilha que pega o orc quando ele avança;
- uma armadilha embaixo de um orc parado, que só dispara depois de armar;
- os lobos indo embora quando o tempo acaba.

Roda com `python3 scripts/show_demo.py summons`.

## Mundo reativo — Marco 13 (versão 10)

### Campos

Um campo é um cilindro em pé no mundo, com tags: fogo, água, fumaça, óleo, grama.

`fields [{id, tags, radius, height = 2, ticks = 0, status?, every_ticks = 15, color, blocks_vision = false}]`:

- `ticks` é a duração; com 0, o campo dura até uma regra tirá-lo;
- a cada `every_ticks`, `status` é aplicado (renovado) a todo ator dentro;
- `blocks_vision` (versão 19): a visão dos NPCs não atravessa o cilindro. Um guarda deixa de ver
  quem está atrás da fumaça e não percebe clarões além dela; quando o campo acaba, volta a ver.
  Ouvir, marcas e o que já está na memória continuam valendo. A demo é `show_demo.py smoke`
  (`examples/program-smoke.scene.json`).

O status leva o efeito:

- dano por pulso: queimando;
- `perception`: fumaça que cega e esconde;
- `speed_multiplier`: lama;
- e o que mais um status já faz.

Há três formas de criar um campo:

- o efeito `field {field, ticks?}` cria o campo no ponto da entrega, por exemplo no impacto de uma
  bola de fogo;
- `placed_fields [{field, position}]` cria os campos com que a cena começa;
- uma regra pode criar campos.

Vivos ao mesmo tempo: até 256. Os excedentes são contados em `dropped.fields`.

### Regras

`field_rules [{a, b, after_ticks, remove_a, remove_b, b_becomes?, create?}]` vale quando um campo
com a tag `a` encosta em outro com a tag `b` por `after_ticks`. `b` também pode ser um meio da
mecânica com essa tag, como o lago `agua`.

| Regra | Efeito |
|---|---|
| `fogo + grama`, `b_becomes: fogo` | O fogo alastra de touceira em touceira |
| `fogo + agua`, `remove_a`, `create: vapor` | A água apaga o fogo e sobe vapor |

As regras rodam na ordem do documento, e os campos na ordem de criação. Um campo que saiu não
participa de mais nada no mesmo tick.

### Eventos e inspeção

- `field_created` e `field_removed`: `stage` é o campo, `reason` é `placed`, `effect`, `expired`
  ou as tags da regra (`fogo+grama`), `point` é onde e `value` é o id.
- `inspect` lista `fields` e `summons`.
- Os campos são desenhados como placas da sua cor.
- Checkpoint, save portátil e replay guardam os campos e os encostos em andamento.

### Demo

[`examples/program-fields.scene.json`](../examples/program-fields.scene.json) mostra:

- uma bola de fogo que acende uma fileira de grama, com o fogo andando até o lago, queimando o orc
  no caminho e virando vapor na água;
- uma bomba de fumaça que deixa o vigia com 30% da visão e 25% da visibilidade;
- um balde que cria uma poça que apaga o fogo.

Roda com `python3 scripts/show_demo.py fields`.

## Movimento — Marco 14 (versão 11)

O efeito `displace` ganha quatro movimentos. Os três primeiros são trajetos: o motor põe o ator no
ponto do trajeto a cada tick, sem gravidade e sem o controle normal dele. Se o caminho estiver
ocupado, ele sobe até um metro para passar a beirada. Se ainda assim não couber, o trajeto acaba
ali e o ator cai.

| Movimento | O que faz |
|---|---|
| `pull {ticks, stop_distance = 1}` | Gancho: linha reta até ficar em pé no ponto de entrega, `stop_distance` antes dele. Com valor negativo, passa do ponto e sobe na beirada |
| `swing {ticks}` | Balanço: pêndulo sob o ponto de entrega (a âncora). Vai de onde o ator está, pelo fundo, até a mesma altura do outro lado, na direção da mira. Recusado (`swing_refused`) se a âncora não estiver acima |
| `ride {ticks, offset = [0,0,0], steer = false}` | Montaria: o ator vai sentado em cima do primeiro alvo, mais `offset`. Acaba com `release`, quando o tempo passa ou quando a montaria morre ou sai. Com `steer` (versão 21), a entrada do jogador montado guia a montaria na velocidade de NPC dela (`npc.speed`, ou 3 m/s), escalada pela razão corrida/caminhada do jogador; sem entrada, a montaria para |
| `release {}` | Encerra os movimentos de programa de quem se move: desmontar, soltar a corda, parar um avanço |

O status ganha `gravity_multiplier` (0..2, o menor vale), que escala a gravidade e a queda máxima
de quem o tem:

- 0 flutua;
- 0,15 plana;
- 1 é o normal.

O nado é um campo de água funda cujo status tem gravidade 0 e velocidade 0,6. O empuxo do meio
continua só para corpos da mecânica.

Os eventos `displaced` trazem `pull`, `swing`, `ride` e `release`, e o `inspect` lista os
`motions`. Checkpoint, save portátil e replay guardam os trajetos e a gravidade original dos
corpos.

[`examples/program-movement.scene.json`](../examples/program-movement.scene.json) mostra:

- o gancho subindo na plataforma;
- o balanço sob a viga cruzando o vão até a outra plataforma;
- o planar descendo devagar da borda (depois de 2 s ainda não desceu metade dos 4 m, que sem ele cai em menos de 1 s);
- a montaria indo junto no galope do cavalo;
- o campo do lago deixando quem entra nadando.

Roda com `python3 scripts/show_demo.py movement`.

## Itens, inventário e construir — Marco 15 (versão 12)

### Itens e inventário

- `items [{id, tags, stack = 1, source?}]`: o que se carrega. `stack` é quantos cabem numa pilha
  (1..9999). `source` é a fonte que fica ativa enquanto o item está equipado, como uma espada ou um
  fuzil.
- `inventories [{entity, capacity = 16, items [{item, count}], equipped {slot: item}}]`: o
  inventário inicial de cada ator. `capacity` conta pilhas (1..64). Um ator sem inventário ganha
  um de 16 pilhas quando recebe o primeiro item.
- Ao receber, o motor completa as pilhas que já existem e depois abre novas. O que não cabe se
  perde e vira o evento `item_lost` com `reason: full`.
- Ao tirar, o motor começa pela pilha mais nova. Um item que acaba sai dos slots em que estava
  equipado e a fonte dele deixa de valer.

### Custos, dar e construir

- `consumes [{phase = start, item, count}]` no programa: itens que o conjurador gasta, tudo ou
  nada junto com os custos de barra (flechas, reagentes). Sem eles, a ativação é recusada com
  `missing_item <item>`.
- Efeito `give {item, count}`: põe itens no inventário de cada alvo (saque, coleta, criação).
- `structures [{id, template, cost, grid = 1, yaw_step_degrees = 90}]` e efeito
  `build {structure}`: põe um corpo fixo da mecânica no ponto de entrega, em pé sobre ele, alinhado
  à grade e virado para a mira em passos de `yaw_step_degrees`. O custo sai do inventário do
  conjurador. Recusas:
  - `build:occupied`: o lugar está ocupado;
  - `build:missing_item <item>`: falta material.

### Operações e eventos

- `inventory {actor}`: pilhas e itens equipados.
- `give {actor, item, count}`: uma regra do jogo que dá itens, ou tira com contagem negativa.
- `equip_item {actor, slot, item?}`: equipa um item carregado que tenha fonte; sem `item`,
  esvazia o slot. Recusas: `equip:not_carried` e `equip:no_source`.
- Eventos `item_gained` e `item_lost`: `stage` é o item, `value` é a quantidade e `reason` é
  `give`, `consume`, `build`, `operation` ou `full`.
- Evento `built`: `stage` é a estrutura e `reason` é o id do corpo (`estrutura:<id>:<n>`).

### Itens soltos no mundo (versão 20)

- `world` no item é o template de corpo da mecânica do item caído. Sem ele, o item não pode ser
  largado.
- `drop {actor, item, count = 1}`: tira a quantidade do inventário e lança um corpo `solto.<n>`
  de leve à frente do ator. O corpo guarda o item e a quantidade. Recusa: `drop:missing`.
- `pick {actor, body?}`: pega o item solto até 2 m do ator, ou o corpo indicado; sem `body`, pega
  o mais perto. O que não cabe no inventário fica no chão com o resto da quantidade. Recusas:
  `pick:none_in_reach` e `pick:full`.
- Os eventos `item_lost` e `item_gained` saem com `reason` `drop` e `pick`.
- O `inspect` lista `loose [{body, item, count}]`.
- Se o corpo some por outro motivo (vida útil, explosão), o item some junto.
- A demo `items` larga três madeiras e pega de volta.
- O `inspect` lista `inventories`.
- Checkpoint, save portátil e replay guardam os inventários; as estruturas são corpos da mecânica
  e já são salvas.

[`examples/program-items.scene.json`](../examples/program-items.scene.json) mostra:

- a espada equipada dando o golpe (12 de corte);
- duas flechas que acabam, com a terceira recusada;
- o muro recusado por falta de madeira;
- a coleta de madeira na árvore;
- dois muros na grade, um deles girado 90°;
- um terceiro muro no mesmo lugar, recusado como ocupado.

Roda com `python3 scripts/show_demo.py items`.

## Apresentação — Marco 16 (versão 13)

### Deixas

`cues [{id, on {event, program?, stage?, status?, reason?}, at = point, particles?, scale = 1, sound?, animation?}]`
liga a apresentação aos eventos dos programas. Ela é só cosmética: não muda a simulação.

`on` diz quais eventos disparam a deixa: o tipo do evento, mais o programa, o estágio, o status e
o motivo, se forem dados. `at` diz onde ela toca:

- `point`: no ponto do evento, ou no ator quando o evento não tem ponto;
- `actor`: no ator do evento (nos eventos de status, quem o recebe);
- `targets`: em cada alvo, até 8.

| Campo | O que faz |
|---|---|
| `particles` | Toca uma fonte de partículas da cena (`particles.sources`) uma vez, a partir do tick do evento, com `scale`. O motor desenha a cena mais uma colocação por deixa tocando, e o `particles {inspect}` vê o mesmo conjunto |
| `sound` | Toca um som de `avatar_audio` como voz do ator, na posição da deixa. Sai no áudio do dispositivo e no `capture_npc_audio` |
| `animation` | Um rótulo para o cliente: um clipe, um tremor de câmera, um piscar no HUD |

O registro guarda as últimas 2048 deixas, e uma deixa que sai dele ainda tocando é contada como perdida. O host desenha as partículas de até 128 deixas ao mesmo tempo, as mais novas. Cada cliente remoto recebe as deixas perto dele, até 256 por quadro (veja [escala do multiplayer](design/escala-multiplayer.md#item-5-deixas-e-projéteis-por-interesse-14-de-dezembro-de-2026)).

### Operações

- `cues {after}`: as deixas tocadas com sequência maior que `after`, com o tick, o ator, a
  posição, até quando as partículas tocam, o evento de origem, as partículas, o som e o rótulo.
- `hud {actor}`: o que um HUD mostra, dado pela simulação:
  - barras com nível e capacidade;
  - programas que o ator pode usar, com origem, slot de controle, recarga que falta, recarga
    total, cargas, bloqueio, alcance (`range`) e os papéis da decisão (`roles`). Sem `controls`,
    o slot é a posição na ordem do loadout (espaços equipados, depois grants), a mesma que os NPCs
    usam;
  - status com acúmulos, tempo que falta, tags e cor;
  - inventário;
  - `kick`: o chute de visão do recuo, `[pitch, yaw]` em graus.
- `ui {op: hud, actor}` faz o documento de UI de jogo carregado virar o HUD desse ator sobre a
  viewport, com as ligações `hud.bar.*`, `hud.slot.*`, `hud.statuses` e `hud.inventory`
  ([contrato](game-ui.md#hud-from-the-programs-hud-read)). O exemplo é
  `examples/ui-hud.ignis-ui`.

Checkpoint, save portátil e replay guardam o registro das deixas. As partículas são refeitas a
partir dele no tick seguinte ao carregamento.

[`examples/program-cues.scene.json`](../examples/program-cues.scene.json) mostra uma bola de fogo
com:

- som de sopro e rótulo `lancar` ao sair;
- faíscas, estalo e `tremer_camera` no impacto;
- fumaça no orc enquanto ele queima;
- o rótulo `piscar_barra` quando a ativação é recusada por estar em recarga.

Roda com `python3 scripts/show_demo.py cues`.

## Painel no editor — Marco 17

### Operações por entrada

As operações editam uma entrada por vez. Valem com a cena pausada, como as outras edições de
cena, e entram no desfazer.

- `put {collection, value}`: insere ou troca a entrada com a mesma chave. A chave é `id`, ou
  `entity` em `grants`, `loadouts`, `controls` e `inventories`.
- `remove {collection, id}`: tira a entrada com essa chave.
- Antes de aplicar, o motor valida o documento inteiro contra a cena. Uma entrada nova que precisa
  de uma versão maior sobe a versão do documento. É recusado, por exemplo:
  - remover um status que um programa ainda usa;
  - criar uma deixa com partículas que a cena não tem.
- `check {document}`: valida um documento sem aplicar e devolve o primeiro problema.

As coleções são `programs`, `grants`, `sources`, `patches`, `statuses`, `loadouts`, `controls`,
`fields`, `items`, `inventories`, `structures` e `cues`.

### O painel

`open {open}` mostra ou esconde o painel **Habilidades** do editor, que também abre pela aba da
barra de cima.

- **Edição:** abas por coleção com a contagem, a lista de entradas e a entrada escolhida.
  - **Formulário** (padrão) edita a entrada campo a campo, com o formulário gerado do esquema do
    documento de programas, o mesmo que o MCP valida:
    - variantes (efeitos, seletores, ativação) viram listas de escolha;
    - campos opcionais entram com **+**;
    - listas ganham itens com **+ Adicionar item**.
  - **JSON** mostra o mesmo rascunho como texto. As duas abas editam o mesmo rascunho, e um JSON
    inválido manda o formulário pedir a correção.
  - **Aplicar** valida localmente contra a cena e manda `put`.
  - **Novo** começa de um modelo mínimo da coleção.
  - **Remover** manda `remove`.
- **Testar:** escolhe um ator e lê o mesmo `hud` do MCP: barras, programas com recarga e cargas,
  status e inventário. **Ativar** manda `activate`, mirando no ator selecionado na cena (ou à
  frente) e no ponto dele. Também mostra os últimos eventos do ator. A caixa **HUD da UI de
  jogo na viewport** manda `ui {op: hud}` para esse ator.

## Escala e perfil — Marco 18

### Perfil por tick

`inspect` traz `profile` e `live`.

- `profile.tick_us` dá o custo do passo de programas no último tick, a média e o pior tick.
- `profile.phases` dá o mesmo por fase: `statuses`, `summons`, `fields`, `mechanics_events`,
  `automatic`, `requests`, `timers_and_runs` e `cues`.
- `live` conta execuções, estágios, status, campos, invocações e movimentos vivos.

O perfil mede tempo de parede. Serve para diagnóstico, não é salvo e não entra no replay.

### O que mudou para escalar

- **Passivas:** o motor indexa as concessões passivas uma vez por tick. Só monta o equipamento
  completo de quem tem outras fontes (status com fontes ou forma, espaços equipados, objetos
  segurados).
- **Corpos:** o mapa de corpos que cada entrega de influência usa era montado com uma busca por
  corpo, e agora sai numa passada. Os atributos de um portador só procuram o próprio corpo.

### Medida

A cena `examples/program-scale.scene.json` tem 120 atores, 64 deles com uma aura passiva de
fogo e uma bola de fogo, em release:

| Situação | Antes | Depois |
| --- | --- | --- |
| Tick sem rajada | 44 µs | 32 µs |
| Média com rajadas de 64 bolas | 425 µs | 114 µs |
| Pior tick (64 impactos no mesmo tick) | 2,8 ms | 1,3 ms |

Antes da mudança, as 64 passivas ocupavam todas as execuções e as 216 ativações das rajadas
eram recusadas. Agora nenhuma é recusada.

## Colisor da forma — Marco 19 (versão 14)

### O que muda

`form.collider: true` faz o colisor do ator tomar o `size` da forma, além do desenho. O tamanho
vai de 0,1 a 4 m por eixo e precisa ser informado. Os pés ficam na mesma altura: o centro sobe
ou desce metade da diferença de altura.

### Espaço

- **Ao aplicar:** um status com forma que não cabe onde o ator está é recusado com o evento
  `status_refused` e o motivo `no_space`. Por exemplo, o urso dentro de um túnel baixo.
- **Ao terminar:** quando a forma expira ou é dissipada, o ator volta ao próprio tamanho só onde
  ele cabe. Um rato que entrou no túnel continua com o colisor de rato até sair, e então cresce.
- **Várias formas:** a forma com colisor aplicada por último vale.
- **A checagem:** usa a caixa da forma, encolhida em 3 cm, contra os sólidos da cena. Ficam de
  fora o próprio ator e os corpos da mecânica (projéteis, por exemplo).

### Detalhes

- **Colisor novo:** o motor troca o colisor do ator por um novo, para que os contatos antigos não
  empurrem o ator de volta à altura anterior.
- **Desenho:** a forma é desenhada a partir da base do colisor atual.
- **`inspect`:** traz `forms`, com `original`, `current` e `wanted` de cada ator fora do próprio
  tamanho. `wanted` diferente de `current` quer dizer que o ator espera espaço.
- **Persistência:** os atores redimensionados entram no checkpoint e no save portátil. O save
  portátil reconstrói o colisor da forma ao carregar.

### Demo

[`examples/program-forms.scene.json`](../examples/program-forms.scene.json), com
`show_demo.py forms`, tem o jogador diante de um túnel com teto a 1 m:

1. o urso cresce com os pés no chão;
2. de pé, o teto barra o jogador;
3. o rato passa por baixo;
4. dentro do túnel, o urso é recusado por falta de espaço;
5. o rato expira lá dentro, e o jogador só volta ao próprio tamanho ao sair.

## Multiplayer — Marco 20

### Como funciona

O host simula tudo: execuções, status, slots, movimentos, variantes, campos, itens e deixas. O
cliente não simula nada. Ele manda intenções e recebe quadros. Por isso cenas com programas, influência e mecânica agora podem ser
hospedadas; o planeta continua recusado.

### Protocolo 6

- **Intenção `program`:** `{slot, release, target?, point?}` aperta ou solta um slot de controle
  do ator da sessão.
  - O host resolve como um `use` local: soltar só vale para programas `hold`.
  - A mira vem do alvo ou do ponto que o cliente mandou, nunca da seleção do host. Sem nenhum
    dos dois, o host mira à frente da câmera da cena.
  - O resultado é `accepted`, terminal, quando o pedido entra na fila de programas, ou
    `rejected`, com o motivo. O que acontece depois aparece no HUD e no mundo.
- **HUD do dono:** a visão do dono (`owner`) traz `programs`, a mesma leitura do `hud`: barras,
  slots com recarga e cargas, status e inventário. Só o dono a recebe.
- **Quadro público:**
  - corpos dos programas e da mecânica (bolas de fogo, flechas, muros) entram como caixas, depois
    numa lista própria;
  - formas e tintas mudam o tamanho e a cor dos atores como na vista local, e a caixa da forma
    fica apoiada na base do colisor.

### Cliente e host

- **Cliente:**
  - `use_multiplayer_program {slot, release?, target?, point?, cursor?}` manda a intenção.
    `cursor` vira um ponto na altura do ator, pela câmera remota.
  - Na janela remota, as teclas 1–6 usam os slots de programa. O ponto vem do cursor.
  - O cliente recusa `programs`, `influence` e `mechanics`: o mundo dele é só uma réplica.
- **Host:** usa as mesmas operações de sempre pelo MCP. Por exemplo, ativa um programa de um ator
  que não está com nenhuma sessão.

### Validação

Com [`examples/program-multiplayer.scene.json`](../examples/program-multiplayer.scene.json),
host e cliente rodaram em dois processos:

- o cliente ficou com o `jogador` e leu no HUD `bola_de_fogo` no slot 1 e `pele` no slot 2;
- o slot 1, mirado no orc, mostrou a bola no quadro do cliente, tirou vida do orc e gastou mana;
- o slot 2 mudou o tamanho e a cor do `jogador` no quadro e mostrou `pele_de_pedra` nos status;
- o host ativou a bola do `parceiro` pelo MCP, e o dano apareceu no cliente.

### Protocolo 9: deixas e predição

- **Deixas no cliente:**
  - o conteúdo visual (versão 17) leva o banco de sons da cena (`avatar_audio`) e, para cada
    deixa do documento, as partículas, a escala, o som e o rótulo;
  - cada quadro leva as deixas que ainda tocam partículas ou que começaram no último segundo:
    sequência, deixa, tick, fim e posição, no máximo 256;
  - o cliente põe as partículas no próprio quadro e, com `set_npc_audio_output`, toca os sons no
    dispositivo dele;
  - `capture_npc_audio` no cliente grava os sons das deixas recebidas, e
    `inspect_multiplayer_client` lista as deixas com partícula, som e rótulo (`animation`, como
    `tremer_camera`).
- **Predição do jogador local:**
  - a visão do dono traz as velocidades de caminhada, furtividade e corrida do ator;
  - o cliente desenha o próprio ator à frente do último quadro, na direção da entrada que segura,
    por até 0,2 s;
  - `inspect_multiplayer_client` mostra o deslocamento em `prediction`;
  - é só extrapolação: não reconcilia e não colide. O quadro seguinte do host corrige a posição.

Validado com host e cliente em dois processos, na cena `program-multiplayer`:

- a bola de fogo do cliente fez as três deixas chegarem com partículas, sons e rótulos;
- a gravação de `sopro` no cliente deu pico 8994;
- andando, o deslocamento previsto cresceu até ~0,26 m entre quadros (que pulam 0,3 m) e voltou a
  zero ao parar.

## NPCs usando programas — Marco 21

### O objetivo `use_program`

Um NPC usa o programa de um slot de controle seu com o objetivo
`{"kind": "use_program", "slot": 1, "retry_ticks": 15, "policy": {...}}`.

- O slot segue a mesma regra do jogador: os `controls` do documento ou, sem eles, a ordem do
  loadout.
- Cenas com esse objetivo pedem programas versão 15.
- Como os outros objetivos, ele entra na escolha por prioridade (ou pela mente) só quando a
  decisão dele é elegível.

A decisão (`inspect_objectives`, em `ability_decisions`) usa só evidência aceita. A mira
escolhida fica em `program_aims`: o ponto, a fonte (`vision`, `sound`, `report`) e o tick.

### O que o NPC lê do programa

Antes de sentir, a simulação monta para cada objetivo o que o NPC pode saber do programa, sem
efeitos colaterais:

- **se está pronto:** concedido, fora da recarga, com cargas, sem bloqueio de status e sem
  espera de nova tentativa;
- **se pode pagar** os custos e itens da fase `start`;
- **alcance:** o `range` do programa ou da fonte;
- **o que as raízes pedem:**
  - `target` → um alvo ator;
  - `point` ou `direction` → um ponto ou direção;
  - `caster` → nada;
  - uma consulta hostil em volta do lançador decide sobre um alvo visto, mas ativa sem ele;
- **evidência** (`decision.evidence`), **dispels** e o papel `heal`;
- **a carga ou o canal em andamento.**

### Política

| Campo | Efeito |
|---|---|
| `relation` | Atitude exigida do alvo; sem ela vale o filtro `relation` de uma consulta raiz |
| `allies {ranking, include_self}` | Escolhe o aliado (menor fração de vida ou mais perto) entre os vistos agora |
| `require_dispel_match` | Só num alvo com status de tag que um `dispel` do programa remove |
| `vitality_below {subject, basis_points}` | Só abaixo da fração de vida do lançador (`source`) ou do alvo (`target`) |
| `approach {margin}` | Fora do alcance, o NPC se aproxima até `alcance − margem` antes de usar |
| `range` | Alcance de decisão quando o do programa não serve (corpos lançados livres) |

Valem também, sem campo próprio:

- **Evidência:**
  - `vision_current` (o padrão) exige ver o alvo neste tick;
  - `memory`, `sound` e `report` aceitam o ponto lembrado, ouvido ou relatado, nunca um ator.
    Uma visão atual também serve, porque é evidência mais forte;
  - `self_only` mira o próprio NPC.
- **Território:** um alvo ou ponto fora do território do NPC dá `outside_territory`.
- **Mira congelada:** a ativação leva o ponto e a fonte da evidência (`aim`). Uma carga ou um
  canal com `vision_current` é cancelado (`lost_sight`) quando o NPC perde o alvo de vista.
- **Reservas de apoio:** com `cooperation.reserve_support`, uma cura (`heal` nos papéis) reserva
  o alvo para o grupo por `support_lease_ticks`. Os outros curadores do grupo escolhem outro
  aliado ou esperam.
- **Nova tentativa:** uma ativação recusada espera `retry_ticks` (`retrying`).

As fases novas da decisão são `no_evidence`, `outside_territory` e `retrying`.

### Execução

- A ativação sai depois da percepção e roda no tick seguinte, na fila dos programas.
- Não conta como pedido externo: o replay a refaz sozinho.
- Esperas, reservas e pedidos pendentes entram no checkpoint nativo e no save portátil.

### Demo

[`examples/program-npc.scene.json`](../examples/program-npc.scene.json) (`show_demo.py npc`):

- o canalizador drena o jogador e cancela (`lost_sight`) quando ele sai da vista;
- o xamã cura o orc ferido; o segundo xamã respeita a reserva e só cura quando ela vence;
- o mago se aproxima até o alcance e lança bolas de fogo pela direção vista;
- o granadeiro, quase cego, joga a granada no ponto ouvido (mira `sound`);
- quando o jogador queima o ferido, o xamã purifica no tick seguinte e depois cura.

Checkpoint nativo, save portátil (deriva 0,00 mm) e replay conferem.

## Sentidos dos NPCs — Marco 22

Os sensores dos NPCs passam a ler o que os programas emitem e o que os status mudam. Tudo sai por
canal sensorial explícito: eventos, recibos e inspeção continuam fora da percepção.

| Fonte | O sensor recebe |
|---|---|
| Som de estímulo (`stimulus.sound`) | Um ruído no tick em que soa, ao lado dos ruídos das habilidades (domínio próprio de IDs). Passa pela audição, pela transmissão de som dos obstáculos e pelo território; o emissor nunca ouve o próprio som |
| Clarão (`stimulus.sight`) | Enquanto dura, um NPC que tem linha de visão até o ponto e está dentro do raio e do próprio alcance de visão nota o ponto (`flash`). Com `reveals`, recebe o ponto onde o emissor está: uma direção, nunca a identidade |
| Marca (`mark`) | O NPC que aplicou a marca (e seus aliados, com `share: allies`) vê o portador como evidência confirmada `mark`, mesmo sem visão direta. Não é onisciência: vale só enquanto a marca dura |
| `seen_range` do alvo | Multiplica a distância a que os NPCs o veem (invisibilidade) |
| `recognition` do alvo | Multiplica a velocidade do reconhecimento gradual (camuflagem) |
| `sight_range` e `hearing_range` do NPC | Multiplicam o alcance de visão e de audição dele (cegueira e surdez com 0) |
| `sound_emitted` do emissor | Já abafava os estímulos; agora abafa também os passos |

As fontes novas de memória são `flash` (ponto, sem ator, motivo `sight_cue`) e `mark` (ator,
conta como visual). Um programa com evidência `sound` aceita também um clarão; com `vision_current`
ou `mark`, aceita um ator marcado.

### Demo

[`examples/program-senses.scene.json`](../examples/program-senses.scene.json)
(`show_demo.py senses`):

- o guarda de costas ouve o estalo do jogador; surdo, não ouve, mas vê o clarão;
- o batedor vê o jogador e o marca, e o guarda atrás do muro passa a vê-lo pela marca;
- invisível, o jogador some da vista do guarda da frente; camuflado, o guarda demora quatro vezes
  mais para confirmá-lo; cego, o guarda não vê ninguém.

Checkpoint nativo, save portátil (deriva 0,00 mm) e replay conferem.

## Mente e tática pela ficha — Marco 23

A mente (`npc.mind`) deixa de pontuar um objetivo `use_program` como uma habilidade plana: ela lê
os papéis que a ficha de decisão do programa declara (`decision.roles`) e dá ao objetivo a melhor
nota entre eles. Cada nota mistura a personalidade com o que o NPC sabe: ameaça e lesão próprias
(como antes) e, para cura, a lesão do alvo que a decisão escolheu.

| Papel | Nota (traços entre 0 e 1, escala 10000) |
|---|---|
| `offense` | (coragem + agressão) × ameaça + (preocupação − medo) × lesão própria |
| `heal` | (preocupação + sociabilidade/2) × lesão do alvo + disciplina/4 |
| `control` | (cautela + coragem) × ameaça + disciplina/4 |
| `defense` | (cautela + medo) × (ameaça + lesão própria) + disciplina/4 |
| `mobility` | (medo + ansiedade) × (ameaça + lesão própria) − coragem × ameaça/2 |
| `utility` | curiosidade/2 + disciplina/2 |

Um programa sem papéis pontua como ataque. A prioridade continua mandando: a nota só desempata
objetivos de mesma prioridade, com a histerese e o intervalo de reflexão de sempre. As notas
aparecem em `inspect` em `objectives.mind.scores`.

A tática (`tactical`) ganhou `range_from_programs`: com ele, o NPC guarda 80% do maior alcance
entre os programas ofensivos dos seus objetivos `use_program` (prontos ou em recarga), em vez de
`range` (que vale quando não há nenhum). O resultado fica limitado a 0,5..32 m.

### Demo

[`examples/program-mind.scene.json`](../examples/program-mind.scene.json) (`show_demo.py mind`):

- o sábio (preocupado e sociável) tem ataque e cura na mesma prioridade; com o aliado ferido, a
  cura pontua 9050 contra 8000 do ataque e sai primeiro;
- o arqueiro se aproxima até o alcance do dardo (10 m), atira e, na recarga, a tática o mantém a
  8 m do jogador.

Checkpoint nativo, save portátil (deriva 0,00 mm) e replay conferem.

## O que faltava para aposentar as habilidades planas — Marco 24

Programas versão 16 trazem o que antes só o executor plano fazia:

| Peça | Como se escreve |
|---|---|
| Lançamento fixo | `activation {kind: cast, ticks}`: os estágios `start` disparam já; passados `ticks`, os estágios `release` disparam sozinhos (carga 1). Soltar à mão não faz nada; cancelar ou interromper para o lançamento |
| Reviver | efeito `revive {units?}`: alvos mortos voltam com `units` de vida (toda a vida sem `units`) e uma vida nova, com registro em `inspect_vitality.revivals`. Alvos vivos ficam como estão |
| Alvos mortos | `filter.dead` numa consulta: só atores mortos (os corpos que um reviver procura) |
| Linha de visão | `filter.line_of_sight` numa consulta: só candidatos sem corpo fixo ou dinâmico (que bloqueia a visão) entre o centro e eles |
| Dispel com limite | `dispel {tags, max?}`: no máximo `max` status por alvo, os mais novos primeiro |
| Requisito de barra | `requires.bars [{bar, below?, at_least?}]`, em pontos-base da capacidade (comer só com fome abaixo de metade, magia grande só com mana acima de 80%). Sem a barra, o programa é recusado com `requirement` |

A apresentação dos NPCs mostra a pose de lançamento (`cast`) enquanto um programa carrega, lança
ou canaliza.

As interações e as necessidades das rotinas dos NPCs deixam de ler recursos das habilidades
planas: `resource` passa a nomear uma barra da influência (`influence.bars`) do ator.
Condições comparam o nível da barra; efeitos somam ao nível, limitado a 0..capacidade; uma
necessidade sobe ou desce a barra no intervalo dela, e um ator sem a barra conta como satisfeito.

### Demo

[`examples/program-life.scene.json`](../examples/program-life.scene.json) (`show_demo.py life`):

- a rajada atinge os dois orcs à vista e poupa o que está atrás do muro;
- dois golpes fatais derrubam dois orcs; o reviver lança por 60 ticks e devolve os dois com 50 de
  vida;
- o purgar tira só o status mais novo dos dois venenos;
- o fôlego final é aceito com o fôlego abaixo da metade e recusado depois (`requirement`).

Checkpoint nativo e save portátil feitos no meio do lançamento, e o replay, conferem.

## Cenas antigas convertidas — Marco 25

As 36 cenas que ainda usavam o catálogo plano de habilidades agora usam programas (versão 16) e
a influência:

- cada recurso vira uma barra; a vida, a barra `vida` (vitalidade); custos e efeitos de recurso
  usam a barra;
- dano vira influência da natureza `dano` (com `dano.<tag>` para cada tag de componente), cura,
  da natureza `cura`;
- buffs viram status; seus multiplicadores de dano recebido e causado viram `modifiers` sobre os
  atributos `dano_recebido` e `dano_causado` (ou `dano_recebido_<tag>`), lidos pela recepção
  `scale` da influência versão 4;
- periódicos viram status com `pulse`; projéteis, corpos da mecânica; áreas, consultas (com
  `line_of_sight` quando havia oclusão); áreas persistentes, `volume` ou `aura`; canais,
  `activation channel`; lançamentos, `activation cast`; ruído, o efeito `stimulus`;
- `use_ability` vira `use_program`, com a mesma política.

`grants` e `controls` aceitam um modelo de NPC (`npc_templates`) no lugar de uma entidade: quem
nasce do modelo recebe os programas e os slots dele, a menos que tenha os seus. A ativação aceita
também a referência de instância (`ignis:<escopo>:<instância>`) como ator ou alvo, como os
demais comandos.

As suítes que usavam habilidades só de passagem (transações locais, saves, checkpoint, navegação,
geradores, nascimento, população, apresentação, identidade e cooperação) usam programas.

## Executor antigo removido — Marco 26

Os programas são o único sistema de habilidades. Saíram:

- o executor plano (`abilities`, `attributes`, `origins`, periódicos, canais, áreas, áreas
  persistentes, projéteis e dano composto), o adaptador `legacy` e `programs adapt`;
- `Entity.abilities` e `Scene.ability_catalog`: cena com esses campos é recusada, sem conversor;
- os comandos `set_ability_catalog`, `activate_ability`, `aim_ability`, `aim_ability_at`,
  `cancel_ability`, `inspect_abilities`, `inspect_resources`, `inspect_attribute`,
  `inspect_origins`, `use_multiplayer_ability`, `use_multiplayer_ability_at` e
  `cancel_multiplayer_ability`;
- o armazenamento `resource` da influência (as barras são da influência ou da vitalidade);
- a pista de ruído das habilidades (a pista 1 de sequência fica sempre 0).

Os formatos sobem: protocolo de rede 7 (a intenção remota é só `program`; o boas-vindas não
traz mais grants; a vista do dono não traz recursos nem cast plano), replay 151, checkpoint 5 e
save portátil 2. Na janela, as teclas 1–6 são sempre os slots de programa; X não cancela mais.

Um programa de direção usado num slot com um ator como alvo (pela janela, pelo MCP ou pela rede)
voa para onde o ator está; antes ia para a frente da câmera da cena.

Validação: as 36 cenas convertidas no Marco 25 passam por replay, checkpoint e save portátil
com o mesmo estado; as 21 demos rodam; host e cliente em dois processos com
`program-multiplayer`: o slot 1 do cliente, mirado no orc, mostra a bola no quadro e tira vida
dele, e o slot 2 põe `pele_de_pedra` no HUD do cliente.

## Fontes de mira — Marco 27 (versão 17)

Para onde um estágio aponta é uma peça própria, registrável como formas, portadores e efeitos:
a **fonte de mira**. O estágio diz `aim {source, ...}`; a fonte devolve um ponto, uma direção e,
às vezes, um ator para seguir. O seletor e o portador do estágio continuam os mesmos: a mira só
troca o ponto e a direção que eles usam. Usar `aim` ou `follow` exige `version: 17`.

A engine não sabe o que é "bola de fogo" nem "espinho de gelo". O jogo escolhe a fonte por dados;
o mesmo programa funciona igual para jogador, NPC, MCP e rede, porque as entradas viajam com a
ativação.

### Entradas da ativação

| Entrada | O que é | Quem preenche |
|---|---|---|
| `view` | Raio da câmera `{origin, direction}` | A janela e o cliente remoto, pela câmera; o MCP, se quiser |
| `pointer` | Raio do cursor `{origin, direction}` | A janela e o cliente remoto, pelo cursor |
| `direction` | Uma direção que o jogo decide (a seta, o analógico) | O jogo, pelo `use`, `activate`, `aim` ou pela rede |
| `target` | O ator escolhido | Seleção, NPC, MCP |

### Fontes nativas

| `source` | Parâmetros | Ponto e direção |
|---|---|---|
| `camera` | `reticle` (padrão `false`), `range` (1000) | A frente da câmera. Com `reticle`, sai do lançador para o que está sob a retícula (paralaxe do ombro) |
| `direction` | — | A direção que o jogo mandou, sem olhar a câmera |
| `facing` | — | A frente do corpo do lançador (a de um NPC, ou a da velocidade) |
| `actor` | `turn_degrees_per_second` (720) | Para o alvo; com `follow`, corpos pontuais o perseguem em voo |
| `cursor` | `range` | Onde o raio do cursor toca o mundo; sem superfície, o plano na altura do lançador |
| `socket` | `socket`, `forward` (`[0,0,1]`) | Sai do socket do lançador (cano, mão), para a frente dele girada pela frente do corpo |
| `last_known` | — | Onde o lançador viu o alvo pela última vez (a memória do NPC); senão, onde ele está |
| `intercept` | `speed` | À frente de um alvo em movimento, para um projétil a essa velocidade |
| `normal` | — | Do ponto do impacto do estágio pai, pela normal da superfície |
| `reflect` | — | Do ponto do impacto do estágio pai, refletindo a direção de chegada |
| `custom` | `name`, `params` | Uma fonte que o jogo registrou com `aim_kind` |

Quando a fonte não tem com que mirar (sem câmera, sem alvo, sem impacto), o estágio fica com o
ponto e a direção da ativação. Para um NPC, `camera` cai na frente do corpo.

`socket`, `normal` e `reflect` também dão uma **origem**: o portador sai dali, e não do lançador
mais o `offset`. É assim que um tiro sai do cano e o eco de um ricochete sai da parede.

### Congelada ou acompanhada

- **Congelada** (padrão): a mira de um estágio raiz é resolvida na primeira vez que ele dispara e
  guardada na execução (`frozen`), inclusive no checkpoint. Os pulsos seguintes de um canal usam
  a mesma.
- **Acompanhada** (`follow: true`): resolvida de novo a cada disparo. Com `actor`, um corpo
  pontual sem `guidance` ganha perseguição ao alvo em voo. Com `camera`, um canal segue a câmera
  que o jogo manda pela operação `aim` (ou pela intenção `steer` da rede).
- Estágios filhos sempre resolvem no que o pai entregou: cada impacto tem sua normal.

### Impactos com normal

Os eventos de impacto da mecânica trazem agora `normal` (da superfície, apontando para o corpo) e
`incoming` (a direção em que o corpo vinha), tanto no voo pontual quanto no contato rígido. A
entrega de um impacto passa os dois para os estágios filhos.

### Rede

O protocolo sobe para 8. A intenção `program` leva `direction`, `view`, `pointer` e `steer`. O
cliente preenche a vista com a própria câmera e o ponteiro com o cursor;
`use_multiplayer_program` aceita `direction` e `steer`. Com `steer`, o host não aperta o slot:
atualiza a mira da execução viva.

### Registro

Uma fonte é `AimKind::compile(params) -> AimOp`, e `AimOp::resolve(cx, world) -> Option<Aimed>`.
O `cx` traz o lançador, sua posição, o alvo, as entradas, o ponto da ativação e a seleção herdada;
o mundo só lê (posição, velocidade, frente, socket, memória e raycast). `names` lista as fontes em
`aims`.

### Demo

[`examples/program-aim.scene.json`](../examples/program-aim.scene.json) tem um programa por fonte:

- `reticula`: retícula da câmera;
- `seta`: direção do jogo, com a câmera olhando para outro lado;
- `trava`: orbe que segue o corredor;
- `cursor`: explosão onde o cursor toca o chão;
- `cano`: raio do socket;
- `memoria`: a sentinela ataca onde viu o jogador antes de ele sumir atrás do pilar;
- `lider`: flecha que intercepta o corredor;
- `ricochete`: o eco sai refletido da parede, e o estilhaço sai pela normal;
- `feixe`: canal acompanhado, guiado pela câmera com `aim`.

`python3 scripts/show_demo.py aim` roda a demo (`--check` sem janela).

## Componentes de entidade (versão 18)

O filtro de consulta `component` seleciona só quem tem o componente, e o efeito
`component {component, value?}` põe ou tira um componente em cada alvo. Contrato em
[components.md](components.md).

## Vento (versão 23)

O efeito `wind {shape, attach, offset, direction, duration_seconds, fade_seconds}` cria um emissor
de vento do mundo: um jato (de cilindro a cone, com espalhamento no chão), um pulso, um anel de
fumaça ou uma esteira (formas em [wind.md](wind.md#emitters-gameplay-wind)).

- `attach: point` coloca o emissor no ponto da entrega, apontando na direção da entrega: uma onda de
  choque no impacto.
- `attach: caster` prende o emissor no lançador, que ele acompanha a cada tick: um soprador ou o
  downwash de uma nave.
- `attach: targets` prende um emissor em cada alvo, até 8.

`offset` e `direction` ficam no referencial da entidade (frente em -Z). O emissor se chama
`programa.estágio.execução`, mais o alvo quando houver; um estágio que dispara de novo reinicia o
seu emissor. O emissor é estado da simulação: entra no checkpoint, no save portátil e no replay, e
folhas, partículas, cabelo e grama que usam o vento reagem a ele.

## Leituras de combate — Marco 28 (versão 24)

Leituras e reações que jogos de MMO, furtividade e ação pedem: saber se o golpe veio pelas
costas, ler a vida do alvo, reagir ao abate e à própria morte, um bloqueio só de frente e o
empurrão de conjuração.

### Valores novos

Quatro nomes de `context`, avaliados por alvo em cada entrega:

| Nome | Valor |
|---|---|
| `facing_angle` | Graus entre para onde o alvo olha e onde o lançador está: 0 de frente, 180 pelas costas. 0 quando o alvo não olha para lugar nenhum |
| `target_health` | Vitalidade do alvo sobre o máximo, 0..1 (1 sem vitalidade) |
| `caster_health` | A mesma fração para o lançador |
| `caster_speed` | Velocidade horizontal do lançador, m/s |

Para onde um ator olha: o NPC usa a direção que já tem (`facing_degrees`). O jogador usa o último
rumo, que é o do último movimento ou o da última ativação com direção, e começa olhando para
−Z. Os outros atores usam a velocidade horizontal. O rumo do jogador fica no runtime dos
programas, então vai no checkpoint e no replay.

Com isso, uma punhalada pelas costas é uma `curve` de `facing_angle` (50 de frente, 500 acima
de 120°). Uma execução é uma `curve` de `target_health` que vira 9999 abaixo de 20%. Uma
investida soma `20 × caster_speed`. Fora de programas, as leituras valem 0, 0, 0,5, 0, 1, 1 e 0,
e o documento de influência continua recusando todas elas.

### Filtros novos

| Campo do `filter` | O que exige |
|---|---|
| `facing_degrees: [min, max]` | Ângulo do candidato para o lançador dentro do intervalo (0..180). `[120, 180]` só pega costas |
| `health: [min, max]` | Fração de vitalidade dentro do intervalo (0..1). `[0, 0.2]` acha quem pode ser executado |

O limite de `max_targets` sobe de 32 para 255 em consultas, volumes e varreduras. Acima de 32 é
versão 24.

### Reações ao abate e à morte

| `on` | Quando | Alvo da reação |
|---|---|---|
| `killed {relation?}` | O dono deu o golpe que matou (último golpe). `relation` filtra a atitude do dono pela vítima | A vítima |
| `died {}` | O dono morreu | Quem matou |

As duas leem a fila de mortes da vitalidade com um cursor próprio. O programa de `died` roda a
partir do corpo, mesmo com o dono morto, para uma explosão ou uma maldição final. Qualquer outra
ativação de ator morto continua recusada.

Uma sequência de abates é um `killed` que aplica um status empilhável com o modificador
`abates +1`. O golpe da sequência lê `attribute abates` do lançador. A recompensa pelo último
golpe é um `give` ou uma cura no mesmo `killed`.

### Arco da defesa

`defense.arc_degrees` (1..360) limita bloqueio, aparo ou esquiva a atacantes dentro desse arco
na frente do dono. Com `180`, a metade da frente: o escudo segura o golpe de frente e deixa
passar o que vem pelas costas.

### Empurrão de conjuração

`pushback {ticks, max_ticks}` no programa (só com `hold` ou `cast`): cada pacote que tira vida
do lançador enquanto ele carrega soma `ticks` ao tempo que falta, até `max_ticks` por
ativação. No `hold`, o mesmo empurrão tira carga.

### Demo

`scripts/make_combat_readings.py` gera `examples/program-combat-readings.scene.json`, e
`python3 scripts/show_demo.py readings` roda a demo (`--check` sem janela). Resultados medidos
pelo MCP:

| Prova | Resultado |
|---|---|
| Punhalada de frente / pelas costas | 50 / 500 |
| Execução com 95% / 15% de vida | 30 / 150 (morre) |
| Investida parado / correndo a 5 m/s | 10 / 109 |
| Golpe só nas costas, raio 6 m | só `costas` levou 77 |
| Ceifar quem tem até 50% | só `costas` (42%) levou 11 |
| Abate do barril | o barril explode ao morrer: 200 no vizinho |
| Golpe da sequência depois de 2 abates | 10 × (1 + 2) = 30 |
| Escudo frontal: soco de frente / pelas costas | 0 / 40 |
| Bola de fogo de 60 ticks com 3 golpes (20 cada, máximo 40) | soltou em 100 ticks |

O replay dessa cena, da raid em combate e de `program-values` bate entre 1 e 8 threads.

## Efeitos de controle — Marco 29 (versão 25)

Medo, roubo de bônus, recarga mexida por efeito, disfarce, encanto e domar.

### Status novos

| Campo do status | Efeito |
|---|---|
| `flee {speed}` | Medo: o dono corre para longe de quem aplicou, a `speed` m/s, sem andar por conta própria. Junto com `blocks.all`, também não age |
| `faction` | O dono conta como outra facção enquanto o status dura: `{kind: named, faction}` (um uniforme de guarda) ou `{kind: instigator}` (a facção de quem aplicou: encanto, controle mental) |

A facção mexe no catálogo de atores. Atitudes, filtros `relation`, hostilidade dos NPCs e a
aparência replicada para os clientes leem dali. Quando há mais de um status de facção, vale o
mais novo. Quando o último acaba, o ator volta à facção que tinha. A facção original fica em
`faction_base`, no runtime dos programas, e entra no checkpoint e no replay.

### Efeitos novos

| Efeito | O que faz |
|---|---|
| `steal {tags, max?}` | Tira dos alvos os status com uma dessas tags, os mais novos primeiro, e os aplica ao lançador com o tempo que faltava e as mesmas pilhas |
| `cooldown {programs?, change_ticks}` | Soma `change_ticks` ao tempo que falta nas recargas dos alvos, só desses programas ou de todos quando vazio. Negativo encurta e um negativo grande zera (reiniciar recarga). Positivo atrasa |
| `tame {ticks?, limit}` | NPCs alvo viram invocações do lançador: ganham a facção dele e aceitam suas ordens (`summons`). Quando o tempo acaba, quando o dono morre ou quando passa do `limit`, voltam à própria facção sem sumir. Sem `ticks`, é para sempre |

### Filtro novo

`summoned_by_caster: true` aceita só as invocações e os bichos domados do próprio lançador
(curar os bichos, sacrificar um lacaio).

### Demo

`scripts/make_combat_control.py` gera `examples/program-combat-control.scene.json`, e
`python3 scripts/show_demo.py control` roda a demo. Resultados medidos pelo MCP:

| Prova | Resultado |
|---|---|
| Medo de 60 ticks a 4 m/s | o orc foi de 3,0 m para 6,96 m do jogador; a fúria dele foi recusada (`blocked:apavorado`) |
| Roubar o bônus | a `furia` saiu do orc e foi para o jogador com o tempo que faltava |
| Reiniciar a própria recarga | o golpe recusado por recarga voltou a sair |
| Atrasar a recarga do orc em 600 | a fúria continuou em recarga 300 ticks depois |
| Lobo selvagem / domado / 300 ticks depois | acerta jogador e orc / acerta guarda e orc / jogador e orc de novo |
| Cuidar dos bichos (raio 10) | só o lobo domado curou 50 |
| Guarda varre hostis: sem / com uniforme | 25 no jogador / ninguém |

O replay das provas de leitura e de controle, com as ativações, bate entre 1 e 8 threads.

## Ameaça e provocação — Marco 30 (versão 26)

O documento ganha `threat`. Com ele, NPCs de mira automática (`targeting`) atacam quem gerou mais
ameaça neles, não o mais perto.

| Campo | Padrão | Conteúdo |
|---|---|---|
| `npcs` | todos | Entidades ou modelos de NPC que escolhem por ameaça (até 64). Vazio: todo NPC com `targeting` |
| `healing` | 0,5 | Ameaça por unidade curada num ator que esses NPCs enfrentam, dividida entre eles |
| `switch_margin` | 0,1 | O novo alvo precisa de tanto a mais que o atual (0,1 = 110%) |
| `attribute` | — | Atributo de influência do ator que multiplica a ameaça que ele gera (a postura do tanque); 1 quando ausente |

### Como a tabela anda

- Cada pacote de influência resolvido que tira vida de um desses NPCs soma, na tabela dele, as
  unidades aplicadas × o multiplicador do instigador.
- Uma cura num ator que está na tabela de algum desses NPCs soma `healing` × as unidades
  curadas × o multiplicador, dividido entre os NPCs.
- A tabela vem do pacote resolvido, não da fila de recibos, então não perde golpes num tick
  cheio.
- NPC morto esquece a tabela. Ator morto sai de todas as tabelas.

### Escolha do alvo

Entre os hostis que a percepção confirma, a percepção escolhe o de mais ameaça e, no empate, o
mais perto. Sem ninguém na tabela, vale o mais perto, como antes. O alvo atual só cai quando
outro passa de `(1 + switch_margin)` vezes a ameaça dele (motivo `switched_threat`).

### Provocação

O efeito `taunt {ticks}` força o NPC a atacar o lançador por `ticks` (motivo `taunted`), se a
percepção o confirma, e sobe a ameaça do lançador ao topo da tabela. Quando a provocação acaba,
o tanque continua no topo até alguém passar a margem.

`programs {op: "threat", npc}` mostra a tabela, da maior ameaça para a menor, e quem provoca.
As tabelas ficam no runtime dos programas (checkpoint e replay).

### Demo

`scripts/make_combat_threat.py` gera `examples/program-combat-threat.scene.json`, e
`python3 scripts/show_demo.py threat` roda a demo. A raid em combate (`make_raid_combat.py`)
ganhou a classe tanque (postura com bloqueio de 50% e ameaça ×6, provocação) e as regras de
ameaça para o chefe e os capitães. Com 600 clientes lutando por 2 minutos, o chefe mirou um tanque
em todas as 29 amostras, a 47–59 ticks/s.

## Tiro em rede — Marco 31 (versão 27)

### Compensação de atraso

O cliente desenha os outros alguns ticks atrás do quadro mais novo, e o host está ainda mais à
frente. Sem compensação, quem mira no corredor que vê na tela erra. Com ela, o host faz o raio
acertar os atores onde o atirador os via.

- O documento ganha `lag_compensation {max_ticks}` (1..60). Com ele, o host guarda, a cada tick,
  onde cada ator vivo está, pelos últimos `max_ticks`. As posições vão no runtime, então
  checkpoint e replay veem o mesmo.
- A ativação diz que tick o cliente mostrava: `seen_tick` em `programs {op:"activate"}` e
  `seen` na operação de programa (protocolo 17). O cliente de rede preenche esse campo
  sozinho, com o tick que está desenhando.
- O host limita o tick à janela. Um raio dessa ativação acerta os atores pela caixa (o
  `size`) onde estavam naquele tick, e o resto do mundo onde está agora. Um ator que morreu
  desde então não é acertado.
- A leitura de altura do acerto usa o centro do alvo naquele tick, então o tiro na cabeça
  continua valendo.

### Penetração

O carregador `ray` ganha `penetration {power, default_density, max_hits}`. O raio atravessa o
que acerta enquanto tem força e entrega uma vez por acerto.

| Campo | Padrão | Conteúdo |
|---|---|---|
| `power` | — | Densidade de área que o raio atravessa, kg/m² (0..100000) |
| `default_density` | 1000 | kg/m³ do que não tem `density` (personagens, paredes sem material) |
| `max_hits` | 8 | Acertos entregues no máximo (1..16) |

- Cada acerto custa a `density` da entidade × a espessura atravessada: 10 cm de madeira a
  600 kg/m³ custam 60.
- A espessura vem da forma real do colisor, até 20 m. A `density` de entidade agora vale também
  em corpos fixos, onde é só o material.
- A leitura `penetration` dá a fração da força que sobrou ao chegar no alvo (1 no primeiro
  acerto e fora disso). O dano escala com ela, por exemplo `100 × penetration`.

### Demo

`scripts/make_combat_netshot.py` gera `examples/program-combat-netshot.scene.json` (um estande),
e `python3 scripts/show_demo.py netshot` roda a demo.

- O fuzil (800 kg/m²) atravessa a tábua e o primeiro boneco: 93 e 18 de dano.
- A pistola (100 kg/m²) para no primeiro boneco (40) e não passa da chapa de aço. O fuzil passa
  da chapa com metade da força (51).
- Um cliente de rede real atirou quando desenhava o corredor (4 m/s) no meio da raia. Com a
  compensação, acertou 8 de 8. Sem ela, errou 8 de 8: o host já tinha o corredor cerca de 0,46 m
  à frente.

## Agarrar, carregar e arremessar — Marco 32 (versão 28)

O efeito `displace` ganha dois movimentos e um tipo de quem se move. Valem para atores vivos ou
mortos.

| Peça | Conteúdo |
|---|---|
| `carry {ticks, offset}` | Os alvos (`who: targets`) vão sobre o lançador. Depois aplica-se o `offset` no referencial dele: x à direita, y para cima, z à frente. Dura `ticks` ou até um `release`, um arremesso ou a morte de quem carrega |
| `throw {speed, pitch_degrees, ticks}` | Lança na direção da mira, erguida por `pitch_degrees` (−45..85), a `speed` m/s (um valor). Voa sob gravidade até bater em algo ou passar `ticks` (até 600) |
| `who: carried` | Os atores que o lançador carrega: para soltar (`release`) ou arremessar sem mirar neles |

Regras do movimento:
- Quem é carregado não se move por conta própria. Um status que trava tudo (`blocks.all`) não o
  solta: ser carregado não é movimento do próprio ator.
- Ao soltar, ou quando o arremesso bate ou acaba, o ator é posto no chão. No caso do carregado,
  na frente de quem carregava, senão ao lado ou atrás. Um corpo morto não cai sozinho.
- O `throw` com `who: targets` arremessa os alvos sem carregá-los antes.

### Corpos que chamam atenção

`corpses {sight, every_ticks}` no documento faz o corpo de cada ator morto emitir um estímulo de
visão onde está, a cada `every_ticks`. Um NPC que o vê, com linha de visão, investiga o ponto.
Carregado para trás de uma parede, ninguém o vê.

### Demo

`scripts/make_combat_bodies.py` gera `examples/program-combat-bodies.scene.json`, e
`python3 scripts/show_demo.py bodies` roda a demo.

- Deixado à vista, o corpo leva o guarda a investigar o ponto (memória `flash` na posição do corpo).
- Carregado logo e largado atrás do muro, o guarda continua sem saber de nada.
- O refém agarrado vivo vai sobre o jogador, atordoado, e é arremessado a 8 m.
- O boneco é lançado 5 m sem ser carregado.

## Veículos — Marco 33 (versão 29)

Um veículo é qualquer meio de locomoção que não seja o próprio ator: montaria, carruagem, carro,
barco, máquina de esteiras. Não existe um tipo por meio. É sempre um corpo com assentos, um jeito
de ser guiado e, se quiser, uma rota.

| Campo de `vehicles[]` | Conteúdo |
|---|---|
| `id` | Rótulo único |
| `body` | `actor {entity}`: um ator (cavalo, criatura, carroça feita de ator), cujo referencial é a direção para onde olha (x à direita, y para cima, z à frente). `mechanics {body, forward}`: um corpo da mecânica (a parte de uma Assembly, como `carro.chassi`), cujo referencial é o do próprio corpo, e `forward` é o eixo em que anda |
| `seats` | 1..16 assentos `{id, offset, driver, exit}`. O ocupante vai no `offset`, no referencial do veículo. `driver` guia o veículo. `exit` é onde sai (sem ele, sai 1,5 m para o lado do assento) |
| `enter_range` | Distância para entrar, 0,5..20 m (padrão 3) |
| `drive` | `steer {speed}` para atores: o corpo anda para onde o motorista pede, a até `speed` m/s, e olha para onde vai. `wheels {motors, steering, belts}` para a mecânica: veja abaixo |
| `route` | `{points, throttle, arrive, loop, stop_distance, driverless}`: 2..64 pontos seguidos em ordem quando um NPC guia o veículo, ou ninguém, se `driverless` |

Em `wheels`:
- os `motors` (`{link, degrees_per_second}`) giram com o acelerador, pela ação `drive` dos Links
  com motor;
- as dobradiças de `steering` (`{link, max_degrees}`, o ângulo de giro máximo para a direita) viram
  para a direção pedida;
- as `belts` (`{body, speed, side}`) correm, e virar acelera o lado de fora (tanque, escavadeira).

A entrada do motorista é uma direção no chão:
- à frente (até 107° do eixo): acelera e vira as rodas para ela, até 45° de erro dando giro máximo;
- atrás: dá ré, virando a traseira para ela.

Sem ninguém guiando, as rodas freiam uma vez e seguram: o carro estacionado não desliza.

### Entrar e sair

| Forma | Efeito |
|---|---|
| Efeito `board {vehicle, seat}` | Cada alvo entra no veículo mais perto dentro do alcance que tenha assento livre. `vehicle` e `seat` restringem a escolha; sem eles, vale o primeiro assento livre na ordem |
| Efeito `alight {}` | Cada alvo sai do veículo |
| Operações `board {actor, vehicle, seat}` e `alight {actor}` | O mesmo pelo MCP, aplicado no tick seguinte e gravado no replay |
| Operação `vehicles` | Veículos, posição, frente, velocidade, se alguém guia, próximo ponto da rota e ocupantes |

Regras:
- O ocupante não anda por conta própria. A cada tick ele vai até o assento, já descontando o
  movimento do veículo naquele tick. Os colisores dele não tocam o veículo, nem as partes ligadas
  a ele.
- O motorista jogador guia com a própria entrada, a mesma do controle local ou do cliente em rede.
- Um NPC na boleia segue a rota. Uma rota `driverless` anda vazia.
- A rota freia enquanto um ator, que não seja do próprio veículo, ou outro veículo estiver a menos
  de `stop_distance` à frente (num cone de 45°).
- Quem morre sai do assento. Se o veículo morre ou some, todos saem.
- Em rede, o dono sentado não é previsto pelo cliente: a velocidade enviada vira zero e o
  movimento vem dos snapshots do veículo. Montaria, carroça e ocupantes viajam nos snapshots como
  qualquer ator, e o carro viaja como corpo da mecânica.

### Demo

`scripts/make_vehicles.py` gera `examples/program-vehicles.scene.json`, e
`python3 scripts/show_demo.py vehicles` roda a demo. Medido pelo MCP (release):

| Teste | Resultado |
|---|---|
| Montar o cavalo (`montar` pega o veículo mais perto), 2 s para +z e 1 s para +x | 7 m/s, com o jogador na sela o tempo todo; ao descer, o jogador vai ao chão no `exit` |
| Entrar no carro de longe | Recusado (fora do alcance) |
| Carro: 3 s acelerando, depois virando para +x | 8,2 m/s; a direção chega a 30° e o carro vira de 0° para 87° em 4 s |
| Carro: soltar o volante | Para em 2 s e fica parado |
| Carroça: cocheiro e passageiro embarcam | Segue a rota de 4 pontos a 3 m/s e dá a volta |
| Carroça: pedestre cruzando a pista | Para a 4 m dele e segue quando ele sai da frente |
| Cliente em rede monta o cavalo pelo slot e anda 2 s | O host e o cliente desenham o cavalo no mesmo lugar, com o jogador a −0,1 m dele (o offset da sela) em todas as amostras |
| Checkpoint com o carro andando e a carroça na rota | Continuar do checkpoint é idêntico |

Para virar a roda, o motor de aceleração de uma junta precisa de inércia: com uma manga de 15 kg e
10 cm, o giro não saía do lugar. Com 60 kg e 24 cm, a direção segue o comando com menos de 2° de erro.

## MCP

`programs {operation}`:

| `op` | Efeito |
|---|---|
| `inspect` | Documento, nomes registrados, execuções vivas, recargas e eventos recentes |
| `replace {document}`, `upsert {programs, grants}` | Edição com a cena pausada, que reinicia a simulação como as demais edições |
| `activate {actor, program, target?, point?, direction?, view?, pointer?}` | Enfileira para o próximo tick (`{"queued": true}`); `view` e `pointer` são raios `{origin, direction}` para as fontes de mira |
| `aim {actor, program, target?, direction?, view?, pointer?}` | Nova mira para a execução viva do programa (um feixe guiado pela câmera), no próximo tick |
| `release {actor, program}`, `cancel {actor, program}` | Soltar uma carga ou canal, ou cancelar |
| `adapt {definition}` | Forma de programa de uma habilidade plana |
| `events {after}` | Eventos com sequência maior que `after` |
| `equip {actor, slot, source?}` | Equipa ou esvazia um slot no próximo tick (evento `equipped`) |
| `apply_status {target, status, instigator?, ticks?}`, `remove_status {target, status}` | Status pelo MCP, no próximo tick |
| `loadout {actor}` | Concessões com origem, fonte e patches; slots; status; se está em movimento forçado |
| `use {actor, slot, release?, cursor?, direction?}`, `stop {actor}` | Slots do jogador, gravados como as ativações e cancelamentos resolvidos |
| `sheet {actor, program}` | Ficha de decisão, sem efeitos |
| `stimuli {after}` | Estímulos emitidos (som e visão) |
| `perception {actor}` | Multiplicadores de percepção dos status do ator |
| `marks {observer}` | Entidades reveladas ao observador por status com `mark` |

Os eventos são:

- `activated` e `rejected`, com `reason`: `cooldown`, `no_charges`, `cost`, `busy`,
  `out_of_range`, `not_charging`, `actor_unavailable` e `execution_budget`;
- `released` e `cancelled`;
- `pulse` e `stage`;
- `delivered`, com `targets`, `point`, `value` (unidades aplicadas) e `packets` (números dos
  recibos);
- `signal`;
- `finished`;
- `budget_exceeded`;
- `equipped`, `status_applied`, `status_removed` (`expired`, `dispelled`, `removed`),
  `status_refused` e `displaced`, com os campos `source` e `status`. Nos eventos de status,
  `targets` traz o instigador.

`inspect` também lista `equipped`, `statuses`, `motions` e `variants`.

## Demo

[`examples/programs-arsenal.scene.json`](../examples/programs-arsenal.scene.json) tem:

- o ator `mago`;
- quatro orcs hostis;
- três aliados feridos;
- um alvo a 300 m numa plataforma;
- o lago `lago`, com a tag `agua`.

Ela reúne os seis casos do design:

| Programa | Composição |
|---|---|
| `bola_de_fogo` | Corpo point, 8 m/s, sem gravidade. No `impact`: área de 3 m (explosão e impulso) e um `volume` de chamas com 5 pulsos (DoT). Custa mana, ou vida se faltar mana. Tem recarga própria, global e da tag `fogo` |
| `granada` | `hold`. Na `release`, corpo rigid com quique e espoleta de 180 ticks (3 s), velocidade `4 + 8 × charge` e arco de 45°. No `fuse`: área de 5 m com dano e impulso |
| `fuzil_762` | Corpo point a 850 m/s, com gravidade e arrasto. O dano é `0,02 × kinetic_energy` no impacto. 3 cargas |
| `cura_em_cadeia` | `chain`: 2 saltos de até 5 m entre aliados, `falloff` 0,75 e cura de `30 × magnitude` |
| `roubo_de_vida` | `drenar` (25 de sombra) e depois `after` → `devolver`, que cura o ator em `previous × 0,5` |
| `anzol` | `recast`. Corpo rigid preso a uma linha de 20 m. `entered_medium [agua]` emite o sinal `anzol_na_agua`. O recast dispara `recolher`, que faz `reel` da linha a 4 m/s |

Para rodar via MCP (`engine_command`):

```json
{"op":"load_scene","path":"examples/programs-arsenal.scene.json"}
{"op":"programs","operation":{"op":"activate","actor":"mago","program":"bola_de_fogo","target":"orc1"}}
{"op":"step","ticks":240}
{"op":"programs","operation":{"op":"events","after":0}}
{"op":"influence","operation":{"op":"receipts"}}
```

Para a granada, use `activate` com `direction: [-1,0,0]`, avance 40 ticks e então `release`.
Para o anzol, use `activate` com `direction: [0.6,0,-0.8]`, avance ~150 ticks (o sinal
`anzol_na_agua` aparece) e `activate` de novo para recolher.

### Demo do Marco 5

[`examples/sources-arsenal.scene.json`](../examples/sources-arsenal.scene.json) tem seis áreas:

| Área | O que mostra |
|---|---|
| `atirador` e `rifle` no chão | `atirar` é recusado sem o rifle; com `grab` passa a valer com os números da arma (35 de perfuração, 400 m/s) e some com `drop` |
| `guerreiro` | `golpe` com a espada (12 de corte) e, após `equip` do machado, 22 de corte + impacto |
| `piromante` | Com o talento `ignicao`, a explosão da `bola_de_fogo` vai de 3 m para 6 m e de 25 para 40, alcançando `orc_longe` |
| `feiticeiro`, `duelista`, `guardiao` e `jogador` | Silêncio bloqueia `magia` e deixa `chute`; atordoar bloqueia tudo; `inabalavel` dá imunidade a `controle`; veneno acumula 3 pilhas; lentidão e raiz no jogador |
| `ladino` | Empurrar e puxar NPCs, investida, teleporte para dentro do muro (recua até um lugar livre) e troca de lugar |
| `druida` | Forma de urso: caixa marrom maior, força ×2,5, só `patada` e `voltar` no loadout; `voltar` desfaz tudo |

`python3 scripts/show_demo.py sources` mostra as seis áreas numa janela (`--check` roda sem
janela).

## Limites conhecidos

- Execuções, estágios vivos, recargas e cargas entram no checkpoint nativo e no save portátil;
  `activate`/`release`/`cancel` entram no replay ([persistência](links.md#persistência)).
  Cenas com programas rodam no multiplayer com o host como autoridade
  ([Multiplayer](#multiplayer--marco-20)); o planeta continua recusado.
- Um clarão é notado sem campo de visão (só alcance e linha de visão); a camuflagem só muda a
  velocidade do reconhecimento gradual, então não faz efeito em NPCs sem `recognition`.
- `ray` entrega a atores e superfícies, mas não a corpos da mecânica.
- O `impulse` só move corpos dinâmicos. Para empurrar ou puxar qualquer ator, use `displace`.
- Sem `collider`, a forma troca o desenho e não o colisor. Um controlador de personagem no ar
  faz o `dash` sem colisão.
- Status, slots, movimentos e variantes entram no checkpoint, no save portátil e no replay
  (`equip`, `apply_status` e `remove_status` gravados no tick).
