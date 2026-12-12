# Pipeline de influência — Marco 1 (cena141)

Contrato implementado da camada L3 do [design de habilidades](design/abilities-architecture.md),
seguindo o [pipeline de influência](design/influence-pipeline.md). Código: `src/influence.rs`
(documento, validação e forma compilada), `src/influence/pipeline.rs` (componentes de trabalho e
etapas nativas), `src/influence/registry.rs` (registro por nome), `src/influence/value.rs`
(Value), `src/influence/runtime.rs` (barras, recibos e eventos), `src/physics/influence.rs`
(adaptadores, emissores e ordem no tick) e `src/engine_influence.rs` (comando MCP).

Na Ignis não há um "sistema de dano". Existe um mecanismo pelo qual uma coisa influencia as
barras de outra. Dano, cura, recarga, desgaste, aquecimento e encharcamento são o mesmo
fenômeno com parâmetros diferentes. A engine não define nenhuma barra; "vida" é só um nome que
o jogo escolhe.

## Documento

Cena 141 acrescenta o documento opcional `influence`, com versão própria (`version: 1`). Cenas
sem ele carregam e se comportam como antes; ele é omitido ao salvar quando vazio.

| Campo | Conteúdo |
|---|---|
| `natures` | Naturezas registradas pelo jogo, hierárquicas por ponto. `elemental.gelo` exige `elemental` registrado antes. Até 128 |
| `bars` | Definições de barra: `id` livre, `storage`, `capacity`, `initial`, `scale`, `rate`, `thresholds`. Até 64 |
| `profiles` | Perfis: barras, rotas, recepção, modificadores de emissão, interface, camadas, atributos e emissores. Até 64 |
| `holders` | Quem tem qual perfil: `entity` (qualquer entidade da cena, ator ou objeto), `body` (instância da mecânica), `body_tag` (todo corpo cujo template tem a tag), `medium` ou, na versão 3 do documento, `template` (todo ator que nasce daquele template de NPC, por gerador ou invocação) |
| `stages` | Ordem das etapas de transformação por nome registrado. Ausente usa o padrão da engine |

### Barras

- `storage: owned` (padrão): o valor vive no runtime de influência. Exige `capacity` (1..10¹²)
  e `initial` (0..capacity). Qualquer holder pode ter barras próprias.
- `storage: vitality`: adaptador sobre a `vitality` do ator. Capacidade, valor e escala vêm
  do componente; morte, revivescimento e o executor de habilidades mantêm o contrato de
  [vitality.md](vitality.md). Mudança positiva num morto é descartada (`dead`): influência não
  ressuscita. Uma mudança que zera registra a morte com `execution_id` = número do pacote e
  `effect_index` = índice do componente; a origem é o instigador quando ele é um ator.
- `storage: resource {resource}`: adaptador sobre um pool de recurso de habilidade do ator.
- `rate {delta, every_ticks}` (só barras próprias): variação no tempo, com saturação.
- `thresholds [{id, value, direction: rising|falling|both}]`: cruzar o valor emite
  `threshold_crossed`. Ir de positivo a 0 emite `bar_zeroed` em qualquer barra.
- `scale` é só apresentação, como na vitalidade.

Unificação com `vitality`: neste marco a vitalidade continua sendo o armazenamento das cenas
antigas e passa a ser vista como uma barra por meio do adaptador. Um perfil tem no máximo um
adaptador de vitalidade. A migração do armazenamento para barras próprias, com a morte como
reação a `bar_zeroed`, fica para depois de o executor de habilidades virar programas (marco 2).

### Perfis

- `routes [{nature, bar}]` e `default_bar`: roteamento natureza → barra. A rota da natureza
  mais específica vence; sem rota nem padrão o componente é descartado (`no_route`) e registrado.
  Um componente pode fixar a barra (`bar`), como um dreno de mana.
- `reception [{nature, polarity, operation}]`: tabela indexada por (natureza, polaridade), uma
  regra por par. Operações nativas: `resist {percent}`, `vulnerable {percent}`, `immune {}`,
  `convert {nature?, polarity?, percent}`, `reflect {percent}` e, na versão 2 do documento,
  `armor {armor, penetration?, scale}`: a armadura (atributo do perfil do alvo menos a
  penetração, atributo do perfil de quem instigou) mantém `scale / (scale + armadura)`;
  na versão 4, `scale {target?, instigator?}` mantém o atributo vivo `target` do alvo (dano
  recebido) vezes o atributo `instigator` de quem instigou (dano causado), 1 quando ausente; os
  `modifiers` dos status mudam esses atributos (proteção, fúria, vulnerável a gelo);
  `custom {name, params}` chama
  uma operação registrada por um jogo. Como a chave inclui a polaridade, resistir a gelo que
  subtrai não afeta cura de gelo.
- `emission [{natures, polarity?, causes, role, multiplier, add}]`: modificadores do causador
  e do instigador, filtrados por natureza (com subnaturezas), polaridade, causa (`contact`,
  `pulse`, `entered_medium`, `explicit`, `ability`, `reflection`) e papel (`causer`,
  `instigator`, `any`). Quando causador e instigador são o mesmo holder, seus modificadores
  valem uma vez.
- `interface`: fatores do contato no receptor. Nativos: `zone {name, min_height, max_height,
  multiplier, natures}` (faixa de altura do ponto de contato em relação à origem do holder,
  como cabeça) e `speed {min_speed, full_speed, natures}` (golpe de raspão). `custom` para
  fatores registrados.
- `layers [{bar, protects, natures, percent}]`: uma barra que intercepta componentes que
  subtraem e foram roteados a outra barra (escudo antes da vida). Absorve até `percent` de cada
  componente, limitado ao saldo da camada, e repassa o resto.
- `attributes`: números intrínsecos (`frio`, `dureza`), lidos por Values; um holder pode
  sobrescrevê-los.
- `emitters`: ver abaixo.
- `breaks [{bar, fragments?: {template, count, speed = 2}}]` (versão 5 do documento): vale para
  corpos da mecânica que são holders (`body` ou `body_tag`). Quando a barra zera, o corpo é
  removido e, com `fragments`, lança `count` (1..16) corpos do template para fora, em leque, com
  um pouco de subida. É assim que um caixote racha em lascas e um muro construído cai. O fato
  sai como o evento `broke`. A quebra roda logo depois dos programas, no mesmo tick do golpe, e é
  determinística: o leque gira por um hash do id do corpo.
  - Demo: `show_demo.py breakable` (`examples/influence-breakable.scene.json`).
  - Entidades da cena não quebram assim; para elas, a vitalidade segue o próprio contrato.

## Componentes, pacotes e etapas

Um componente é `{amount, natures[], polarity: subtract|add, bar?}`; um pacote reúne até 16
componentes de uma única causa, com `target`, `causer` e `instigator` (o cubo de gelo e quem o
jogou). Ordem padrão das etapas:

```
emitter → interface → reception → routing → layers → aplicação → recibo → reações
```

As cinco primeiras são peças registradas e sua ordem é dado (`stages`). A validação exige
`routing` e, se presente, `layers` depois dela. Aplicação, recibo e reações sempre fecham o
pacote, nessa ordem.

Decisões adotadas (recomendações do design):

1. **Natureza hierárquica, regra mais específica vence.** Uma regra em `elemental` cobre
   `elemental.gelo` quando não há regra própria para `elemental.gelo`.
2. **Várias naturezas por componente.** Um estilhaço `gelo` + `perfuração` é um componente só.
3. **Recepção com várias naturezas: as regras se multiplicam.** Para cada natureza do componente
   escolhe-se a regra mais específica; cada regra aplica uma vez, em ordem de registro das
   naturezas. Resistir 50% a gelo e 50% a perfuração deixa 25% de um estilhaço.
4. **O emissor de impacto por energia cinética não é ligado por padrão.** Ele existe como
   gerador registrado (`kinetic_impact`) e só atua em quem o declara num emissor.
5. **Propagação de atributos por Links** fica para o marco 3.

### Aritmética

Quantidades são inteiros (0..10¹²). Cada componente carrega um racional exato; fatores
(multiplicadores, zona, resistência, os atributos `combat.damage_*` das habilidades) são
convertidos em pontos-base (1,0 = 10000) e a quantidade só é arredondada, em direção a zero,
quando lida. Isso preserva o arredondamento único de outgoing-damage.md
e reproduz o exemplo do design: 10 de gelo × 1,1 × 1,5 = 16,5 → 16 na interface e 3,3 → 3
depois de 80% de resistência (13 resistidos). Somas `add` entram depois do fator do mesmo
modificador.

`convert` separa a parte convertida num novo componente (natureza e/ou polaridade novas) que
não passa de novo pela recepção. `reflect` retira a parte refletida e cria um pacote de volta
ao instigador (ou ao causador), causa `reflection`, até a profundidade 4.

### Aplicação e recibo

Todos os componentes vivos de um pacote são somados por barra e aplicados uma vez, com
saturação 0..capacidade; camadas são cobradas antes. O pacote é uma transação: ele é
resolvido por completo antes de qualquer escrita e falha sem efeito (alvo desconhecido,
naturezas ou barras inexistentes). Quando polaridades se misturam numa barra, o excedente da
saturação é atribuído aos componentes da direção dominante, os últimos primeiro.

O recibo traz, por componente de trabalho: `requested`, `after_emitter`, `after_interface`,
`after_reception`, `resisted` (negativo quando uma vulnerabilidade amplificou),
`converted_out`/`converted`, `reflected`, `absorbed` e `absorbed_by`, `applied`, `excess`
e `discarded` (`no_profile`, `no_route`, `missing_bar`, `dead`, `budget`). Também traz cada
barra alterada com antes e depois. Os 256 últimos recibos ficam no runtime.

### Eventos

`component_applied`, `bar_zeroed`, `threshold_crossed`, `reflected`, `discarded` e `broke`
(versão 5), numa fila ordenada de 1024 com número de sequência. A engine só publica os fatos; o
que "barra zerou" significa (morte, quebra, derretimento) é decisão do jogo. As exceções são a
vitalidade, que segue o próprio contrato, e os corpos com `breaks`.

## Emissores

Um emissor é dado num perfil:

```json
{"id": "impacto_gelado", "when": {"kind": "contact", "min_speed": 3},
 "target": "other", "other_tags": [],
 "components": [
   {"natures": ["concussao"], "amount": {"kind": "product", "terms": [
     {"kind": "literal", "value": 0.4}, {"kind": "context", "name": "kinetic_energy"}]}},
   {"natures": ["elemental.gelo"], "amount": {"kind": "product", "terms": [
     {"kind": "literal", "value": 5}, {"kind": "attribute", "name": "frio"}]}}]}
```

- `when`: `contact {min_speed}` (evento `impact` da mecânica que envolve o holder, como corpo
  ou como atingido), `entered_medium {}` (evento `entered_medium`, com o holder sendo o corpo
  ou o meio), `pulse {every_ticks, radius?}` (sem raio, no próprio holder ou no alvo padrão;
  com raio, em todo outro holder dentro dele) e `explicit {}` (só pela operação `fire`).
- `target`: `other` (o outro participante) ou `self`.
- `other_tags`: o outro participante precisa ter uma dessas tags (do corpo ou do meio).
- `components` com `amount` como Value, ou `generator {name, params}` de um tipo registrado
  (nativo: `kinetic_impact {natures, polarity, factor, min_speed}` = fator × ½ m v²).

Value: `literal`, `context` (`mass` do corpo causador, `relative_speed` do contato,
`kinetic_energy`), `attribute {name, of: causer|instigator|target, default}`, `product`, `sum`,
`power`, `clamp`; até 8 níveis e 8 termos. O resultado é arredondado ao inteiro mais próximo
e saturado em 0..10¹². Componentes que dão 0 são omitidos.

O evento `impact` e os demais eventos de corpo da mecânica passam a trazer `instigator` (a
entidade de origem do `throw`, ou o `ignore_entity` quando a origem é um ponto) e `mass`.

### Ordem no tick

O passo de influência roda no início de cada tick, depois de limpar os conjuntos de mortes e
revivescimentos do tick e antes de percepção e habilidades. Uma morte causada por um impacto do
tick anterior passa, assim, pelo mesmo tratamento de ciclo de vida (física, NPC, casts) que uma
morte por habilidade. Dentro do passo: variação no tempo das barras, eventos da mecânica em
ordem de sequência (emissores do corpo e depois do outro participante), pulsos em ordem de
holder, reflexões logo após o pacote que as causou. Até 256 pacotes por tick; o excedente é
contado em `dropped.packets`.

## Habilidades

Os efeitos `damage`, `damage_components`, `heal` e `resource` geram componentes resolvidos
pelo mesmo pipeline, dentro da transação do executor:

- Dano: um componente por parcela, polaridade `subtract`, barra fixa na vitalidade. Os
  atributos `combat.damage_dealt.multiplier` e `combat.damage_received.multiplier` entram como
  ganchos nas etapas `emitter` e `reception`. Tags do componente cujo nome é uma natureza
  registrada passam a ser as naturezas dele (por exemplo, a tag `elemental.gelo`).
- Cura: um componente `add` fixo na vitalidade. Recurso: um componente fixo no recurso, com a
  polaridade do sinal de `delta`.
- Com um documento de influência, o perfil do ator de origem contribui modificadores de emissão
  (causa `ability`) e o perfil do destinatário contribui recepção e camadas. Uma conversão de
  gelo em `add` cura no mesmo efeito. As camadas cobradas entram no plano e só são escritas no
  commit, com seus eventos.
- Sem documento de influência, o resultado é idêntico ao de antes: mesmos fatores, mesmo
  arredondamento único, mesma saturação, mesmos recibos (`damage_components`, `applied`,
  `excess`). Cenas, recibos e replays de habilidades não mudam de formato.

`resurrect` continua fora do pipeline. O restante do executor (seleção, entrega, custos, canal,
periódicos) não mudou; programas e estágios são o marco 2.

## Extensão

Seguindo a opção (a) do [modelo de extensão](extension-model.md), etapas, operações de
recepção, fatores de interface e tipos de emissor são traits registradas por nome
(`Stage`, `ReceptionKind`/`ReceptionOp`, `InterfaceKind`/`InterfaceOp`,
`EmitterKind`/`EmitterGenerator`). As peças da engine são registradas pelo mesmo registro:

```rust
ignis::influence::registry::register(|r| {
    r.stage("meu_jogo.penetracao", std::sync::Arc::new(Penetracao));
    r.reception_kind("meu_jogo.absorver_em_mana", std::sync::Arc::new(AbsorverEmMana));
});
```

O jogo registra antes de carregar cenas. Documentos referem-se às peças pelo nome; nomes
desconhecidos falham na validação, antes de qualquer mudança. `inspect` lista os nomes
registrados.

## MCP

Um comando, `influence`, com `operation`:

| Operação | Efeito |
|---|---|
| `inspect` | Documento, naturezas, etapas, registro, barras, 16 recibos e 32 eventos recentes |
| `replace {document}` | Troca o documento (cena pausada; reinicia a simulação como as demais edições) |
| `upsert {natures, bars, profiles, holders, stages}` | Insere ou substitui por ID no documento atual |
| `apply {packet, dry_run}` | Resolve um pacote explícito agora; `dry_run` devolve o recibo sem mudar barras |
| `fire {holder, emitter, target, dry_run}` | Dispara um emissor de um holder num alvo |
| `bars {holder?}` | Barras de um holder ou de todos os instanciados |
| `receipts {after}` / `events {after, kinds}` | Recibos e eventos novos |

Referências a holders: `{"kind": "entity" | "body" | "medium", "id": "..."}`.

Barras, agendas, recibos pendentes e contadores entram no checkpoint nativo (bit a bit) e no
save portátil. `apply`/`fire` sem `dry_run` são gravados no replay no tick em que foram
admitidos e reexecutados por `run_replay` (veja [links.md](links.md#persistência)). Multiplayer
e planeta continuam recusados enquanto há documento de influência. O comando é só local e
offline. Não há painel no editor ainda (MCP primeiro).

## Demo

`examples/influence-ice-cube.scene.json`, só dados. Humano, homem das neves e cavaleiro (NPCs
com vitalidade 100, vista como a barra `vida`), um arremessador com +10% em contato como
instigador, e o template `cubo_gelo` (corpo `point`, 2 kg, sem gravidade, removido no impacto)
com o emissor acima e `frio = 2`. O homem das neves resiste 80% a `elemental.gelo` que
subtrai; o cavaleiro tem a camada `escudo` (30) sobre `vida`. Todos têm a zona `cabeca`
(×1,5) entre 0,55 m e 1,0 m acima da origem. O humano tem a barra livre `vontade_coca`
(40/100, +1 por segundo, limiares `quer_coca` subindo em 50 e `satisfeito` descendo em 10).

Pelo MCP (`engine_command`):

```json
{"op": "load_scene", "path": "examples/influence-ice-cube.scene.json"}
{"op": "mechanics", "operation": {"op": "act", "actions": [
  {"action": "throw", "id": "cubo0", "template": "cubo_gelo",
   "origin": {"kind": "entity", "id": "arremessador", "offset": [-4, 0.7, 1]},
   "direction": [0, 0, 1], "speed": 10, "ignore_entity": "arremessador"},
  {"action": "throw", "id": "cubo1", "template": "cubo_gelo",
   "origin": {"kind": "entity", "id": "arremessador", "offset": [0, 0.7, 1]},
   "direction": [0, 0, 1], "speed": 10, "ignore_entity": "arremessador"},
  {"action": "throw", "id": "cubo2", "template": "cubo_gelo",
   "origin": {"kind": "entity", "id": "arremessador", "offset": [4, 0.7, 1]},
   "direction": [0, 0, 1], "speed": 10, "ignore_entity": "arremessador"}]}}
{"op": "step", "ticks": 60}
{"op": "influence", "operation": {"op": "receipts"}}
```

Resultado medido (cubo a 10 m/s; concussão 40 e gelo 10 emitidos):

| Etapa | Humano | Homem das neves | Cavaleiro |
|---|---|---|---|
| Emissor (+10%) | 44 + 11 | 44 + 11 | 44 + 11 |
| Interface (cabeça ×1,5) | 66 + 16 | 66 + 16 | 66 + 16 |
| Recepção | 66 + 16 | 66 + 3 (13 resistidos) | 66 + 16 |
| Camadas | — | — | escudo absorve 30 da concussão |
| Aplicação | vida 100 → 18 (−82) | vida 100 → 31 (−69) | escudo 30 → 0, vida 100 → 48 (−52) |

Depois, `{"op": "step", "ticks": 600}` leva `vontade_coca` de 40 a 50 e emite
`threshold_crossed quer_coca`; um pacote explícito de bebida
(`{"op": "influence", "operation": {"op": "apply", "packet": {"target": {"kind": "entity",
"id": "humano"}, "components": [{"amount": 45, "natures": ["bebida"]}]}}}`) leva a barra a 5 e
emite `satisfeito`. Com `upsert` trocando a regra do homem das neves por
`convert {polarity: add}`, o mesmo gelo passa a curá-lo; com `reflect {percent: 50}` em
concussão no cavaleiro, metade volta ao instigador como um novo pacote.

## Fora do marco 1 e desvios do design

- **Propagação por Anchors/Links** (anel para o portador, força do portador para a arma): marco 3.
- **Status** (encharcado, em chamas) e **meio/ambiente** como origem de modificadores não estão
  ligados; um meio pode ter perfil e emissores (`entered_medium`, `pulse`), mas não modifica
  pacotes de terceiros.
- **Interface:** zona é uma faixa de altura do ponto de contato, não um osso ou colisor por parte
  do corpo; não há ângulo, penetração nem material atingido (o gancho `custom` existe).
- **Crítico com RNG** não foi implementado.
- **Recibos de habilidades** continuam no formato do executor (`damage_components` com
  multiplicadores e `adjusted`); absorção por camada e conversão aparecem na mudança de
  vitalidade e nas barras, não num recibo de influência por componente. Eventos de limiar da
  vitalidade alterada por habilidades não são emitidos (as mortes seguem em `inspect_vitality`).
- **Rota natureza → barra em habilidades:** os efeitos antigos fixam a barra (vitalidade ou o
  recurso). Uma rota do perfil não desvia dano de habilidade para outra barra.
- **Value** não lê barras nem os atributos de combate do registro de atributos; lê atributos
  do perfil e o contexto.
- `relative_speed` vem do `impact.value` da mecânica: para corpos `point` é a velocidade no
  impacto; para corpos `rigid` é a variação de velocidade medida no tick (pode passar da
  velocidade de chegada quando o corpo quica).
- Pacotes de impacto são resolvidos um tick depois do impacto (início do tick seguinte), pelo
  motivo descrito em "Ordem no tick".
