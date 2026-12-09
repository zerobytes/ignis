# Coisas presas em coisas — Marco 3 (mecânica versão 2, cena 142)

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
| `bend` | `free` | Flexão nos dois eixos transversais: `free`, `locked` ou `limit {min_degrees, max_degrees}` |
| `bend_compliance` | `0` | Cadeia: complacência de flexão com `bend` travado |
| `twist` | `free` | Torção em torno do eixo do Link (ou da dobradiça) |
| `hinge_axis` | — | Eixo de dobradiça no referencial do corpo inicial. Só a rotação em torno dele fica livre, dentro de `twist` |
| `slide_axis` | — | Eixo de trilho. Translação ao longo dele dentro de `distance` |
| `spring {stiffness, damping, target}` | — | Mola ao longo do Link (N/m, alvo em metros) ou em torno da dobradiça (N·m/rad, alvo em graus) |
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

Formato: `{id, tags, parts: [{id, template, offset, rotation, fixed}], links, grip}`.

- As partes são templates de corpo rigid.
- Os Links ligam partes entre si ou partes ao mundo.
- `grip {part, offset}` é onde uma mão segura a Assembly.
- Uma instância `X` cria os corpos `X.{parte}` e os Links `X.{link}`.
- Instâncias nascem do documento (`instances`) ou da ação `spawn`.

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

## Eventos e inspeção

Os eventos novos da mecânica são:

- `attached` e `detached` (o `other` é quem segura, nos grabs);
- `link_tension`;
- `link_broke`.

`mechanics inspect` lista:

- `links`: resolvedor (`joint`/`chain`), âncoras, comprimento, distância, força (N), recolher,
  ruptura e holder;
- `instances`, com seus corpos;
- `carried`: entidades seguradas e seu instigador.

## Demo

[`examples/links-arsenal.scene.json`](../examples/links-arsenal.scene.json) tem um ator por caso,
cada um com seu alvo.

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
- Quem segura continua colidindo com as partes que não estão diretamente presas a ele (a segunda
  ponta do nunchaku pode bater no próprio dono e gerar dano nele). Falta um filtro de colisão
  por grupo.
- Juntas com limites angulares em dois eixos ao mesmo tempo dependem do resolvedor do Rapier e
  podem vibrar com massas muito diferentes.
- `bend_compliance` está no documento, mas a cadeia XPBD ainda não resolve flexão (só
  estiramento).
- Links, instâncias e objetos segurados não entram em checkpoints, saves portáteis, replays ou
  multiplayer. As cenas com mecânica já recusavam essas operações.
- Não há painel no editor. Tudo passa pelos comandos `mechanics` e `programs`, como no resto da
  mecânica.
