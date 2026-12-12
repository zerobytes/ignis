# Fila das lacunas (caminho C)

Lacunas que sobraram das frentes de habilidades, influência e extensão. Cada item fecha com
build, clippy, demo pelo MCP e PR com merge direto, um por vez, nesta ordem. Sem testes
automatizados (ver `CLAUDE.md`).

## Feito

| Item | Resumo | PR |
|---|---|---|
| — | Painel Extensões e `ignis.extensions` | [#59](https://github.com/zerobytes/ignis/pull/59) |
| j | Abas Formulário e JSON no painel Habilidades, com o formulário gerado do esquema | [#58](https://github.com/zerobytes/ignis/pull/58) |
| i | `ui {op: hud}`: o documento de UI de jogo desenha o HUD sobre a viewport | [#57](https://github.com/zerobytes/ignis/pull/57) |
| h | protocolo 9: deixas replicadas (partículas, sons, rótulos) e predição do jogador local | [#56](https://github.com/zerobytes/ignis/pull/56) |
| g | `kick` no status: o recuo chuta a câmera do jogador e volta | [#55](https://github.com/zerobytes/ignis/pull/55) |
| f | `ride {steer}`: a entrada do jogador montado guia a montaria | [#54](https://github.com/zerobytes/ignis/pull/54) |
| e | `order` para invocados: seguir, ficar, atacar um alvo, livre | [#53](https://github.com/zerobytes/ignis/pull/53) |
| d | `drop` e `pick`: itens largados viram corpos da mecânica e voltam ao inventário | [#52](https://github.com/zerobytes/ignis/pull/52) |
| c | `breaks` na influência: corpos da mecânica quebram ou somem quando uma barra zera, com fragmentos | [#51](https://github.com/zerobytes/ignis/pull/51) |
| b | Campos com `blocks_vision`: a fumaça esconde da visão dos NPCs quem está atrás dela | [#50](https://github.com/zerobytes/ignis/pull/50) |
| a | Posições da influência sem busca quadrática: `influence_programs` de 88 para 49 ms/tick em debug | [#49](https://github.com/zerobytes/ignis/pull/49) |

## Itens

### a. Lentidão de `npc-population-scale` em debug — `feito`

A cena ficou ~33% mais lenta em debug ao longo das frentes de habilidades e influência. Perfilar
pelo perfil por fase do tick, achar a causa e corrigir se possível.

Resultado: o `sample` do macOS mostrou que quase todo o custo de `influence_programs` estava em
`influence_positions`, refeito a cada pacote entregue. Dentro dele, `Compiled::entity_holder`
fazia uma busca linear para cada portador, e uma busca linear nas entidades rodava para cada
portador sem corpo: quadrático no número de portadores. Agora `entity_holder` usa um índice por
id, e as posições saem de uma só passada pelas entidades.

Em debug, `influence_programs` caiu de 88 para 49 ms por tick e o tick inteiro de 330 para
295 ms. O resto do tick é de atores: controlador de personagem do rapier e percepção dos NPCs,
custos que já existiam antes.

### b. Fumaça bloqueando a visão dos sensores — `feito`

Campos (`Field`) com bloqueio de visão: os sensores de NPC não enxergam através de uma nuvem de
fumaça enquanto ela existe.

Resultado: `blocks_vision` no campo (programas versão 19). Os campos vivos com essa marca vão para
o `ProgramSense` dos sensores. A visão de um ator e os clarões só valem se o segmento do olho ao
ponto não cruzar nenhum desses cilindros. A fumaça de `program-fields` passou a bloquear, e a demo
nova é `smoke`.

### c. Estruturas e corpos destrutíveis — `feito`

Estruturas, muros e corpos da mecânica recebem barras da influência. Ao zerar, quebram ou somem
por regra de dados.

Resultado: `breaks` no perfil da influência (versão 5). Os corpos já podiam ser holders. Agora,
quando a barra zera, o corpo é removido e pode lançar fragmentos, e o evento `broke` registra a
quebra. Estruturas e muros construídos são corpos fixos e quebram do mesmo jeito. Entidades da
cena seguem com a vitalidade. Demo: `breakable`.

### d. Itens soltos no mundo — `feito`

Largar um item do inventário no chão e pegá-lo de volta.

Resultado: `world` no item (template de corpo) e as operações `drop` e `pick` (programas
versão 20). O item solto é um corpo da mecânica; o runtime guarda qual item e quantos ele tem,
em checkpoint, save portátil e replay.

### e. Ordens para invocados — `feito`

O dono manda o invocado seguir, atacar um alvo ou ficar.

Resultado: a operação `order` com `follow`, `stay`, `attack {target}` e `free`. Seguir e ficar
põem o destino de navegação por cima do que os objetivos escolheram. Atacar dá ao invocado uma
marca do alvo, e os objetivos de combate dele fazem o resto.

Achado à parte: o save portátil difere do checkpoint na altura dos personagens em ~1e-6 m logo
após carregar (também sem invocações). Já existia antes deste item e não afeta o estado dos
programas.

### f. Montaria com o controle do jogador — `feito`

Montar passa a entrada do jogador para a montaria.

Resultado: `ride {steer: true}` (programas versão 21). Enquanto o jogador está montado, a entrada
dele vira a velocidade da montaria, na velocidade de NPC dela e com a razão corrida/caminhada do
jogador. A montaria vira para onde anda, e o cavaleiro vai junto. Sem `steer`, um ride continua
sendo só carregar, para que um monstro que agarra o jogador não passe a ser guiado por ele.

### g. Recuo na câmera — `feito`

O recuo de uma arma move a câmera do jogador.

Resultado: `kick` no status (programas versão 22). Cada aplicação soma pitch e yaw, com um yaw
sorteado de forma determinística, ao chute de visão do ator. O chute volta a zero por meia-vida. A
câmera do jogador soma o chute, e o HUD o publica para os clientes.

### h. Multiplayer: deixas e predição — `feito`

Partículas e sons das deixas chegam ao cliente. Predição simples do jogador local, se couber.

Resultado: protocolo 9 e conteúdo 17. As deixas do host chegam ao cliente: ele desenha as
partículas, toca os sons no dispositivo e mostra os rótulos. O cliente também desenha o jogador
local à frente dos quadros, na direção da entrada que segura, por até 0,2 s. É só extrapolação,
sem reconciliação.

### i. HUD da UI de jogo — `feito`

A UI de jogo desenha o HUD a partir do comando `hud`: barras, recargas, cargas e status.

Resultado: `ui {op: hud, actor}` liga o documento de UI de jogo ao `hud` do ator, com as ligações
`hud.bar.*`, `hud.slot.*`, `hud.statuses` e `hud.inventory`, e o editor o desenha sobre a
viewport. No cliente remoto, as ligações vêm do HUD do dono. O exemplo é
`examples/ui-hud.ignis-ui`.

### j. Formulários no painel Habilidades — `feito`

Formulários campo a campo, gerados a partir dos esquemas, no painel Habilidades do editor.

Resultado: a aba **Formulário** do painel monta a entrada com o mesmo gerador de formulários das
ferramentas do editor, a partir do esquema do documento de programas. A aba **JSON** continua
disponível, e as duas editam o mesmo rascunho.

### Depois: painel de extensões no editor — `feito`

Componentes, comandos e sistemas registrados e versões das extensões no editor, com paridade no
MCP.

Resultado: `ignis.extensions` (MCP) e o painel **Extensões…** do editor mostram a mesma leitura:
extensões com versões, a versão gravada na cena, o uso pela cena e as peças de cada uma. Os
comandos rodam a partir de um formulário gerado do esquema deles, pelo mesmo `extension`.

