# Vegetação: diagnóstico de qualidade e desempenho (dezembro de 2026)

Análise do gerador de plantas (botany), da grama regional (`planet::grass` +
`surface_field`) e do caminho de render/LOD, medida na cena real Mundo do Land
of Survivors. Meta de referência: mundo aberto coberto de vegetação densa e
visível até longe (GTA VI, Ghost of Tsushima). Nada aqui altera código; é a base
para o plano no fim do documento.

## Como foi medido

Release de `main` (cecd6c5d) num worktree próprio, dirigido por MCP stdio
(`open_project` → `open_project_scene scenes/Mundo.scene.json` → `pause` →
`capture`) com `IGNIS_HORIZON_PROFILE=1`. Os tempos são timestamps de GPU por
passe na captura offscreen (Apple M4 Pro/Metal), três capturas por linha, a
primeira inclui aquecimento. Não são FPS de janela, mas o passe `scene` é o
frame de GPU sem apresentação. Para isolar a grama, uma cópia temporária da
cena sem o arquivo de ambiente (sem a árvore ancestral) foi usada. Capturas e
JSON brutos: `land-of-survivors/artifacts/vegetation-analysis/`.

## Resultados

### Mundo completo, vista do jogador, 1600×1000

| Configuração | Passe `scene` (ms) | Triângulos candidatos da grama |
|---|---:|---:|
| Árvore + grama (configuração publicada) | 1.071–1.281 | 224.641.536 |
| Árvore sem grama | 770–965 | 0 |

A árvore ancestral sozinha custa ~330–900 ms de GPU (800×500 a 2048×1280), ou
seja **≈1 FPS**. É o maior custo do Mundo, maior que a grama.

### Só grama (sem a árvore)

| Configuração | Resolução | Passe `scene` (ms) | Triângulos candidatos |
|---|---|---:|---:|
| Publicada (retriangulada + suporte amostrado + template compartilhado) | 1600×1000 | 55–64 | 202–209 milhões |
| Publicada | 2048×1280 | 99–142 | 286 milhões |
| Publicada | 800×500 | 29–48 | 83 milhões |
| Fonte botânica sem retriangulação | 1600×1000 | 355–560 | 1,43–1,47 bilhão |
| Sem grama | 1600×1000 | 1,6–2,5 | 0 |

Sem o redutor experimental, a grama sozinha fica em **2–3 FPS**: é o cenário
"cobri o chão de grama e caiu para 1–2 FPS". Com o redutor, ainda fica em
~16 FPS só de grama, com ~130 mil sítios visíveis num raio de apenas 128 m.

### Orçamento por sítio de plantio (24 folhas)

| Componente | Triângulos no nível 0 |
|---|---:|
| 24 lâminas (folhagem) | 7.296 (304 por lâmina) |
| Haste | 2.144 |
| Pluma/flor | 10.144 |
| **Total** | **19.584** (~816 por lâmina) |

Referência: Ghost of Tsushima usa 15 vértices por lâmina perto e 7 no LOD baixo
(~13 e ~5 triângulos). Nosso nível 0 é ~60× isso, e a pluma (>50% do template)
aparece em só ~19% dos sítios (2,5 hastes/m² para 13,3 sítios/m²).

### Árvore ancestral (prop do ambiente)

10.578.105 triângulos em 3 malhas: musgo 5.514.934, folhas 3.560.448, madeira
1.502.723. Musgo e madeira usam material procedural. A cena do prop tem 1 GB de
JSON. Nenhum LOD está ativo: `mesh_lods`, `generic_lod` e
`plant_representations` reportam zero. O prop chega como malhas assadas sem
pacote de LOD; o seletor botânico é pulado quando o planeta está ativo ou há
vento (`engine.rs`, `lod_document`); o LOD genérico é opt-in e desligado; e a
nova entrada `horizon_lod::generated` também é desligada em quadros
planetários. O custo varia pouco com a resolução, o que indica limite de
geometria/microtriângulos (cada triângulo subpixel ainda sombreia um quad 2×2
com material procedural), não de pixels.

## Causas de desempenho (ordenadas pelo impacto)

1. **Orçamento de representação.** A grama é botânica completa: cada lâmina é
   uma pele fechada (duas faces coincidentes) com 16 amostras × 4 colunas. Não
   existe uma representação barata gerada pelo próprio gerador (fita de 5–7
   segmentos, tufo em cartão, cor no terreno). O redutor atual
   (meshoptimizer/suporte amostrado) parte da malha cara e chega a 1.059/118
   triângulos por sítio, ainda alto perto e feio longe.
2. **Trabalho de vértice desperdiçado.** Em `surface_field.wgsl`, cada vértice
   recalcula o estado da planta inteira: hash, altura do terreno (4 leituras),
   máscara, laço de exclusão, escolha de nível e vento. Um bloco é desenhado em
   todos os níveis que a faixa de transição cobre, e o vértice que não pertence
   ao nível escolhido é "escondido" movendo o clip para fora: o custo do vértice
   já foi pago. O mesmo vale para a pluma nos 81% de sítios sem haste. A
   compactação GPU (`surface_compact`) só remove sítios sem nenhum órgão
   visível.
3. **Fragmento hostil à GPU Apple.** `cull_mode: None` e `discard` das faces de
   trás (mais `outside_horizon`) no fragment shader. Em GPU de tile (TBDR), o
   `discard` desliga a remoção de superfícies ocultas, então camadas de grama
   sobrepostas são sombreadas várias vezes. *Hipótese a medir*, não isolada
   pelos timestamps por passe.
4. **Árvores sem LOD no planeta.** O caminho botânico (Cuihua 2,37 M → 8,8 k
   triângulos) e o novo contrato genérico existem, mas não rodam em quadros
   planetários nem com vento, que é exatamente onde o jogo vive, e o prop
   assado nem carrega um pacote de LOD.
5. **Sem campo distante.** A grama cobre um quadrado de 256 m e some
   estocasticamente entre 55 e 90 m (`FADE_START/END`). Depois disso só há
   terreno liso. Não há impostores/HLOD de árvores no planeta. Ou seja, mesmo
   com FPS bom, não se veria vegetação "até o horizonte".

## Problemas de qualidade visual observados

Capturas: `shipped-v0.png` (Mundo), `noenv-shipped-v90.png` (só grama),
`off-v0.png` (sem grama).

- **Plumas dominam a imagem.** A flor da "military grass" renderiza como pétalas
  brancas opacas e grandes, sem translucidez, que parecem tulipas de papel e não
  panículas de gramínea. Também é o componente mais caro.
- **Faixa no limite da grama.** Entre ~55 e 90 m a grama rareia e vira terreno
  liso verde-oliva; o terreno distante não carrega cor/normal de vegetação, então
  a borda aparece como uma linha.
- **Grama sem contato com a luz.** Não projeta sombra, não tem oclusão na base
  além do gradiente de cor, nem brilho/translucidez de lâmina: o tapete parece
  plano.
- **Folhas da árvore parecem papel.** `transmission: 0.0`, sombreamento
  facetado e quase uniforme, sem oclusão dentro da copa, silhueta dura.
- **Peles fechadas em órgãos finos.** Lâminas e folhas têm espessura real com
  duas faces quase coincidentes; o shader descarta a face de trás para evitar
  briga de profundidade. Custa o dobro de triângulos sem ganho visível.
- **Terreno distante sem textura** reforça o contraste com a grama próxima.

## Plano proposto

Princípios: o gerador produz os próprios LODs a partir das mesmas curvas
(nada de modelos feitos à mão), o Horizon decide o que mostrar, tudo exposto por
MCP/editor e versionado. Medir cada passo com o mesmo probe deste documento.

Metas iniciais no M4 Pro a 1600×1000: grama ≤ 5 ms de GPU num raio útil de
150–200 m; árvore ancestral ≤ 5 ms a qualquer distância; vegetação total ≤ 12 ms.

**Fase 1: cortes baratos na grama atual (dias).**
- Lâminas como superfície de uma face (ou culling real de faces de trás) e
  remover o `discard` de faces; medir o efeito do `discard` restante.
- Pluma/haste como população própria e esparsa (só os sítios com haste), em vez
  de vértices escondidos em todos os sítios.
- Passe de compute que calcula o estado de cada planta uma vez (raiz, altura,
  nível, exclusão, vento) e escreve uma lista compacta por nível para desenho
  indireto; o vertex shader só lê esse estado.

**Fase 2: LODs gerados pelo gerador botânico para gramíneas (1–2 semanas).**
- O bake emite níveis próprios das mesmas curvas: fita de 5–7 segmentos de uma
  face com normal curvada (perto), 2–3 segmentos (meio), tufo em cartão
  cruzado/"clump" (longe), e por fim um campo de cor/normal/altura de vegetação
  que o shader do terreno usa além de ~100 m. Transição por morph de vértices,
  não por sumiço.
- Pluma com material translúcido e escala revisada.
- Publicar esses níveis pelo contrato `horizon_lod::generated` (commit
  6cde61b2 da frente da montanha), com seleção por erro projetado em pixels.

**Fase 3: árvores no planeta (1–2 semanas).**
- Habilitar a seleção de LOD em quadros planetários (botânica e genérica).
- Migrar os níveis geométricos botânicos para `generated::Pack`, mantendo o
  seletor de órgãos/cartões/impostores das plantas como produtor.
- Musgo: nível que vira material/relevo na madeira a distância, em vez de 5,5 M
  triângulos.
- Impostores de objeto (protótipo IGOIM1) e HLOD por região para vista aérea.

**Fase 4: qualidade de luz da vegetação.**
- Transmissão e iluminação de duas faces para órgãos finos, oclusão na base e
  dentro da copa, sombra barata da grama (contato/tela), cor de vegetação no
  terreno distante.

**Fase 5: submissão dirigida pela GPU.** Clusters/meshlets com culling por
cluster e Hi-Z (já existe oclusão por instância), sombras com representação e
orçamento próprios.

## Fase 1: resultados

Medido com o mesmo método, cena sem a árvore, mediana de cinco capturas
aquecidas, passe `scene` em ms. Todas as imagens são idênticas pixel a pixel à
versão anterior (6 de 6 na cena sem árvore e o Mundo completo).

| Vista | Resolução | Antes | Depois | Triângulos desenhados antes → depois |
|---|---|---:|---:|---:|
| v0 | 1600×1000 | 59,4 | 32,3 | 158 M → 48 M |
| v0 | 2048×1280 | 80,8 | 37,1 | — → 69 M |
| v90 | 1600×1000 | 59,1 | 29,6 | — → 50 M |
| v90 | 2048×1280 | 83,0 | 37,9 | — → 71 M |
| v200 | 1600×1000 | 59,7 | 31,4 | — → 51 M |
| v200 | 2048×1280 | 78,6 | 36,9 | — → 70 M |

O que mudou:

- **Faces de trás.** Na grama do planeta o rasterizador descarta a pele de
  trás de cada lâmina, e o limite do horizonte vale por planta no vértice. O
  fragment shader não tem mais `discard`. Ganho de 0 a 7%: a grama não é
  limitada por pixels. `IGNIS_HORIZON_GRASS_TWO_SIDED=1` volta ao caminho
  anterior.
- **Triângulos agrupados por órgão.** Cada nível do template guarda os
  triângulos de cada órgão (24 folhas e haste+flor) em sequência. Só isso
  levou de 59 para 49 ms, pela localidade.
- **Listas de desenho por órgão.** A seleção na GPU já sabia quais órgãos de
  cada planta aparecem. Agora ela também monta uma lista de instâncias para cada
  par (nível, órgão), e a grama é desenhada com uma chamada indireta por par
  (150 no Mundo). Antes, cada planta mantida desenhava o template inteiro e
  escondia os órgãos invisíveis no vertex shader: 67% dos vértices eram
  montados à toa, quase todos da haste+flor, que só aparece em 19% dos sítios.
  Se a lista estourar o orçamento (8 M entradas), o próprio passe da GPU volta
  ao caminho anterior no mesmo quadro. `IGNIS_HORIZON_FIELD_ORGANS=0` desliga.

O passo "estado da planta calculado uma vez" foi adiado: com as listas por
órgão, o custo restante vem do número de vértices por lâmina (304 triângulos
por folha no nível 0), que é o alvo da Fase 2. Calcular o estado por instância
exigiria ~37 MB por quadro para um ganho menor que reduzir a geometria.

## Fase 2: resultados

Os níveis da grama agora podem ser gerados pelo próprio gerador botânico, com
uma tolerância geométrica por nível ([detalhes](horizon-grass-generated-levels.md)).
É opcional por configuração (`rendering.generated_levels`). Na cena sem a árvore,
a grama caiu de 30–37 ms para 24–29 ms e de 48–71 M para 21–28 M triângulos.
As plantas próximas ficam iguais e as flores distantes ficam melhores (sem os
buracos da simplificação genérica). Abaixo de ~23 M triângulos o tempo parou de
cair com a geometria: o próximo limite é o custo por instância e por vértice
dos sítios distantes, que é o alvo seguinte (tufos e cor no terreno ao longe).

Medição seguinte: com um vertex shader que retorna na hora, a grama ainda custa
~1 ms por milhão de triângulos. O limite é a montagem de triângulos, não o
cálculo por vértice nem os pixels. Por isso vieram os lotes de 8 ocorrências
por instância (imagem idêntica) e menos folhas nos níveis distantes, mais largas
para manter a cobertura: 21–22 M para 12–13 M triângulos. No caminho apareceu
um bug do gerador: a densidade de folhas da receita usa um hash que dá quase o
mesmo valor para as 24 folhas da gramínea, então ela mantém todas ou nenhuma.

## Fase 3: medidas da árvore ancestral

A receita da árvore (embutida no prop, 49.354 órgãos) assada por tolerância
com `compile_with`, subindo junto o erro da rede de cabos da madeira
(`cable_network.error_m`, `cell_m`):

| Tolerância | Madeira | Folhas | Bake |
|---:|---:|---:|---:|
| fonte | 1.502.723 | 3.560.448 | 45 s |
| 1 cm | 876.661 | 1.023.828 | 35 s |
| 3 cm | 813.247 | 270.148 | 34 s |
| 8 cm | 168.680 | 93.696 | 7 s |

Com o musgo de mundo preparado sobre a madeira de cada nível
(`compile_static_moss_with`, tolerância também na subdivisão das manchas e nas
faixas da borda):

| Tolerância | Musgo | Total da árvore | Distância (0,4 px, 1000 px, 60°) |
|---:|---:|---:|---:|
| fonte | 5.514.934 | 10.578.105 | — |
| 1 cm | 4.734.371 | 6.634.861 | ~22 m |
| 3 cm | 1.760.024 | 2.843.420 | ~65 m |
| 8 cm | 278.121 | 540.498 | ~173 m |
| 20 cm | 31.264 | 169.487 | ~433 m |

As folhas param em ~94 mil (duas faces por folha em 49 mil folhas): abaixo
disso é preciso menos folhas ou cartões.

O musgo (5,5 M triângulos) não sai desse bake: é musgo "de mundo", preparado
depois do posicionamento (`prepare_world_moss`) sobre a madeira já colocada,
com aresta de relevo de 7,5 cm. Os níveis do musgo precisam passar por essa
preparação, com a madeira do próprio nível e a aresta proporcional à
tolerância. Os níveis levam dezenas de segundos para assar, então pertencem à
preparação do ambiente, não ao carregamento.

## Fase 3: o custo real da árvore no Mundo era o material

Com o Mundo completo (árvore no planeta, 1600×1000, M4 Pro), a árvore sozinha
custava ~986 ms de GPU por quadro; com materiais uniformes, 25 ms. Desligando
só a casca anatômica, 83 ms. O horizonte finito (20 km) obrigava todo objeto
do planeta a usar a entrada de fragmento com descarte de horizonte, e o
caminho pré-assado da anatomia exige a entrada opaca, então a casca era
avaliada ao vivo por pixel. Agora um draw cujos limites estão inteiros dentro
do horizonte usa o caminho opaco (`Visibility::within`).

| Medida | Antes | Depois |
|---|---:|---:|
| Árvore, sem grama | 986 ms | 27 ms |
| Mundo com grama | ~590 ms | ~55 ms |

A imagem fica igual a olho (0,003% dos pixels acima de 32 níveis). O que sobra
acima dos 25 ms uniformes é o musgo triplanar com normais por pixel.

## Coordenação

- A frente da montanha de rocha criou `horizon_lod::generated` (commit 6cde61b2,
  branch `feat/granular-tool`) e listou levar as plantas para essa entrada como
  passo possível. Esse passo fica neste plano (Fases 2–3), para não haver duas
  implementações.
- Este trabalho usa o worktree `custom-engine-vegetation`, branch
  `analysis/vegetation-performance`, a partir de `main`.

## Referências

- Ghost of Tsushima, GDC 2021, "Procedural Grass in Ghost of Tsushima":
  https://gdcvault.com/play/1027214/
- Resumo técnico (15/7 vértices por lâmina, compute por tile):
  https://threadreaderapp.com/thread/1688939411575119872
- Unreal Engine, Nanite Foliage (folhagem distante em voxels, sem billboards):
  https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-foliage
- AMD GPUOpen, procedural grass com mesh shaders:
  https://gpuopen.com/learn/mesh_shaders/mesh_shaders-procedural_grass_rendering/
- Estudos internos anteriores: horizon-meadow.md,
  horizon-grass-retriangulation.md, botany-lods.md, grassworks-comparison.md,
  horizon-generated-lods.md (na branch da montanha).
