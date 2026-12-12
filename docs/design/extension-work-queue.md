# Fila de trabalho da extensão da engine

Fila viva, em ordem. Cada item fecha como um marco:

1. um commit;
2. PR para a `main`, com merge na hora;
3. atualização do status aqui.

Status: `feito`, `em andamento`, `próximo` ou `na fila`.

Direção: opção (a) do [modelo de extensão](../extension-model.md), registros de traits em Rust.
Um jogo é um crate que depende da `ignis-engine`, registra as próprias peças por nome antes de
carregar cenas e liga o `Service` (MCP e janela) como a engine faz. As peças nativas usam os
mesmos registros. Nada aqui é código de um jogo: o jogo de prova fica fora deste repositório.

## O que já existe

| Ponto | Hoje |
|---|---|
| Influência | Estágios, recepções, fatores de contato e emissores registráveis (`influence::registry::register`) |
| Programas | Formas, portadores, efeitos e fontes de mira registráveis (`programs::registry::register`), com `custom {name, params}` no documento |
| Criaturas | Registro próprio (`creature::registry`) |
| Eventos | `Service::on_mechanics_event` entrega eventos da mecânica a um listener do jogo, que devolve comandos |
| Janela por comando | `open_window {editor?}` já abre a janela nativa numa sessão `--mcp` sem janela (uma por processo). A linha "Showing results" do modelo de extensão estava desatualizada |

## Feito

| Marco | Conteúdo | PR |
|---|---|---|
| 5 | Jogo externo de pesca (`../ignis-pesca`) com peças próprias; leitura de eventos da mecânica para sistemas | [#48](https://github.com/zerobytes/ignis/pull/48) |
| 4 | Versão de dados por extensão na cena (147), com migração ao carregar e recusa de versão mais nova ou de extensão ausente | [#47](https://github.com/zerobytes/ignis/pull/47) |
| 3 | Sistemas registráveis em quatro fases do tick, em ordem de nome, no perfil por fase | [#44](https://github.com/zerobytes/ignis/pull/44) |
| 2 | Comandos registráveis: `extension {name, params}`, uma ferramenta MCP por comando, gravação no replay e o nativo `ignis.registries` | [#42](https://github.com/zerobytes/ignis/pull/42) |
| 1 | Componentes registráveis (cena 146), comando `components`, saves e replay, filtro e efeito nos programas (versão 18) | [#41](https://github.com/zerobytes/ignis/pull/41) |

## Fila

### 1. Componentes de entidade registráveis — `feito` ([components.md](../components.md))

Hoje `Entity` é uma struct fixa. Um jogo precisa guardar estado seu numa entidade (combustível,
posse da bola, isca no anzol) sem editar a engine.

- `Entity.components`: mapa `nome -> valor JSON`, persistido na cena;
- trait `ComponentKind { validate(value, scene), schema() }` registrada por nome; uma cena com um
  componente desconhecido é recusada ao carregar;
- estado vivo do componente na simulação, no checkpoint, no save portátil e no replay (o valor
  validado; o jogo muda pelo comando, nunca por fora);
- comando `components {op: kinds | inspect | set | remove}` no dispatcher, validado antes de
  mudar (o editor ainda não tem painel; o comando é o mesmo que ele usará);
- leitura pelos programas: filtro de consulta por componente presente, e o efeito `component`
  para pôr ou tirar.

### 2. Comandos e ferramentas MCP registráveis — `feito` ([extensions.md](../extensions.md))

- trait `CommandKind { description(), schema(), execute(&mut Engine, params), recorded() }`
  registrada por nome; a própria peça valida os parâmetros (`parse` com `deny_unknown_fields`);
- comando `extension {name, params}` no dispatcher;
- o esquema MCP junta os esquemas registrados (as ferramentas do jogo aparecem no `tools/list`);
- gravação no replay como os outros comandos de runtime.

### 3. Sistemas com ordem declarada — `feito` ([extensions.md](../extensions.md#sistemas))

- trait `SystemKind { phase(), description(), step(&mut Simulation) }` registrada por nome, com
  fase declarada: depois dos programas, antes da física, depois da física e fim do tick;
- a ordem dentro de uma fase é a do nome, determinística;
- entra no perfil por fase do tick (`extensions`);
- os sistemas leem e escrevem pelo mesmo caminho validado (componentes e `act` da mecânica), e o
  estado deles fica em componentes.

### 4. Versão de formato por extensão — `feito` ([extensions.md](../extensions.md#versão-dos-dados-de-uma-extensão))

- cada extensão declara nome e versão (`ExtensionKind`); as peças com o prefixo `<nome>.` são dela;
- a cena guarda `extensions: {nome: versão}` dos dados que usa (cena 147); carregar uma extensão
  não registrada ou com versão maior é recusado, e uma menor passa pelo `migrate` da extensão;
- checkpoint, save portátil e replay levam a cena com as mesmas versões.

### 5. Prova com um jogo externo — `feito` ([extensions.md](../extensions.md#prova-um-jogo-de-pesca-por-fora))

Um crate de jogo fora deste repositório (por exemplo `../ignis-tools-demo`) que:

- registra um efeito, um portador e um componente próprios;
- monta uma vara de pesca e um arpão por dados mais listeners;
- é usado e inspecionado pelo MCP, com a janela aberta por `open_window`.

Aceite: nenhuma linha desta engine muda para o jogo funcionar; build, clippy e a demo do jogo
rodam; replay, checkpoint e save portátil devolvem o mesmo estado com as peças do jogo.

Resultado: o crate `../ignis-pesca`, fora do git, registra versão, três componentes, um portador,
um efeito, um sistema e um comando. A prova achou uma lacuna: um sistema não lia os eventos da
mecânica. Ela foi fechada com `Simulation::mechanics_events_after`, a única linha de engine que o
jogo pediu. Fora isso, nada mudou na engine para ele.
