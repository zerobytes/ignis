# Coisas presas em coisas — Marcos 3 e 4 (mecânica versão 2, cena 142)

Este é o contrato implementado das peças de ligação da camada L2 do
[design de habilidades](design/abilities-architecture.md): Anchor, Link e Assembly. Ele também
cobre segurar e soltar, e a propagação de atributos declarada por Link, que o
[pipeline de influência](design/influence-pipeline.md) previa.

Corda, corrente, haste, dobradiça, mola, trilho e solda não são tipos diferentes. São valores de
parâmetro de uma mesma família: o **Link**. Um nunchaku, uma kusarigama, uma vara de pesca e um
anel no dedo são montados com as mesmas peças.

Código:

| Arquivo | Conteúdo |
|---|---|
| `src/mechanics/links.rs` | Documento e validação: sockets, templates de Link, Links, Assemblies, instâncias e grab |
| `src/physics/mechanics_links.rs` | Runtime: escolha do resolvedor, juntas, recolher, deslizar, segurar e soltar, eventos e propagação |
| `src/physics/mechanics.rs` | Integração com a corda XPBD, os corpos e as ações da mecânica |
| `src/physics/mechanics_collision.rs` | Grupos de colisão e filtro de pares (quem segura, partes de uma Assembly) |
| `src/physics/mechanics_portable.rs` | Mecânica no save portátil: poses, juntas e reconstrução |
| `src/physics/mechanics_structure.rs` | Peças de construção: vizinhança, chão, apoio, carga e queda |
| `src/programs/registry.rs` | Portador `assembly` dos programas |

## Documento

O documento `mechanics` passa à **versão 2**. Documentos versão 1 continuam carregando iguais. Os
campos novos exigem a versão 2 e cena 142, e são omitidos ao salvar quando vazios:

| Campo | Conteúdo | Limite |
|---|---|---|
| `sockets` | Pontos nomeados em entidades físicas da cena: `{entity, name, offset}` (a mão direita, o cinto) | 64 |
| `link_templates` | Parâmetros de Link | 64 |
| `links` | Links presentes no início da simulação | 128 |
| `assemblies` | Grafos de corpos e Links autorados como um objeto | 32 |
| `instances` | Assemblies presentes no início: `{id, assembly, position, rotation}` | 64 |
| `entity_collision` | Grupos de colisão de entidades da cena: `{entity, collision}` (abaixo) | 256 |

Um template de corpo também aceita `collision {groups, ignores}` (abaixo).

### Anchor

Onde uma ponta de Link (ou de corda) se prende.

| `kind` | Ponto |
|---|---|
| `point {position}` | Ponto fixo do mundo |
| `entity {id, offset}` | Entidade física da cena, com deslocamento no referencial dela |
| `body {id, offset}` | Corpo da mecânica (colocado, lançado ou parte de uma instância), com deslocamento no referencial dele |
| `socket {entity, name}` | Socket declarado de uma entidade |
| `free` | Ponta solta (só Links flexíveis) |

Dentro de uma Assembly, `body` nomeia uma **parte** e `point` é relativo à origem da instância.

Uma posição ao longo de um Link é uma `attachment` de Link flexível: `{body, at, slide}`. O
`at` é a distância em metros desde o início. Com `slide: true`, o corpo corre livre ao longo da
linha (uma boia, uma conta) e só é mantido sobre ela. Sem isso, fica preso naquele ponto (um
chumbo).

### Template de Link

| Campo | Padrão | Significado |
|---|---|---|
| `distance {min, max}` | `0, 0` | Distância permitida entre as âncoras, em metros. `0, 0` prende um ponto no outro. `min < max` deixa folga (corda rígida). `min = max > 0` é uma haste |
| `segments` | `0` | `0` resolve o Link como **uma junta**. `2..256` simula uma **cadeia flexível** com esse número de partículas (corda, corrente, linha) |
| `stretch_compliance` | `0` | Elasticidade (m/N). Na cadeia é a complacência XPBD. Na junta, a distância vira mola de rigidez 1/complacência |
| `bend` | `free` | Flexão nos dois eixos transversais: `free`, `locked` ou `limit {min_degrees, max_degrees}`. Na cadeia, é o maior ângulo entre segmentos vizinhos: `locked` deixa a linha reta (vara rígida), `limit` usa o maior módulo dos dois limites |
| `bend_compliance` | `0` | Cadeia: complacência XPBD da flexão (1/N). `0` é rígida; valores maiores deixam a flexão ceder sob carga |
| `twist` | `free` | Torção em torno do eixo do Link (ou da dobradiça) |
| `hinge_axis` | — | Eixo de dobradiça no referencial do corpo inicial. Só a rotação em torno dele fica livre, dentro de `twist` |
| `slide_axis` | — | Eixo de trilho. Translação ao longo dele dentro de `distance` |
| `spring {stiffness, damping, target}` | — | Mola ao longo do Link (N/m, alvo em metros) ou em torno da dobradiça (N·m/rad, alvo em graus) |
| `motor {max_force, stiffness, damping}` | `stiffness 4000`, `damping 200` | Cena 152. Junta motorizada de uma dobradiça ou de um trilho (não junto com `spring`), comandada pela ação `drive`. Os ganhos agem na aceleração (escalados pela massa efetiva da junta): os padrões seguram um braço carregado com menos de 1° de erro. `max_force` (N no trilho, N·m na dobradiça) é o máximo que o motor aplica: carga maior faz o motor ceder |
| `reel {min, max, force}` | — | O Link pode mudar de comprimento pela ação `reel`. O recolher para enquanto a força passa de `force` |
| `break_force` | — | Rompe acima dessa força (N): `link_broke` |
| `tension_event` | — | Emite `link_tension` cada vez que a força passa disso |
| `linear_density`, `damping`, `radius`, `material_density`, `collides`, `color` | | Cadeia: massa por metro, amortecimento, raio de colisão e desenho, flutuação e colisão com o mundo |
| `propagate` | `[]` | Atributos que o Link passa adiante (detalhes abaixo) |

**O resolvedor é escolhido pelos parâmetros, não por um nome:**

- Com `segments ≥ 2`, o Link é a corda XPBD que já existia. O template vira internamente um
  template de corda (`link:{id}`), com o mesmo id do Link. Cordas e lançamentos com corda da
  versão 1 continuam iguais.
- Os outros Links viram **uma junta do Rapier**. Os eixos travados, os limites e os motores vêm de
  `distance`, `bend`, `twist`, `hinge_axis`, `slide_axis`, `spring` e `stretch_compliance`. O
  referencial da junta é o mesmo nos dois corpos no momento da criação, então uma solda mantém a
  pose em que foi feita.
- As juntas desligam o contato entre os dois corpos que ligam.

Exemplos de valores:

| Peça | Parâmetros |
|---|---|
| Solda (anel no dedo, arma na mão) | `bend: locked, twist: locked` |
| Rótula (ombro, cadeira pendurada) | `bend: free` |
| Dobradiça elástica (vara que verga) | `hinge_axis`, `twist: limit ±25°`, `spring` |
| Haste (cabo de martelo longo) | `distance {min: 0.55, max: 0.55}` |
| Corrente curta | `segments: 8, distance {max: 0.25}` |
| Linha de pesca | `segments: 40, distance {max: 25}, reel {...}, linear_density: 0.002` |

### Assembly

Formato: `{id, tags, parts: [{id, template, offset, rotation, fixed}], links, grip, self_collision}`.

- As partes são templates de corpo rigid.
- Os Links ligam partes entre si ou partes ao mundo.
- `grip {part, offset}` é onde uma mão segura a Assembly.
- Uma instância `X` cria os corpos `X.{parte}` e os Links `X.{link}`.
- Instâncias nascem do documento (`instances`) ou da ação `spawn`.
- `self_collision: false` faz as partes de cada instância não colidirem entre si (padrão `true`).

## Ações

Ações novas de `mechanics {operation: {op: "act"}}`, validadas na hora e aplicadas no tick
seguinte:

| `action` | Efeito |
|---|---|
| `spawn {id, assembly, position, rotation, velocity, instigator?}` | Instancia uma Assembly. Todas as partes ganham a velocidade dada. `instigator` é creditado pelo que as partes acertarem |
| `attach {link}` | Cria um Link entre duas âncoras agora |
| `detach {link}` | Remove um Link. Os corpos ficam |
| `grab {holder, socket?, offset, target, template, id?, reach}` | O `holder` segura o `target` com um Link do `template` (detalhes abaixo) |
| `drop {holder}` | Solta tudo o que o holder segura |
| `reel {rope, speed}` | Agora vale também para Links: cadeias pela corda, juntas pelo limite ou alvo da distância |
| `impulse {body, impulse, at?, angular}` | `at` aplica o impulso num ponto do corpo, o que também o gira. `angular` aplica impulso angular. Agora vale também para entidades dinâmicas da cena |
| `drive {link, position?, velocity?}` | Cena 152, Links com `motor`. Só `position`: vai até ela e segura (graus na dobradiça, metros no trilho, contados da pose em que a junta foi criada). `position` e `velocity`: a posição segurada anda até lá nessa taxa, como um cilindro hidráulico. Só `velocity`: gira ou desliza nessa velocidade (roda, guincho). Sem nenhum dos dois, a junta fica livre |
| `belt {body, speed}` | Cena 152, corpos cujo template tem `belt`: velocidade da superfície em m/s ao longo do eixo da esteira |

Na ação `grab`:

- `target` é um corpo da mecânica ou **qualquer entidade dinâmica da cena** (uma cadeira).
- Se o alvo for parte de uma Assembly com `grip`, a mão pega pelo grip.
- O alvo, e tudo o que estiver ligado a ele, é levado até a mão, junto com as cordas. Com
  `distance.max > 0` no template, fica pendurado a essa distância abaixo da mão.
- A ação é recusada se o grip estiver a mais de `reach` (2 m por padrão) ou se o id do Link
  (`{holder}.grip` por padrão) já existir.

## Segurar e golpear

Quem segura vira o **instigador** de tudo o que segura: do corpo pego e do que estiver ligado a
ele por Links (as duas pontas do nunchaku). O impacto de um corpo segurado gera o pacote de
influência dos emissores do perfil dele, com:

- `causer`: o objeto que bateu;
- `instigator`: quem segura;
- causa `contact`.

Entidades da cena seguradas (a cadeira) passam a gerar eventos `impact` em nome delas. Isso vale
quando a velocidade muda mais de 1,5 m/s além da gravidade, com contato ativo e com algo que não
seja quem segura. O holder de influência delas é a própria entidade (`entity:cadeira`).

Soltar mantém o último instigador, então o objeto arremessado continua creditado a quem o soltou.

## Propagação de atributos

Cada regra de `propagate` diz quais atributos passam, em que sentido e com que fator:
`{attributes, direction: start_to_end | end_to_start | both, factor}`.

- A cada tick, antes do passo de influência, a engine percorre o grafo de Links vivos.
- Cada holder passa os **próprios** atributos listados aos holders ligados a ele.
- Os fatores se multiplicam ao longo do caminho, até quatro Links, sem passar duas vezes pelo
  mesmo nó.
- Num caminho de vários Links, só seguem os atributos listados em todos eles.
- O valor recebido **soma** ao do receptor.

Ligações usadas na demo:

- Anel (`usar`, `end_to_start`, `poder`): o anel no dedo soma o `poder` dele ao de quem o usa.
- Arma na mão (`pegada`, `start_to_end`, `forca`): a força de quem segura chega à arma.
- Corrente do nunchaku (`both`, `forca`): a força chega também à segunda ponta.

O resultado aparece onde quer que a influência leia atributos: emissores de impacto (`causer` é a
arma), programas (`causer` é o ator) e recepção. Links rompidos não propagam.

## Programas: portador `assembly`

Formato: `{assembly, speed, offset, pitch_degrees, tether: {template, part, socket?, length?}}`.

- O portador instancia a Assembly na frente do ator, virada para a direção da seleção, com
  `speed` em todas as partes.
- O impacto de qualquer parte é uma entrega.
- O `tether` prende uma parte ao socket do ator com um Link desse template. A kusarigama é uma
  lâmina com uma corrente presa na mão.
- O efeito `reel {stage}` recolhe o tether.

O gatilho `impact` ganhou o campo `hit`, que distingue o que foi atingido:

- `any` (padrão);
- `actor`: NPC, jogador ou algo com vitalidade;
- `surface`: qualquer outra coisa.

Com uma lâmina `stick_on_impact`:

- acertar um ator prende a lâmina nele, e recolher **puxa o alvo**;
- acertar o chão ou uma parede prende a lâmina ali, e recolher **puxa o próprio ator**.

## Filtro de colisão

Três regras, todas por dados, valem para qualquer corpo ou entidade:

1. **Quem segura não colide com o que segura.** Enquanto um Link de `grab` existe (sem romper),
   os colisores do holder não tocam o corpo segurado nem nada ligado a ele por Links. A segunda
   ponta do nunchaku passa pelo guerreiro em vez de acertá-lo.
2. **Partes de uma Assembly com `self_collision: false`** não colidem entre si.
3. **Grupos nomeados.** `collision {groups, ignores}` num template de corpo ou numa regra de
   `entity_collision` coloca o corpo nos grupos e o faz ignorar os grupos listados. A exclusão é
   mútua: basta um dos dois lados ignorar o grupo do outro.

| Nome | Uso |
|---|---|
| Grupos declarados | Até 30 nomes (rótulos), com bits 1..30 na ordem alfabética; até 8 grupos e 8 ignores por regra |
| `body` | Todo corpo da mecânica |
| `default` | Colisores da cena sem regra própria, assim que algum grupo é declarado |

Sem nenhum grupo declarado, nada muda: os corpos da mecânica continuam fora do grupo `body` uns
dos outros só no que já era a regra da versão 1. As regras 1 e 2 são pares excluídos via gancho
de contato do Rapier, recalculados antes de cada passo. As partículas das cadeias respeitam as
mesmas exclusões dos corpos que prendem, e o controlador de personagem também. `mechanics
inspect` mostra `excluded_contact_pairs`.

## Veículos e braços

Peças da cena 152 para máquinas montadas por dados, sem um tipo "veículo":

- **Cilindro** (`shape {kind: "cylinder", radius, half_height}`), em torno do eixo Y do corpo:
  uma roda é um cilindro girado 90° numa Assembly, preso ao chassi por um Link com
  `hinge_axis` e `motor`, e anda com `drive {velocity}`.
- **Esteira** (`belt {axis}` no template de corpo): a superfície do corpo corre ao longo do eixo
  (no referencial do corpo) na velocidade da ação `belt`, e arrasta o que toca. A face de baixo
  de uma esteira corre para trás quando a máquina anda para frente: `speed` positivo no eixo +X
  leva a máquina para −X. Velocidades diferentes nas duas esteiras fazem a curva.
- **Braço**: dobradiças com `motor`, comandadas por `drive {position, velocity}`.
- **Atrito por material**: no terreno escavável, cada material pode ter `friction`; o contato
  usa o menor entre o do material e o do corpo (veja [earthwork](earthwork.md)).
- **Corpo de várias formas** (cena 157): `parts` no template de corpo acrescenta até 16 formas
  `{shape, offset, rotation}` (rotação em graus XYZ) à `shape`, no referencial do corpo. O colisor
  vira um composto, oco onde as partes deixam espaço: uma caçamba é um fundo (`shape`) com as
  costas e duas laterais. A massa (`mass_kg`) se distribui pelo volume de todas as formas;
  empuxo, arrasto e o tamanho usado no lançamento contam todas. Corpos pontuais e peças de
  construção não têm partes.
- Os corpos rígidos da mecânica são desenhados como malhas (caixa, cilindro, esfera, e o
  conjunto das partes) que giram com o corpo.

Medido pelo MCP (release, macOS):

| Teste | Resultado |
|---|---|
| Carro de 4 rodas (800 kg, rodas de 0,4 m, `drive` a −360°/s, alvo 2,5 m/s) em chão de atrito 0,9 | 1,9 m/s em 1 s, 2,5 m/s em 2 s |
| O mesmo em chão de atrito 0,1 e 0,02 | 0,95 e 0,19 m/s em 1 s (aceleração = atrito × g: as rodas patinam) |
| Máquina de esteiras, `belt` 2 m/s nas duas | 1,9 m/s para trás do eixo; 2 e 0,5 m/s fazem curva |
| Braço de 2 juntas (lança de 300 kg e 3 m, braço de 150 kg e 2 m), `max_force` 50 kN·m | Segue 30/−45°, 45/−90° e −10/20° com erro ≤ 1°; `position 40, velocity 20` sobe a 20°/s; com 6 kN·m o motor cede; sem `drive` a junta cai livre |
| Checkpoint com o carro e com a máquina de esteiras andando | Idêntico; save portátil: 1,6 cm (carro) e 30 cm (esteiras, caixas que deslizam no chão) depois de 2 s |

## Peças de construção (cena 154)

Uma parede, um pilar, uma viga, uma laje ou uma escada é um corpo da mecânica cujo template tem
`piece`. Não há tipos de peça: a forma e os números do template fazem cada uma.

| Campo de `piece` | Padrão | Significado |
|---|---|---|
| `foundation` | `false` | Pode apoiar-se no chão: terreno escavável, terreno e corpos fixos da cena. No terreno escavável, o chão sustenta a peça se alcança a base dela sob o meio ou sob três dos quatro cantos; escavada por baixo do meio e de dois cantos, ela tomba |
| `vertical_loss` | `0.05` | Apoio perdido ao chegar a esta peça vindo de uma peça abaixo dela, em (0, 1] |
| `horizontal_loss` | `0.25` | Apoio perdido ao chegar vindo de uma peça ao lado, em (0, 1] |
| `min_support` | `0.1` | Abaixo deste apoio a peça cai |
| `capacity_kg` | — | A maior massa que a peça carrega: a sua, a que está sobre ela e a que as peças que ela segura passam para baixo. Acima disso ela quebra |
| `bonded` | `false` | Cena 156. Peça **ligada** às que toca (concreto armado, aço soldado): recebe apoio também das peças ao lado e pode ficar em balanço. Sem isso a peça é **solta** |

Como funciona:

- Uma peça **solta** (o padrão desde a cena 156) só se apoia no que está embaixo dela: nas peças
  cujo topo encosta na sua base. Ela fica de pé enquanto o seu meio estiver dentro do contorno
  das áreas onde descansa sobre peças em pé. Uma viga solta sobre dois pilares cai quando um
  pilar cai, e gira sobre o pilar que ficou. Uma viga solta com o meio sobre um pilar só fica
  equilibrada. Uma peça solta também só passa a sua carga para o que está embaixo.
- Uma peça **ligada** (`bonded`) recebe apoio de qualquer vizinha, como uma estrutura monolítica:
  é o que deixa uma viga em balanço. Nas cenas 154 e 155 todas as peças se comportavam assim; ao
  abrir uma delas, marque `bonded` nas peças que devem continuar em balanço.
- Peças ficam **fixas** enquanto têm apoio. Duas peças se tocam a até 2 cm uma da outra. Uma
  fundação que toca o chão tem apoio 1. O apoio de cada outra peça é o melhor caminho até o chão:
  cada peça atravessada desconta a perda da peça que recebe, a vertical quando o caminho sobe e a
  horizontal quando vai de lado.
- A **carga** de cada peça é a sua massa mais o que se apoia nela. Essa carga desce dividida
  igualmente entre as peças vizinhas com mais apoio, até o chão. O que se apoia sobre uma peça é
  medido pelos contatos, calibrados para que o corpo parado pese o que pesa; uma pilha passa o
  peso de cima para baixo.
- Sem apoio suficiente, a peça **cai**: vira um corpo dinâmico e cai inteira. Acima da
  capacidade, ela **quebra**: é removida. Os dois casos emitem o evento `collapsed`, com o apoio
  ou a carga em `value`. Um jogo pode deixar destroços a partir desse evento.
- O apoio é recalculado quando uma peça aparece ou some, quando o terreno escavável muda e a cada
  30 ticks. A carga é conferida a cada 6 ticks.
- Peças fazem parte do mundo: qualquer corpo da mecânica colide com elas, a não ser que o
  template delas declare grupos de colisão.
- `inspect` da mecânica traz `structure`: peças em pé, total de colapsos e, por peça, se toca o
  chão, o apoio, a carga e quantas vizinhas ela toca.

Medido pelo MCP (release), com pilares de 2 m sobre terreno escavável e vigas de 3 m:

| Teste | Resultado |
|---|---|
| Viga solta sobre dois pilares soltos; um pilar é removido | A viga cai no mesmo passo, gira sobre o outro pilar e para inclinada |
| Viga solta em balanço, com o meio 1,4 m fora do pilar | Cai no primeiro passo; a mesma viga `bonded`, sobre um pilar `bonded`, fica |
| Viga solta com o meio sobre um pilar | Fica de pé |
| Escavadeira cava sob a sapata de um portão solto | A sapata tomba, o pilar cai e a viga cai junto (`collapsed` dos três) |
| Ponte (`bonded`) de uma viga sobre dois pilares e quatro vigas em balanço | Pilares com apoio 1; vigas com 0,75, 0,75, 0,5 e 0,25; uma quinta viga (0) cai no primeiro tick |
| Pilares sobre uma laje fixa da cena; a laje é removida | As seis peças caem |
| Escavar sob um pilar | O pilar deixa de tocar o chão e fica pendurado na viga (apoio 0,5) |
| Caixa de 500 kg sobre a viga de 200 kg | Carga da viga: 700 kg; os pilares recebem a parte deles |
| Caixa de 900 kg sobre uma viga com capacidade de 1000 kg | A viga quebra; as vigas em balanço do outro lado continuam presas ao outro pilar |
| Checkpoint com a viga quebrando e as peças caindo | A continuação é idêntica |

Limites: a carga é dividida igualmente entre as vizinhas com mais apoio, sem estática de verdade
(momento, flexão). O equilíbrio de uma peça solta usa as caixas alinhadas aos eixos (peças
giradas contam pelo contorno da caixa). Uma peça ligada pendurada numa peça solta que cai só é
reavaliada no passo seguinte. Peças não se encaixam sozinhas: elas precisam ser colocadas encostadas, sem
se sobrepor, porque uma peça que cai sobreposta à vizinha é empurrada para fora.

## Persistência

Mecânica, influência e programas entram nos três formatos de salvamento:

| Formato | O que guarda | Garantia |
|---|---|---|
| Checkpoint nativo (`save_checkpoint`, formato 4; 8 guarda motores e esteiras) | Corpos, cordas, Links, instâncias, objetos segurados e propagação; barras, agendas e recibos pendentes da influência; execuções, estágios vivos, recargas e cargas dos programas | Bit a bit: continuar do checkpoint é igual a nunca ter parado |
| Save portátil (`save_portable_save`) | Os mesmos estados, sem tipos do Rapier: pose e velocidade de cada corpo, referenciais e impulsos das juntas | Recibos, barras e eventos de programa iguais. Contatos são reconstruídos, então posições de sistemas caóticos (correntes, boia na água) se afastam com o tempo: 0,1 mm depois de 1 tick, dezenas de centímetros depois de centenas |
| Replay (versão 150) | Ações de mecânica, pedidos de programa e pacotes/disparos explícitos de influência, cada um no tick em que foi admitido | `run_replay` reexecuta pelos mesmos comandos e compara um resumo do estado das três camadas (`runtime_matched`) além do que já comparava |

Validação feita pelo MCP com as três demos:

- `programs-arsenal`: checkpoint com o anzol na água e a granada no ar, depois bola de fogo; os
  14 recibos (incluindo a explosão de 40 no orc3) e o estado batem.
- `links-arsenal`: checkpoint com três objetos segurados e a kusarigama em voo, depois impulso,
  recolher, soltar, soco e `detach`; tudo bate.
- `influence-ice-cube`: checkpoint e save portátil com os cubos no ar; recibos e eventos iguais.
- Replays das três demos reproduzem com `matched` e `runtime_matched`.

**Multiplayer e runtime planetário continuam recusados** em cenas com mecânica, influência ou
programas: replicar esses estados pede um protocolo próprio que ainda não existe.

## Eventos e inspeção

Os eventos novos da mecânica são:

- `attached` e `detached` (o `other` é quem segura, nos grabs);
- `link_tension`;
- `link_broke`.

`mechanics inspect` lista:

- `links`: resolvedor (`joint`/`chain`), âncoras, comprimento, distância, força (N), recolher,
  ruptura e holder, e nas juntas a posição atual (`joint_position`, graus na dobradiça, metros no
  trilho) e a comandada pelo motor (`commanded`);
- `instances`, com seus corpos;
- `carried`: entidades seguradas e seu instigador.

## Demo

[`examples/links-arsenal.scene.json`](../examples/links-arsenal.scene.json) tem um ator por caso,
cada um com seu alvo. [`scripts/show_demo.py`](../scripts/show_demo.py) mostra os seis casos numa
janela nativa, pelo MCP (`python3 scripts/show_demo.py links`; `programs` e `ice` mostram as
outras demos; `--check` roda sem janela e imprime os recibos).

| Caso | Como rodar (`engine_command`) | O que mostra |
|---|---|---|
| Nunchaku | `mechanics act grab {holder: guerreiro, socket: mao, target: nunchaku.bastao1, template: pegada}`, 20 ticks, depois `impulse {body: nunchaku.bastao2, impulse: [0,-0.3,4.5]}` | A segunda ponta acerta o orc. O recibo tem `causer: body:nunchaku.bastao2`, `instigator: entity:guerreiro`, dano = 0,5 × energia cinética × força 2 (passada pela pegada e pela corrente) |
| Cadeira | `grab {holder: lutador, socket: mao, target: cadeira, template: haste}`, depois `impulse {body: cadeira, impulse: [0,0.2,2.5]}` e `drop {holder: lutador}` | Uma entidade comum da cena, pendurada na mão por uma haste de 0,55 m, golpeia o orc. `causer: entity:cadeira`, `instigator: entity:lutador` |
| Kusarigama | `programs activate {actor: ninja, program: kusarigama, target: orc_kusarigama}` | A lâmina voa presa à corrente, crava no orc (15 de corte) e o recolher puxa o alvo. Com `direction` para o chão ou o pilar, puxa o ninja |
| Vara de pesca | `grab {holder: pescador, socket: mao, target: vara.cabo, template: pegada}`, depois `impulse {body: vara.anzol, impulse: [0,0.4,-0.5]}` e `reel {rope: vara.linha, speed: 3}` | Cabo + ponta numa dobradiça elástica, linha com carretel livre, boia deslizante e anzol. O anzol entra no lago, a boia flutua, e o recolher traz tudo de volta |
| Anel | `programs activate {actor: mago, program: soco, target: orc_anel}`, depois `detach {link: anel_no_dedo}` e o mesmo soco | O soco vale 10 × poder: 15 com o anel e 10 sem ele |

## Limites e desvios

- **Osso:** a simulação não lê poses animadas. O Anchor "osso" é um socket, isto é, um
  deslocamento fixo na entidade. Quando houver esqueleto na simulação, o socket passa a seguir o
  osso sem mudar o contrato.
- Um corpo preso fora do centro por uma cadeia usa a massa efetiva naquele ponto (que inclui o
  giro). Antes disso, duas pontas leves numa corrente curta podiam entrar em ressonância e
  explodir.
- Juntas com limites angulares em dois eixos ao mesmo tempo dependem do resolvedor do Rapier e
  podem vibrar com massas muito diferentes.
- A flexão da cadeia é uma distância mínima entre partículas alternadas: limita o ângulo, mas
  não guarda uma forma de repouso curva.
- O save portátil não é bit a bit (veja Persistência). Multiplayer não replica mecânica,
  influência nem programas.
- Não há painel no editor. Tudo passa pelos comandos `mechanics` e `programs`, como no resto da
  mecânica.
