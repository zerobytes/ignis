# Pelos: cabelo, sobrancelha, cílios e barba

`creature groom` faz crescer fios numa região de um corpo com rig e grava um
asset de cabelo com o mesmo esqueleto. Cada fio herda os pesos da pele onde
nasce, então acompanha sobrancelha, pálpebra, lábio e couro cabeludo quando o
corpo anima. O asset é ligado à criatura em `attachments`, como os olhos.

```json
{"kind": "groom", "body": "woman__body", "asset": "woman__scalp", "groom": {
  "zones": [{"bones": ["head"], "min_weight": 0.5, "feather": 0.012,
             "planes": [{"bone": "eye_L", "offset": [0, 0.042, 0], "normal": [0, 1, 0.9]}]}],
  "cap": true, "part": {"bone": "head", "offset": [0, 0.03, -0.15]},
  "density": 22, "length": 0.38, "length_variation": 0.25, "lift": 0.1,
  "comb": [0, -0.4, 0.3], "gravity": 9, "width": 0.002, "segments": 10,
  "clearance": 0.006, "hair": {"melanin": 0.6, "pheomelanin": 0.25}
}}
```

## Onde nasce

Uma `zone` escolhe a pele pela influência dos ossos listados (`min_weight`) e
a recorta com `planes` (meio-espaços ancorados num osso, então acompanham as
proporções de cada corpo) e `spheres`. Uma esfera com `nearest` mede o raio a
partir da pele mais próxima do centro: com o osso do olho, pega a borda da
pálpebra em olhos de qualquer tamanho. `feather` suaviza as bordas da zona:
a densidade cai até zero, e a linha do cabelo e a sobrancelha não ficam
recortadas. Com `rim`, os fios nascem só na borda da zona (linha dos cílios),
e `density` passa a ser fios por centímetro.

## Forma

- `comb` penteia na pele; `part` penteia também para longe de um ponto (na
  frente do rosto: o cabelo vai para trás e para os lados e não cai na cara).
- `lift` é o quanto a raiz sai da pele.
- `gravity` dá peso ao fio: ele cai como uma corda pendurada, contorna a
  cabeça e se apoia nos ombros. Com 0 o fio mantém a forma crescida
  (sobrancelha, cílios). `stiffness` é a resistência a dobrar.
- `clumps` (fios-guia por cm²) e `clump` (0..1) juntam os fios em mechas: cada
  fio segue o guia mais próximo e se aproxima dele em direção à ponta.
- `clearance` mantém o fio fora da pele; perto dela o fio contorna a cabeça
  antes de cair.
- Curvatura: `curl` é o raio (0 liso, 5 mm cacho fechado, 4 cm onda larga) e
  `curl_wavelength` o comprimento de fio por volta. `curl_spiral` vai de onda
  plana (0) a espiral (1); `curl_start` deixa a raiz lisa e cacheia daí para a
  ponta; `curl_regularity` faz cachos iguais (1) ou irregulares (0);
  `curl_loosen` abre o cacho perto da raiz, onde ele carrega mais peso. A
  curvatura é aplicada num referencial levado ao longo do fio, então não vira.
- `frizz` é a fração de fios que escapam da mecha, mais soltos na ponta.
- `segments` (até 64) são os pontos simulados; `smoothing` (1 a 8) desenha
  uma curva suave (Catmull-Rom) com esse número de pontos por segmento. O fio
  não tem cantos vivos.
- Os primeiros 7 cm do fio seguem a direção penteada sobre a pele antes de
  cair; o cabelo fica onde foi penteado e não desaba sobre o rosto.
- `width` é a largura da mecha; o shader desenha um fio falso a cada 80 µm
  dentro dela. `taper` afina a ponta.
- `cap` põe uma casca fina da cor da raiz sob os fios, para o couro cabeludo
  não aparecer entre eles; a casca fica só onde a zona é plena, sem borda dura.

## Movimento

Na apresentação, cada fio de um anexo de cabelo segue sua forma penteada só
em parte: a raiz fica presa, a ponta tem inércia e mantém o comprimento dos
segmentos. Quando a personagem anda, vira ou para, o cabelo fica para trás e
balança de volta. O estado fica guardado por personagem entre quadros e não
entra na simulação (checkpoint e replay não mudam). O passo é por quadro
desenhado, não por tempo.

Vento (opcional): com `wind_response` > 0 no penteado (por segundo, até 120;
cena 154), cada ponto simulado é arrastado para a velocidade do ar do mundo
onde está, relativa ao próprio movimento, com arrasto implícito. Cerca de 30
deixa uma ventania levantar cabelo longo uns 20 cm na ponta; 0 ignora o
vento. A atração para a forma penteada e a regra de não entrar no corpo
continuam valendo. O ar é amostrado numa grade 3x3x3 sobre o cabelo, no
tempo `tick × FIXED_DT`. Ver [vento](wind.md#hair).

## Nascer da pele

- `volume` (m): cada fio assenta numa altura própria acima da pele, até
  esse valor; o cabelo empilha em vez de virar uma casca colada (touca).
- `edge_length` (fração): na borda suavizada da zona (`feather`) os fios
  ficam mais curtos e ralos, como a penugem da linha do cabelo.
- `cap_opacity`: a base cor de raiz some suavemente na borda da zona e não
  recebe brilho de fio; valores baixos só tingem a pele (sobrancelha).
- `sweep` {from, to, comb_end}: o penteado gira ao longo de uma linha. Numa
  sobrancelha, os fios sobem na cabeça (ponta de dentro) e viram para fora e
  para baixo na cauda.

## Material

`Material.hair`: `melanin` (platinado a preto), `pheomelanin` (cinza a ruivo),
`grey` (fração de fios brancos), `variation` (diferença entre fios),
`roughness` e `tint` (tintura ou cor de fantasia). A cor vem da absorção dos
dois pigmentos. O brilho segue o modelo de três lobos de Karis (Unreal,
2016): R, reflexo branco na cutícula deslocado para a raiz; TT, luz que
atravessa o fio, tingida e forte contra a luz; TRT, reflexo interno tingido e
deslocado para a ponta, com gaussianas longitudinais e ajustes azimutais. A
luz que chega a um fio cai com a espessura de cabelo entre ele e a luz, medida
no mapa de sombra (cerca de 6 mm reduzem a luz pela metade), então o interior
da massa escurece.

Condição do fio, de 0 a 1: `oiliness` (oleosidade: um pouco mais escuro,
brilho mais forte e mais fino; padrão 0,2), `dryness` (secura: brilho fraco e
largo, pontas mais claras; padrão 0,2), `dirt` (sujeira: cor acinzentada e
quase sem brilho) e `wetness` (molhado: bem mais escuro e lustroso). Por
enquanto só mudam o material; molhado ainda não junta os fios em mechas.

## Desenho dos fios

As mechas geradas pelo penteado são guias: só projetam sombra. Cada segmento
de mecha gera até 16 fios de verdade (`src/render_hair.rs`), quantos forem
precisos para que haja um fio a cada pixel e pouco da largura da mecha, de 1
ao longe a 16 de perto. Ao longe, uma guia mais estreita que meio pixel é
mantida com probabilidade que cai com a largura (a mesma em todo o fio, pela
sua identidade) e as mantidas engrossam para conservar a cobertura. Cada fio tem uma posição sorteada na largura e na espessura da
mecha, um frisado que cresce para a ponta, um comprimento um pouco menor que
o da guia e uma espessura que, somada à dos outros, cobre o que os fios reais
cobririam (um fio de 70 µm a cada 80 µm de largura).

Uma passada de descarte guarda só as guias que podem aparecer na tela e
sobrevivem ao afinamento de longe; as passadas seguintes leem só essas, com
despacho indireto. Um rasterizador em compute, no esquema de Indiana Jones and the Great Circle
(Kulikov, 2025), desenha cada fio como uma linha com cobertura analítica,
testa contra a profundidade da cena, soma a cobertura do pixel e guarda os
três fios mais próximos. Como o WGSL não tem atomics de 64 bits, isso roda em
duas passadas: a primeira guarda as três profundidades mais próximas com uma
cadeia de atomics de 32 bits, a segunda guarda o fio de cada uma. Uma
composição sombreia os três fios (pigmento, Kajiya-Kay difuso, três lobos e
transmitância pela espessura, com o eixo de cada fio um pouco inclinado ao
acaso) e mistura sobre a cena pela cobertura somada. A casca da raiz continua
como superfície. Não há MSAA nem TAA envolvidos.

Custo medido num Mac (1080p, quatro cabeças de teste com 5,7 milhões de
segmentos de guia), somando as duas passadas do rasterizador: cerca de 5 ms
com as quatro de corpo inteiro, 13 ms em três quartos e 26 ms com um rosto
enchendo a tela; a composição fica abaixo de 0,5 ms. O custo cresce com o
número de guias visíveis e com o tamanho na tela.

## Balanço

O movimento segue o esquema do TressFX, em dois subpassos de 1/120 s por
quadro: um choque de velocidade leva 70% de um movimento brusco da cabeça para
o fio inteiro; depois, Verlet com gravidade e ar, forma global (forte na raiz,
fraca na ponta), forma local (a curva do penteado entre cada segmento e o
anterior, levada pela direção atual do anterior), comprimento e o lado do
corpo. O cabelo balança e volta à forma do penteado em menos de um segundo.

## Limites

- Penteados densos de perto ainda custam caro, e o balanço roda na CPU sobre
  todas as guias. Faltam a simulação na GPU e menos guias no próprio
  penteado (fios de render interpolados entre guias mais esparsas).
- Fios atrás de objetos transparentes ou na frente deles não se ordenam com
  eles: o cabelo é composto antes da transparência.
- No balanço, cada ponto do fio guarda o osso mais próximo de quando a
  personagem apareceu e não chega mais perto dele que o penteado: o cabelo
  abre para fora mas não entra no corpo. Não há colisão entre fios.
- Barba curta (por fazer) ainda não fica boa como fio; deve virar uma sombra
  na pele.

## Arquivo da cena

A cena guarda a receita de cada penteado (`Scene.grooms`: asset, corpo,
`Groom` e o material atual), não os fios. Ao abrir o arquivo, os fios são
gerados de novo a partir do corpo; o resultado é o mesmo porque o penteado
tem semente. Cinco cabeças com cabelo, barba, sobrancelhas e cílios passaram
de 1,8 GB para os 110 MB dos corpos. Requer cena 152.
