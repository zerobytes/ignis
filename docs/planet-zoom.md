# Zoom da superfície ao globo — EAF-199

A visão planetária é estado da sessão, acessível pelo MCP e pela janela. Ela
acompanha o mesmo jogador e a mesma fonte Planet1 durante a passagem da primeira
pessoa ao enquadramento global. Não cria uma esfera de referência como substituto
do mundo e não transporta a física para a câmera.

## Controles e API

Na superfície, a roda ajusta o campo de visão em primeira pessoa ou a distância
da câmera em terceira pessoa. Esse zoom mantém a iluminação, a vegetação e os
gases locais. Tab alterna primeira e terceira pessoa. F retorna à primeira
pessoa e restaura o campo de visão anterior ao zoom. No editor, a roda sobre
o viewport também respeita a câmera ativa.

G enquadra o globo e, a partir do globo, retorna ao jogador. Em órbita a roda
controla a distância planetária. F sai da órbita e restaura a primeira pessoa.
A projeção orbital usa a atmosfera planetária e dispensa as sombras e o filtro
de profundidade locais apenas durante esse enquadramento. O documento da
cena preserva esses parâmetros para a volta à superfície.

Clique e mouse controlam a orientação. WASD/Shift movem o jogador conforme
o yaw da câmera ativa. A API oferece SetPlayerView para o zoom local e
FramePlanetView para enquadrar o globo com o FOV e a proporção do viewport.

```json
{"command":{"op":"set_planet_view","view":{"distance_meters":19113000}}}
{"command":{"op":"frame_planet_view"}}
{"command":{"op":"zoom_planet_view","factor":1.5}}
{"command":{"op":"look_planet_view","yaw_delta_degrees":20,"tilt_delta_degrees":0}}
{"command":{"op":"set_planet_viewport","width":1280,"height":800}}
{"command":{"op":"inspect_planet_view"}}
{"command":{"op":"set_planet_view","view":null}}
```

Settings permite distância, yaw, tilt, FOV, viewport, erro geométrico pretendido,
orçamento de tiles, altura/profundidade óptica atmosférica e cor do espaço.
Campos omitidos usam defaults documentados pelo schema MCP. O helper Rust
`Engine::planet_view_settings` adapta defaults ao raio do planeta atual. Distância
zero significa olhos do jogador; null desliga o novo modo e restaura a câmera
anterior. Em órbita, a roda multiplica distância+1 para atravessar escalas sem passos fixos
em metros. Existe uma partida de 0,5m ao sair da distância zero.

CLI: `--continuous --planet-runtime CONFIG --planet-view-distance METROS`.
O launcher `python3 scripts/open_planet_zoom.py` usa o único executável corrente,
fonte/cena de `artifacts/planet-runtime` e manifesto corrente de `earth-walk`.
Ele recusa substituir silenciosamente outra demonstração ainda aberta.

## Precisão, projeção e cobertura

O olho e as bases são calculados em f64 no frame transportado do ator; a posição
absoluta continua em Position1 com células inteiras. Cada vértice visual guarda
a posição centrada no planeta, normalizada pelo raio, em duas partes f32. A GPU
subtrai o olho (também em duas partes) antes de aplicar raio e base comum do
observador. A mesma Key fornece os mesmos bits em todas as faces e costuras;
nenhuma matriz de anchor individual volta ao cálculo raster desse ponto.
Normais usam o referencial global do planeta e a mesma base do observador.

A Geometry local e as matrizes derivadas continuam úteis para a autoria e o
adapter; seus limites não foram ampliados. O culling planetário usa bounds das
coordenadas compartilhadas, com margem conservadora para as partes baixas e a
transformação CPU menos precisa, falhando aberto perto de limites ambíguos.

Near/far derivam do envelope conservador da fonte inteira e do jogador,
incluindo os cantos do viewport. A visão planetária usa reverse-Z FINITO:
near<far na API, argumentos invertidos na matriz, Greater/clear0 no terreno e
corpo, céu em0/GreaterEqual. Isso resolve a perda de ordenação em distâncias
intermediárias que ainda ocorria com near0,05/far14Mm convencionais. O caminho
legado permanece Less/clear1 e é restaurado por frame. Não se usa logdepth.
Oclusão GPU auxiliar, seletor ATM legado, IGL1, seleção/outline, sombras,
transparência e filtro por depth não têm esse contrato; os incompatíveis são
recusados ou explicitamente ficam OFF neste modo. Frustum, instancing e cache
incremental continuam ativos.

O stream do terreno usa48B (hi/normal/lo/rest) quando não há detail; caso contrário
conserva60B com weights, com instance80B. A indexação deduplica a tupla inteira
e conserva ordem de triângulos. Detail/coverage conservam o caminho sem
indexação; uma edição de material reavalia layout e identidade do cache.
Não há quantização de posição ou normal. O override CPU usa24B por vértice indexado da fonte,
com identidade Arc própria e invalidação de cache; olhar/rebase não o recria.

As seis faces começam cobertas. Uma fila de prioridade refina tiles pelo limite
projetado de curvatura/relevo, até a resolução física canônica ou o orçamento.
Esse limite inclui perspectiva nos cantos e o cast local da fonte; não certifica
cor, normais filtradas, toda aritmética GPU nem igualdade de pixels entre LODs.
Ao esgotar orçamento, a cobertura mais grosseira permanece e a inspeção marca
quality_limited. Não há descarte de regiões que deixaria o céu aparecer no chão.
Uma esfera interna conservadora permite não gastar refinamento no hemisfério
oculto, sem retirar suas raízes de cobertura.

Endereços inteiros comuns às faces identificam arestas. Arestas grosseiras
recebem também todos os pontos dos vizinhos finos, com alturas amostradas na
mesma fonte, coordenadas GPU com os mesmos bits e normais globais com a mesma escala de filtro. Células de borda divididas
recebem triangulação conforme; não são saias nem dois terrenos sobrepostos.
Mudanças de costura entram na chave dos recursos. O candidato termina antes de
substituir a cobertura publicada.

A visão tem um só proprietário visual. A residência anterior do World continua
mantida em CPU para o adapter físico existente; ela não é desenhada por baixo da
malha global. Esse custo duplicado de derivação local é uma limitação explícita
deste incremento, não streaming gráfico/físico desacoplado já otimizado.

## Câmera e atmosfera

Até125m a câmera consulta a colisão já residente por sweep de esfera, excluindo
seu jogador. Mais longe usa afastamento radial da fonte analítica; não é uma
varredura física do percurso orbital. Somente o olho é ajustado, nunca o ator.
O corpo primitivo reaparece quando a distância efetiva permite vê-lo.

A atmosfera é um volume esférico homogêneo finito, recortado pelo primeiro
terreno. Raios que não atravessam ar mostram a cor do espaço. A espessura não é a
distância inteira da câmera até o chão. Na superfície, o cálculo usa a altura
radial interpolada recuperada do domínio canônico do terreno para não converter
a sagitta dos triângulos grosseiros em quilômetros artificiais de ar. Isso é
uma aproximação óptica vinculada ao relevo amostrado. A raiz mais próxima do
fragmento só é usada dentro de um deslocamento máximo compartilhado com a CPU;
casos ambíguos usam a posição do próprio triângulo. Isso não altera depth, malha ou
colisão; não simula espalhamento físico, nuvens, oceanos ou refração.

### Densidade e Horizon no volume finito

`atmosphere_optical_depth:null` (default) herda a densidade da Scene, em1/m;
um número explícito continua definindo densidade=profundidade/altura. O antigo
default0,3/8000m equivalia a0,0000375/m:17,33vezes menos que0,00065/m da demo
anterior. Essa alteração de aparência não era necessária ao zoom.

O transporte considera somente ar: `T=exp(-rho*L_ar)`. A seleção finita usa um
limite inferior de `L_ar`, com envelope AABB, raio máximo independente, margem
numérica e o mesmo cap de correção do shader. Olho e endpoints dentro da esfera
permitem usar distância mínima; olho fora usa espessura radial mínima, sem contar
vácuo. Fronteiras/volumes incertos retornamTmax1 e conservam o material completo.

Nesta etapa, `atmosphere_optimization` autoriza somente retirar pattern/detail
quando2*C*Tmax<=0,1*color_error. C cobre fonte e substituto sob a iluminação ativa.
Geometria, profundidade e silhueta permanecem iguais. Camadas, materiais avançados,
IBL e sombras sem esse certificado conservam o original. O seletor ATM legado
continua OFF: seus certificados de névoa infinita não são reutilizados no planeta.
A redução geométrica finita precisa de um certificado adicional para fundo e
silhueta; esta mudança não a declara concluída.

`render_group_size:8` agrupa apenas a submissão de até8tiles próximos da mesma
face/nível/material, mantendo grade, ordem, triângulos e tuplas canônicas. O bounds
de frustum é a união conservadora. Só entram grupos de tiles interiores com
margem para o intervalo entre replanejamentos; tiles de borda conservam descarte
individual. Pequenas mudanças dentro desse intervalo ainda podem mudar cobertura.
`1` é o oráculo sem agrupamento. Proxies locais por peça são preservados como dados
derivados; a coordenada raster/bounds é exclusivamente o override high/low.
Detail permanece separado porque seus pesos dependem do proxy local. Os grupos
conservam leases fortes de seus membros e reutilizam os buffers derivados dos
grupos não alterados quando outros tiles mudam.

Quando o terreno smooth possui normais e coordenadas canônicas por vértice, o
upload48B usa diretamente os vértices e índices originais (u16/u32 conforme
tamanho), sem expansão seguida de hashing. Limites de buffer e vantagem de bytes
são verificados antes; os demais casos conservam o caminho paginado existente.
O Frame CPU ainda guarda seu stream expandido: essa cópia anterior não foi removida.
`tile_subdivisions` aceita32(default) e64 para diagnóstico.64reprovou o estudo de
custo: menos chamadas com mais triângulos não compensou; não foi promovido.

## Contratos e limites

Permanece o primeiro adapter offline: um Player/KCC e terreno opaco, sem
multiplayer/NPCs/assets arbitrários transportados. Cena, replay, save e formatos
de fonte não mudam por causa da câmera. Substituir a fonte/câmera autoral exige
primeiro desligar a visão; picking autoral pelo viewport orbital é recusado.
Reset limpa a visão da sessão. Captura e resize usam o mesmo comando de viewport.

A distância aceita0..1e18m e respeita o domínio Position1; não é infinito numérico.
O planeta fica subpixel antes do limite. Ainda não há galáxia, seleção entre
planetas ou representação de estrelas. O diâmetro continua sendo o da fonte,
independente da distância da câmera. A família artística de caps da demonstração
segue reprovada: zoom e cobertura global não encerram a correção Ridge pendente.

## Checklist obrigatório de performance (código)

- Há serialização no kernel/frame? Não. Settings entram pelo MCP na fronteira;
  amostragem, decisões e matrizes são tipadas em Rust. JSON não trafega vértices.
- O algoritmo reavalia todas as folhas para cada divisão? Não. BinaryHeap faz a
  seleção; bounds e erro de fonte são pré-calculados e guardados nos recursos.
- Movimento reconstrói tudo? Não. Atualizações pequenas alteram matrizes e o
  limite atual, mantendo Arcs; replanejamento tem limiar espacial/angular/zoom
  referido ao último plano, não ao último tick. Atualiza uma vez por advance.
- Há alocação por célula no gerador? Scratch principal de polígonos/índices é
  reutilizado; células de borda ainda recebem pequenos vetores temporários de
  costura. Mapas/registro são trabalho de troca de residência, fora do draw.
- Memória pode crescer com a área do planeta ou histórico de zoom? Não. Até1536
  tiles configurados, com teto efetivo conservador por grade/costuras, e2M
  vértices por atlas; atual/novo podem coexistir na transação. O World
  local conserva seu orçamento separado de2M. Recursos GPU obsoletos seguem a
  aposentadoria do cache existente, sem colecionar versões históricas.
- Há upload de geometria por olhar/rebase? Só placements se a fonte/costura não
  mudar. Mudanças reais de LOD/costura geram novos recursos e upload necessário.
- Há custo oculto nos fallbacks? Oclusão, ATM legado e IGL1 ficam OFF nesse modo;
  refinar/gerar é síncrono e pode causar pausa ao atravessar uma escala. Não há
  promessa de FPS nem geração assíncrona implementada neste incremento.
- A nova organização mascara redução de qualidade? Não. Indexação/48B/grupos
  mantêm tuplas/triângulos; a opção64não é default após reprovar custo. Grupo8
  recebe oráculo contra grupo1. A redução atmosférica é de material, com orçamento
  explícito, comparada na mesma densidade/volume/câmera.
- Há memória extra na CPU? Sim. Grupos múltiplos guardam uma derivação concatenada,
  além dos tiles/fontes e do World local; queda dos buffers GPU não é queda de RAM
  total. Troca de residência ainda pode refazer grupos e ter custo frio síncrono.
- Há cálculo caro desnecessário por frame? Envelope global, coeficientes do
  sampler e bounds/erro dos recursos são cacheados; o caminho aquecido não refaz
  preparação/trigonometria dos operadores. As folhas ainda recebem testes e
  matrizes. Oportunidade futura:
  geração assíncrona e desligar manutenção visual local do adapter físico.

## Validação

Evidência corrente: `artifacts/planet-zoom/verification.json` e capturas nativas,
produzidas por `scripts/verify_planet_zoom.py`, sem janela/foreground. A prova GPU
adicional está em `artifacts/planet-zoom/precision.json`:6 vistas de aresta/canto,
a poucos metros, com6/48tiles, RGB8 exato contra a malha fundida equivalente e
frustumOFF×ON exato;12 casos de profundidade com cores/ordens alternadas em
100/101km,200/205km e0,9/1m; e cache A→B→None→A preservando Geometry/normalArc,
mais restauração do legado no mesmo Frame/Renderer. Os testes
cobrem ida/volta, preservação da física/cena, rejeição atômica, cache aquecido e
silhueta de uma fixture plana independente. Os testes Rust verificam costuras
fechadas/orientadas entre três níveis/faces/cantos, limites da fonte, clipping e
bases em polos, configuração inválida e reuso de geometria. Aceite humano e FPS
apresentado são gates separados.

Base histórica anterior à correção de performance, em03/11/2026:7 testes orbitais (incluindo a prova GPU acima),
layout de Globals448B e10 regressões de residência/runtime/visão aprovados.
Clippy release lib/bin/tests e fmt aprovados. O ensaio longo de circunavegação da
Terra foi mantido ignorado nesta repetição; não é uma nova prova de percurso.
Release dessa base8784ca62e3513867; o ensaio GPU foi produzido em38af790d4fa7214f,
com o mesmo renderer, antes do ajuste final do getter da distância da3ªpessoa.
No MCP final:9 escalas, ida/volta com pixels idênticos e física preservada,
3 baselines opacos anteriores RGB8exatos, duas máscaras globais sem pixels
faltantes/externos além da faixa2px, atmosfera coarse×fine máximo1RGB8 no
interior e cache aquecido sem novos uploads. O orçamento768tiles foi atingido
na superfície e em100km; quality_limited permaneceu explícito nesses casos.
A validação foi em segundo plano. O launcher fica disponível para o teste
humano dos controles nativos; nenhuma janela precisou ser ativada para os gates.


## Correção de performance —03/11/2026

`examples/planet_view_cost.rs` produz `artifacts/planet-performance/current.json`
por componente e, com `--total`, `totals.json` para o A/B combinado. Mesma
fonte/câmera/FOV/viewport1280×800/transporte/densidade dentro de cada par;
12warmups/24amostras,4rodadas alternadas, draw+esperaGPU. Sem PNG, apresentação,
simulação ou geração do Atlas no intervalo medido. `transition_ms` mede a primeira
submissão do renderer, incluindo preparação/upload quando `geometry_upload_delta`
é positivo; não é a latência completa de mover/carregar o mundo.

Medições do renderer a49f76866953f00d:

|Vista|Original orbital60B expandido/grupo1|Index48B/grupos interiores/seleção finita|Variação|
|---|---:|---:|---:|
|Superfície,τ0,3 explícito|12,420ms|9,163ms|−26,2%|
|Oeste,τ0,3|15,117ms|12,851ms|−15,0%|
|100km,τ0,3|23,257ms|19,167ms|−17,6%|
|Globo,τ0,3|2,639ms|2,633ms|empate|
|Superfície,ρ herdado0,00065/m|13,267ms|10,533ms|−20,6%|

Na superfície,235.101.600→41.228.496bytes geométricos selecionados e634→255chamadas;
mesmos1.306.120triângulos. Oeste704→245 e100km619→215, sem novos triângulos
selecionados nessas poses. No globo permanecem7chamadas. Primeira submissão do
renderer com uploads:68,247→24,477ms na superfície fina e71,387→28,454ms na
superfície herdada. Não são RAMtotal, bytes transferidos por frame aquecido ou FPS
apresentado. Alteração posterior apenas de posição da função no arquivo para
Clippy não muda o algoritmo medido.

30gates de pixels dessas5vistas (primeira/repetida, payload, grupo e material)
foram RGB8exatos. A opção64reprovada fica registrada em `grid-study.json`:
source1,59M→3,47Mtri sem compensação no custo, embora menos chamadas; default32
mantido. O refinamento geométrico finito, a fonte artística Ridge e o custo de
regerar/manter a fonte local do World seguem contratos posteriores.


Fechamento da validação desta correção:11orbitais (2oráculosGPU explícitos),
2transporte finito, layoutGlobals448B e10regressões de residência/runtime/visão
aprovados; Clippy release lib/bin/tests/exemplo e fmt aprovados. A prova longa da
Terra permanece ignorada nesta repetição; não é uma nova alegação de percurso.
Pelo MCP:4frames de pan±0,2° sem replanejar/reconstruir/enviar geometria,6pares de
yaw grupo1×8 RGB8exatos (mesmos triângulos/bytes selecionados), cena/física
preservadas;9escalas de zoom, ida/volta exata,3baselines legados exatos, duas
máscaras globais sem buracos/excessos fora da margem2px e atmosfera coarse×fine
máximo1RGB8. Fonte artística continua pendente; sem nova janela ou aceite humano.
Build corrente `8195d0e3b6ac04bf`; launcher continua apontando ao único
`target/release/ignis`. Evidência funcional em `artifacts/planet-performance/mcp.json`
e `artifacts/planet-zoom/verification.json`; medições permanecem no snapshot
explicitado acima. FPS apresentado continua um gate separado.

## Scroll pacing correction — 2026-11-06

The scroll/MCP `ZoomPlanetView` path now requests incremental generation, as does
viewport resizing. Previously scroll invoked a synchronous atlas rebuild, and
paced updates also drained the queue synchronously whenever the current pixel
error exceeded the target. Thus a small camera input could run the full source
sampling/extraction on the window thread, independent of vegetation triangle LOD.

Interactive activation seeds six closed root faces before refinement, retaining
local terrain/player rendering until the first refined atlas is published
(`render_ready=false`). This avoids replacing a close-up terrain view with an
unusable global root mesh. While refining an already active atlas, installed coverage remains visible and `quality_limited` plus the
geometric error bound report the temporary loss of detail. No regions are
intentionally omitted. This is a coarse fallback, not an assertion that target
quality is met during camera motion. Explicit `SetPlanetView` retains synchronous
semantics; `incremental_generation=false` also explicitly opts out of pacing.

Static performance review: source and sampler stay shared; existing tile/time
budgets bound each refinement batch without allocating a new full atlas per wheel
event. Coarse initialization still builds six tiles synchronously; one tile,
planning, seam processing and final publication remain indivisible work, so the
4ms default is a soft generation budget, not a frame-time guarantee. The scroll
fix does not establish a vegetation FPS improvement or asynchronous generation.

Current direct MCP observation used Mundo.runtime.json and the native Mundo grass
sources/config with retriangulation+coarse enabled, headless Metal capture. First
zoom activation49.97ms, viewport2000×1500 update27.24ms, subsequent zooms8.34/8.47ms.
The first command installed six roots; following commands generated3/1/1 tiles,
leaving765/764/763 pending rather than draining the queue. `render_ready=false`
kept the actual local terrain/grass visible (capture inspected). Evidence:
`artifacts/planet-zoom/scroll-observation.json`, `scroll-current.png` and
`scroll-session.log`. This observation covers initial interactive responsiveness,
not a full refinement completion, native scroll acceptance, or FPS benchmark.
The original hung process had exited before a stack sample could be obtained;
source-level synchronous work is confirmed, sole causality is not proven.

Release build succeeded. Clippy lib/bin succeeded with allowances for existing
concurrent `collapsible_if` and `let_and_return` lints; no automated test battery,
new tests or regression harness was created/run. One current release binary is
used through the existing Ignis.app symlink. Existing human sessions were not
closed; save/reopen is required to load the new executable into those sessions.
