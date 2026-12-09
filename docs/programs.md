# Programas de habilidade — Marco 2 (cena 142)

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
| `src/physics/programs.rs` | Runtime: execuções, estágios vivos, custos, recargas, cargas e eventos, além da ordem no tick |
| `src/engine_programs.rs` | Comando `programs` e a rota de compatibilidade das habilidades planas |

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

- 64 execuções;
- 256 estágios vivos;
- 256 disparos por tick;
- 1024 eventos guardados.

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

## Adaptador das habilidades planas

As definições planas de `abilities` continuam carregando e rodando como antes.

`programs adapt {definition}` devolve a forma de programa de uma definição. É um estágio
`execute` com gatilho `start`, seletor derivado da seleção da definição e portador `legacy`,
que delega ao executor existente.

`programs activate` com um id que não é programa, mas é uma habilidade concedida ao ator, segue
pela rota antiga e responde com `"adapter": "legacy"`. O portador `legacy` não pode ser escrito
num documento. Ele só descreve as habilidades planas.

## MCP

`programs {operation}`:

| `op` | Efeito |
|---|---|
| `inspect` | Documento, nomes registrados, execuções vivas, recargas e eventos recentes |
| `replace {document}`, `upsert {programs, grants}` | Edição com a cena pausada, que reinicia a simulação como as demais edições |
| `activate {actor, program, target?, point?, direction?}` | Enfileira para o próximo tick (`{"queued": true}`) |
| `release {actor, program}`, `cancel {actor, program}` | Soltar uma carga ou canal, ou cancelar |
| `adapt {definition}` | Forma de programa de uma habilidade plana |
| `events {after}` | Eventos com sequência maior que `after` |

Os eventos são:

- `activated` e `rejected`, com `reason`: `cooldown`, `no_charges`, `cost`, `busy`,
  `out_of_range`, `not_charging`, `actor_unavailable` e `execution_budget`;
- `released` e `cancelled`;
- `pulse` e `stage`;
- `delivered`, com `targets`, `point`, `value` (unidades aplicadas) e `packets` (números dos
  recibos);
- `signal`;
- `finished`;
- `budget_exceeded`.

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

## Limites conhecidos

- Execuções, estágios vivos, recargas e cargas entram no checkpoint nativo e no save portátil;
  `activate`/`release`/`cancel` entram no replay ([persistência](links.md#persistência)).
  Multiplayer e planeta continuam recusados em cenas com programas.
- `ray` entrega a atores e superfícies, mas não a corpos da mecânica.
- O `impulse` só move corpos dinâmicos. Atores cinemáticos (NPCs) não são empurrados.
- Habilidades planas pela rota antiga continuam com os recibos do executor
  (`damage_components`), como descrito em [influence.md](influence.md). Recibo de influência por
  componente só existe para programas.
