# Impostores octaédricos para vegetação: pesquisa e proposta para o Ignis

Estado: pesquisa e proposta, sem código. Data: 14/12/2026.
Escopo: a técnica que se costuma associar às árvores distantes do GTA. Inclui o
pipeline atual de imagens das plantas (`IGPLANT3`), as lacunas dele e um plano
para gerar impostores octaédricos a partir dos níveis do gerador botânico, em
escala de milhões de plantas vistas de um avião.

Convenção de evidência deste documento:

- **[verificado]**: fonte primária lida nesta pesquisa (documentação oficial,
  repositório, artigo).
- **[secundário]**: relato de terceiros, fórum ou análise de imagem, não
  confirmado pelo autor da técnica ou do jogo.
- **[especulação]**: inferência sem fonte.

---

## 1. Como a técnica funciona

### 1.1 A ideia em uma frase

Fotografa-se a planta de dezenas a centenas de direções. Cada foto guarda
material, não luz: cor base, cobertura, normal e profundidade. As fotos vão para
uma grade dentro de um único atlas. A distância, desenha-se um cartão voltado
para a câmera. O shader escolhe as três fotos mais próximas da direção de visão
e as mistura. A planta é reiluminada pela luz atual a partir da normal guardada.

### 1.2 Captura: direções dispostas num octaedro "desdobrado"

O nome vem do mapeamento octaédrico de direções, o mesmo usado para comprimir
normais (Cigolle et al., JCGT 2014, [paper](https://jcgt.org/published/0003/02/01/paper.pdf)).
Uma direção unitária `d` é projetada na superfície do octaedro
`|x|+|y|+|z| = 1`. O octaedro é então aberto num quadrado `[-1,1]²`.

```
   esfera de direções            octaedro                quadrado (atlas)
        .-'''-.                      /\                 +---+---+---+---+
      /    ^    \                   /  \                | . | . | . | . |
     |   / | \   |      ==>        /----\      ==>      +---+---+---+---+
     |  <--+-->  |                 \    /               | . | . | . | . |
      \    v    /                   \  /                +---+---+---+---+
        '-...-'                      \/                 | . | . | . | . |
                                                        +---+---+---+---+
   cada ponto da grade N×N do quadrado é uma direção de captura (um "frame")
```

Fórmulas (y para cima, como no Ignis):

- **Octaedro completo.** `p = d.xz / (|d.x|+|d.y|+|d.z|)`. Se `d.y < 0`, então
  `p = (1 - |p.yx|) * sign(p)`. O resultado cobre `[-1,1]²`.
- **Hemi-octaedro** (só o hemisfério superior, `d.y ≥ 0`).
  `q = d.xz / (|d.x|+|d.y|+|d.z|)` e `p = (q.x + q.y, q.x - q.y)`. Isso gira o
  losango em 45° e o faz ocupar o quadrado inteiro.
  Inversa: `x = (p.x+p.y)/2`, `z = (p.x-p.y)/2`, `y = 1-|x|-|z|`.
- **Grade.** Com N frames por eixo, os frames ficam nos *vértices* da grade:
  `g = (p*0.5+0.5)*(N-1)`. A célula é `floor(g)` e a posição dentro dela é
  `f = fract(g)`.

Diferente de uma grade latitude-longitude, a distribuição é quase uniforme, sem
aglomerar frames nos polos (Arycama, [Imposter Baking and Rendering](https://arycama.github.io/2024/10/05/Imposters.html)) [verificado].

Cada frame é uma câmera **ortográfica** que olha para o centro do volume
envolvente, na direção `-d`. Ela grava num retângulo do atlas.

### 1.3 Mistura dos 3 frames mais próximos

Cada célula da grade é dividida por uma diagonal em dois triângulos. A direção
de visão cai num deles. Os três vértices do triângulo são os três frames da
mistura, e as coordenadas baricêntricas são os pesos:

```
  (i,j+1) o---------o (i+1,j+1)       se f.x + f.y < 1:
          | \       |                   frames (i,j), (i+1,j), (i,j+1)
          |   \  B  |                   pesos  (1-f.x-f.y, f.x, f.y)
          |  A  \   |                 senão:
          |       \ |                   frames (i+1,j+1), (i+1,j), (i,j+1)
  (i,j)   o---------o (i+1,j)           pesos  (f.x+f.y-1, 1-f.y, 1-f.x)
```

Três amostras bastam. Uma interpolação bilinear na célula pediria quatro
(Arycama) [verificado]. O Impostor Baker da Epic descreve que os impostores
"misturam os três frames capturados mais próximos da câmera num único plano de
sprite" ([docs do Impostor Baker](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)) [verificado].
O Amplify Impostors chama esse modo de "Octahedron", com vizinhança fixa de três
frames. Segundo o manual, ele elimina o *popping* mas gera *ghosting* de perto
([manual do Amplify](https://wiki.amplify.pt/index.php?title=Unity_Products:Amplify_Impostors/Manual)) [verificado].

A direção usada para escolher frames e pesos deve ser a do **centro** do objeto
até a câmera, e não a de cada vértice. Assim todos os vértices escolhem os mesmos
frames e não aparece interpolação incoerente (Arycama) [verificado]. Os três
índices e pesos podem então ser constantes por instância (`flat`).

### 1.4 Projeção em cada frame ("plano virtual") e correção por profundidade

O cartão desenhado fica num plano voltado para a câmera, mas cada frame foi
fotografado num plano diferente. Para cada um dos três frames, o fragmento
intersecta o raio de visão com o plano daquele frame e obtém UVs próprias. No
repositório do Brucks isso aparece como `VirtualPlaneCoordinates_Imposter` e
`ImposterFrameTransform` ([ImpostorBaker](https://github.com/ictusbrucks/ImpostorBaker)) [verificado: nomes dos assets].
A divisão da interseção deve ser feita no fragment shader, porque interpolar
valores já divididos distorce a imagem (Arycama) [verificado].

```
         câmera
            \  raio
             \
   plano do --\------------  frame A (fotografado de A)
   frame A     \    .
                \  .   ponto real da folha (profundidade d_A atrás do plano)
   plano do -----\.----------  frame B
   frame B        \
```

Só com o plano, cada frame mostra a folha em um lugar ligeiramente diferente, e
a mistura produz imagem dupla (ghosting). A **correção por profundidade** lê a
profundidade guardada no frame, desloca o ponto ao longo do raio até a
superfície capturada e reprojeta as UVs. Com isso os três frames passam a apontar
aproximadamente para o mesmo ponto 3D. Há três níveis de custo (docs do Impostor
Baker: *No Parallax*, *Single Sample* e *Iterative*) [verificado]:

1. **Nenhum**: só o plano virtual. Mais barato e com mais ghosting.
2. **Um passo**: semelhante a *bump offset*. Funciona bem em árvores densas, cuja
   profundidade forma uma "casca" coesa. Em árvores esparsas gera ruído; essa
   observação vem de um post no fórum da Unity que comenta a imagem do artigo do
   Brucks ([fórum Unity](https://discussions.unity.com/t/hlod-streaming-octahedral-impostors-using-megacity-subscenes/742223)) [secundário].
3. **Iterativo**: 2 a 4 passos de *ray march* no mapa de profundidade. O modo
   iterativo da Epic usa "Depth Derived Weights" para escolher o melhor raio
   vizinho por pixel [verificado]. O laboratório `object_impostor` do Ignis já
   faz 4 passos (seção 4.3).

A mesma profundidade permite escrever um valor de profundidade por pixel
(*pixel depth offset*). Com ele o impostor intersecta corretamente o terreno e
outros objetos, projeta e recebe sombra e participa de SSAO (Arycama)
[verificado]. Esse recurso tem custo: escrever `frag_depth` desliga o teste de
profundidade antecipado. Há relatos de impostores pretos com PDO alto
([fórum Unreal](https://forums.unrealengine.com/t/material-showing-black-on-octahedral-imposter/554486)) [secundário].

### 1.5 Canais e reiluminação

Os frames guardam **entradas de material**, não imagem iluminada. A luz é
calculada em tempo real com a normal guardada. Por isso o sol pode mudar, a
sombra pode cair sobre o impostor e o ciclo dia/noite funciona.

| Implementação | Mapas típicos |
| --- | --- |
| Amplify Impostors | Albedo(RGB)+Alpha(A); Specular(RGB)+Smoothness(A); Normal de objeto(RGB)+Profundidade(A); Emissão(RGB)+AO(A). Até 8 mapas customizados [verificado] |
| Impostor Baker (Epic) | BaseColor, Normal, Emissive, Subsurface…; canais escalares empacotáveis: Roughness, Opacity, Depth… "A maioria só precisa de BaseColor e Normal" [verificado] |
| Godot (SIsilicon) | `base` (albedo), `norm_depth` (normal+profundidade), `orm` (oclusão, rugosidade, metal) ([repo](https://github.com/SIsilicon/Godot-Octahedral-Impostors)) [verificado] |

Para vegetação ainda importam a **transmissão** (luz atravessando a folha) e
uma **oclusão** interna da copa. Sem essa oclusão, a copa reiluminada parece
oca.

### 1.6 Recorte justo por frame (o "footprint mínimo")

Uma árvore ocupa uma fração pequena do quadrado que envolve sua esfera. Há dois
desperdícios diferentes:

1. **Texels desperdiçados no atlas.** O frame tem resolução fixa, mas o conteúdo
   ocupa só parte dele. A solução é enquadrar a câmera ortográfica de cada frame
   no retângulo 2D justo da silhueta naquele ângulo e guardar esse retângulo por
   frame. Uma árvore alta e fina vista de lado usa então a largura toda da
   célula.
2. **Overdraw de pixels transparentes.** Um quad que envolve a esfera tem muitos
   pixels com alpha zero, e cada um ainda executa o fragment shader. As soluções
   recortam a geometria do cartão:
   - O Amplify gera uma malha de recorte com **4 a 16 vértices** e uma tolerância
     de contorno [verificado]. Segundo Ben Golus, esse gerador corta mais de 50%
     dos fragmentos em alguns casos [secundário: post no X citado em
     [vault80](https://vault80.com/blog/impostors-eight-quads/)].
   - O sprite do Impostor Baker tem **8 triângulos e 9 vértices**, recortado a
     partir das capturas com mip [verificado]. No repositório original existem
     `BP_Generate_ImposterSprites`, `M_VSShrink` e um debug
     `BP_GeneratePerFrameMesh` [verificado: nomes].
   - *Billboard clouds* com encaixe justo no Simplygon: aqui a geometria segue a
     opacidade e pode até dispensar o teste de alpha ([Simplygon](https://www.simplygon.com/posts/5bc0307a-b796-4947-a845-965d0c46a3c8)) [verificado].
   - **Faixas horizontais**: o cartão é dividido em K faixas, e cada uma tem a
     largura da silhueta naquela altura (seção 3).

```
  quad da esfera           estrela de 8 raios         8 faixas horizontais
  +---------------+         ____                       |  ==  |
  |      ***      |        / ** \___                   | ==== |
  |    *******    |       | *******  \                 |======|
  |   *********   |       | *********|                 |======|
  |    *******    |        \ *******/                  | ==== |
  |      | |      |         \_| |__/                   |  ||  |
  |      | |      |           | |                      |  ||  |
  +---------------+           |_|                      |  ||  |
  ~70–80% de ar             ~2× de ar                  ~1,8× (abeto)
```

Medições de vault80, em silhuetas procedurais próprias e não do GTA
[secundário]. Uma palmeira num quad único tem 80% de ar, cerca de 4,9
fragmentos por fragmento útil. Num abeto, 8 faixas dão ×1,78 e o fecho convexo
dá ×1,85. Na palmeira de copa redonda, o fecho dá ×3,54 e 8 faixas dão ×3,76; só
com 16 faixas as faixas superam o fecho. Numa floresta, as faixas cortaram cerca
de 9% dos fragmentos de impostor, porque o overdraw *entre* árvores não muda.
Golus alerta que triângulos muito finos e longos podem custar mais do que o
overdraw que evitam [secundário].

Com mistura de 3 frames, o recorte em tempo de execução precisa cobrir a
**união** das silhuetas dos três frames, mais a margem da correção de
paralaxe.

### 1.7 Transição para as malhas

- **Dithered cross-fade.** Durante uma faixa de distância ou de tempo, malha e
  impostor são desenhados juntos com máscaras de dither complementares. O
  Amplify suporta isso e diz que o cross-fade funciona quando o impostor
  "combina com o LOD anterior" [verificado]. Sem TAA o dither aparece como
  ruído; com TAA ele se integra.
- **Alpha-to-coverage (A2C).** Converte o alpha num padrão de amostras de MSAA,
  o que suaviza a borda do teste de alpha e o fade
  ([Ben Golus, *Anti-aliased Alpha Test*](https://bgolus.medium.com/anti-aliased-alpha-test-the-esoteric-alpha-to-coverage-8b177335ae4f)).
  **Exige MSAA.** O Ignis renderiza com `sample_count: 1` (seção 4), então A2C
  não está disponível hoje.
- **Mips de cobertura.** Na média do mip, a cobertura de folhas finas cai, e a
  árvore distante "afina" e some. As correções conhecidas são escalar o alpha
  de cada mip para preservar a fração coberta (técnica de Castaño, *Computing
  Alpha Mipmaps*, [ludicon](http://www.ludicon.com/castano/blog/articles/computing-alpha-mipmaps/);
  URL não verificada nesta sessão) ou guardar alpha como *distance field*. O
  repositório do Brucks tem `M_Sample_Frame_DFAlpha` [verificado: nome].

### 1.8 Sombras

Duas abordagens:

1. **Desenhar o impostor no passe de sombra** com frames escolhidos pela direção
   **da luz**, e não da câmera. Para uma luz direcional a direção é a mesma para
   todas as instâncias: o conjunto de frames é uniforme, e o custo é baixo. O
   alpha passa por teste ou dither estocástico. Com profundidade, a sombra cai
   no lugar certo, e não no plano do cartão. O Amplify expõe "Shadow Bias" e
   "Shadow View" [verificado].
2. **Além do alcance do mapa de sombra**, não há sombra projetada. O que fica é
   a oclusão interna gravada no impostor e, opcionalmente, um escurecimento do
   terreno sob a copa.

Para **receber** sombra, o fragmento usa o ponto 3D reconstruído pela
profundidade, e não o ponto do cartão. Sem isso a sombra "escorrega" pelo
cartão.

### 1.9 Vento

Nenhuma das fontes primárias lidas (Impostor Baker, Amplify, Godot) documenta
vento em impostores [verificado: ausência]. O repositório do Brucks tem um
`Motion_4WayChaos_Normal_Time`, que sugere uma perturbação animada de normal/UV
[verificado: nome; uso não confirmado]. As opções práticas, da mais barata à
mais cara:

1. **Balanço do cartão inteiro.** Os vértices de cima do cartão são deslocados
   ao longo do vento, com peso que cresce com a altura (flexão de viga). Usa
   poucos vértices e é coerente com a flexão de baixa frequência do tronco na
   malha.
2. **Tremor da copa no espaço de UV.** Um ruído animado desloca as UVs onde um
   canal "flexibilidade" (folha, ponta de galho) é alto.
3. **Nada.** A partir de algumas dezenas de pixels, o balanço é sub-pixel.

O ponto delicado é a **transição**: o balanço do impostor precisa bater com o da
malha naquele instante. Caso contrário, a árvore "pula" ao trocar de nível.

### 1.10 Variantes com camadas

- **Multicamada de profundidade.** Guardam-se 2 ou mais camadas por frame
  (frente e trás, ou *depth peeling*). Isso reduz o ruído da paralaxe em copas
  esparsas, ao custo de dobrar mapas e amostras.
- **Fatias volumétricas** (*Volumetric Billboards*, Decaudin e Neyret, CGF 2009).
  O objeto é voxelizado em 6 pilhas de fatias alinhadas aos eixos e renderizado
  por fatias, sem ordenação ([projeto](https://phildec.users.sourceforge.net/Research/VolumetricBillboards.php)).
  O antecessor para florestas é *Rendering Forest Scenes in Real-Time*, EGSR
  2004 ([INRIA](https://evasion.inrialpes.fr/Publications/2004/DN04)) [verificado].
  É bom para sobrevoo e translucidez, mas custa muita memória e banda.
- **"True impostors"**: ray march completo num campo de altura por frame
  (Risser, GPU Gems 3 cap. 21,
  [NVIDIA](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-21-true-impostors)).
- **Faixas horizontais de geometria** (seção 3). Não são camadas de profundidade.
  São uma forma de recorte do cartão para cortar overdraw.

---

## 2. Variantes e trade-offs

### 2.1 Hemi-octaedro × octaedro completo

| | Hemi-octaedro | Octaedro completo |
| --- | --- | --- |
| Cobertura | Só o hemisfério de cima | Todas as direções |
| Resolução angular com o mesmo N | 2× melhor (metade do ângulo sólido) | — |
| Espaçamento médio entre frames | ≈ √(2π)/N rad ≈ **143°/N** | ≈ √(4π)/N rad ≈ **203°/N** |
| Uso típico | Árvores e plantas em solo | Rochas soltas, objetos que se vê por baixo |
| Defeito | De baixo do horizonte, o resultado é errado (o shader prende a direção ao horizonte) | Desperdiça metade dos frames numa planta |

A Epic diz que o Fortnite Battle Royale usa **impostores de hemisfério superior
em todas as árvores quando o Nanite está desligado** (docs do Impostor Baker)
[verificado]. A Unity/Pixyz descreve o hemi como "para quando o usuário não vê o
modelo por baixo"
([docs](https://docs.unity3d.com/Packages/com.unity.industry.toolkit@3.2/manual/Actions/Autogenerated/BakeImpostor.html))
[verificado]. O Godot (SIsilicon) também recomenda hemi para folhagem, porque dá
mais resolução nas vistas laterais [verificado].

**Para o Ignis**, a câmera de avião olha de cima, e a câmera em solo olha quase
na horizontal. Os dois casos estão no hemisfério superior **local** da planta.
Como o frame é local à instância, isso vale também num planeta, onde o "para
cima" é a normal do solo. O hemi-octaedro é o padrão certo. O octaedro completo
fica como parâmetro para objetos sem orientação de solo.

### 2.2 Número de frames e resolução

Dois parâmetros independentes:

- **N (frames por eixo)** controla o erro angular: quanto a vista misturada
  difere da vista real. Com hemi, N=8 dá cerca de 18°, N=12 cerca de 12° e N=16
  cerca de 9°. Com paralaxe por profundidade, N baixo já é aceitável. Sem
  paralaxe, o ghosting cresce com o espaçamento.
- **px por frame** controla a nitidez. O frame precisa de pelo menos tantos
  texels quanto o diâmetro máximo em pixels em que o impostor é usado. Com
  recorte justo, o aproveitamento melhora.

Referências públicas:

| Fonte | Configuração |
| --- | --- |
| Epic / Fortnite | `FramesXY = 12` (144 frames) para folhagem distante; textura final **2048**; captura padrão de 512 por subframe, com supersampling recomendado de 2× (docs do Impostor Baker) [verificado] |
| Fortnite, árvores pequenas × pinheiros | 8×8 × 12×12, citado num post de fórum que repassa um artigo da Epic [secundário, não confirmado] |
| Amplify | Exemplo com 16 eixos (256 frames). Mapas de 2k "geralmente OK" no desktop, 1k pode bastar no celular. O gargalo costuma ser amostragem e banda de textura [verificado] |
| Godot (SIsilicon) | Grade recomendada de 16 [verificado] |
| Arycama | Exemplo de 12×12 frames de 128² [verificado] |
| three.js | Atlas hemi-octaédrico 8×8 [secundário] |

Tamanho do frame no atlas: com atlas de lado A e N frames por eixo, o frame tem
`A/N` px. 2048/12 ≈ 170 px; 1024/8 = 128 px; 1024/16 = 64 px.

### 2.3 Atlas único × array de texturas

Um atlas 2D com células precisa de *gutters* (margens) e de mip limitado, senão
há vazamento entre células. Arycama prefere `texture_2d_array` com um frame por
camada, que não vaza e não tem limite de forma [verificado]. O custo é o limite
de camadas: o padrão do wgpu é `max_texture_array_layers = 256`. Para muitas
espécies, a alternativa prática é **uma camada por espécie** (o atlas da espécie
inteiro numa camada), com gutters de 2 a 4 px e mip máximo limitado.

### 2.4 Profundidade: plano, um passo, iterativo, multicamada

| Modo | Amostras de textura (3 frames) | Qualidade | Quando |
| --- | --- | --- | --- |
| Plano virtual | 3×(cor+normal) | Ghosting visível perto | Impostores < ~40 px |
| 1 passo | +3 de profundidade | Bom em copa densa | Padrão |
| Iterativo (2–4) | +6 a 12 de profundidade | Bom em copa esparsa | Espécies esparsas, perto da transição |
| 2 camadas | ~2× tudo | Corrige "buracos" de copa aberta | Só onde a medição justificar |

### 2.5 Recorte do cartão

| Forma | Triângulos | Overdraw | Observação |
| --- | --- | --- | --- |
| Quad da esfera | 2 | Alto (70–80% de ar) | O menor custo de vértice; ideal quando o impostor tem poucos pixels |
| Quad justo por frame | 2 | Médio | Precisa da união dos 3 frames |
| Estrela/octógono por frame (8 raios) | 8 | Baixo | Equivale ao sprite de 8 triângulos da Epic e funciona bem vista de cima |
| K faixas horizontais | 2K | Baixo em espécies altas | Bom de lado (palmeira, conífera); pior vista de cima |

**Fato medido no Ignis** (memória do projeto, M4 Pro): o custo é de cerca de
**1 ms por milhão de triângulos**, mesmo com vertex shader vazio (limitado pela
montagem de triângulos). Com um milhão de impostores, cartões de 8 triângulos
custam cerca de 8 ms só de montagem, e quads cerca de 2 ms. O recorte deve,
portanto, **depender do tamanho projetado**: quad abaixo de ~16–24 px e estrela
acima disso.

### 2.6 Pipeline de profundidade e GPUs de tile (Apple)

O `discard` e o `frag_depth` desligam a remoção de superfícies ocultas nas GPUs
TBDR. O próprio Ignis criou `fs_opaque`, sem `discard`, para preservá-la
(`src/scene.wgsl`, linha ~1154). Para impostores, a combinação recomendada é
uma **pré-passada de profundidade** com teste de alpha seguida da passada de cor
com `depth_compare: Equal`, sem `discard`. O jogo "Hard Road", descrito em
vault80, usa exatamente essa "pré-passada gêmea" para seus cartões [secundário].

---

## 3. O que se sabe publicamente sobre o GTA

### 3.1 GTA V

- **Verificado (indireto):** o mundo do GTA V tem modelos LOD e uma hierarquia
  "SLOD" (SLOD1…) para a distância. Mods de vegetação editam modelos e texturas
  LOD/SLOD de árvores
  ([GTA V Remastered Enhanced](https://www.gta5-mods.com/maps/gta-v-remastered-enhanced))
  e, no GTA IV, a textura `tree_lods.wtd`
  ([Nexus](https://www.nexusmods.com/gta4/mods/279)).
- **Não encontrado:** nenhuma publicação técnica da Rockstar sobre o shader das
  árvores distantes do GTA V, nenhuma confirmação de impostores octaédricos no
  GTA V e nenhuma fonte para nomes de shader como `trees_lod2`.

### 3.2 GTA VI

- **Fonte primária da Rockstar:** nenhuma encontrada. Não há palestra,
  artigo ou documentação sobre a renderização de árvores.
- **A imagem viral [secundário]:** um post no X de Ilya Maksimovich
  ([x.com/IlFglososin/status/2126007654388535744](https://x.com/IlFglososin/status/2126007654388535744))
  mostra o wireframe de uma palmeira de uma suposta build do GTA 6, cuja origem
  não é verificável. Segundo a análise de vault80
  ([Eight quads, not one](https://vault80.com/blog/impostors-eight-quads/)), a
  imagem mostra:
  - **8 retângulos horizontais empilhados**, planos e voltados para a câmera,
    cada um dividido por uma diagonal em 2 triângulos;
  - os dois de baixo são estreitos (tronco), os três do meio são os mais largos
    (copa) e os dois de cima voltam a estreitar;
  - **cada faixa tem a largura da árvore naquela altura**;
  - a legenda original diz que isso serve para "minimizar o alpha testing".
- **O que a imagem não mostra** (vault80, explicitamente): como é texturizado
  e iluminado, se há fade, se cada faixa se orienta à câmera sozinha, se o número
  de faixas muda com a distância, o tamanho do atlas, o número de frames e o
  método de captura.
- **Leituras conflitantes [secundário]:** sites de notícia afirmam que "as
  árvores distantes do GTA 6 são impostores octaédricos"
  ([agihunt](https://agihunt.info/en/p/1a256d2454a8fb6b00c69b7fa11)). Vault80
  argumenta o contrário: para essa palmeira, faixas seriam a ferramenta, e não
  um impostor octaédrico assado. Ben Golus comparou o caso ao GIF de frustum
  culling do Horizon Zero Dawn: "uma ideia esperta na superfície". Ele lembrou
  que o gerador de malha do Amplify já corta mais de 50% dos fragmentos e que
  triângulos finos podem sair mais caros
  ([x.com/bgolus/status/2126132684724584886](https://x.com/bgolus/status/2126132684724584886),
  via resumo de busca e vault80).
- **Fontes a descartar:** `rockstar-files.pages.dev` fala em "billboard-imposter
  LODs com captura octaédrica" no pântano, sem fonte alguma. Trate como
  [especulação].

### 3.3 Como isso se relaciona com a descrição do dono

| Descrição | Situação |
| --- | --- |
| "Dezenas de capturas de todos os ângulos numa grade" | É o impostor octaédrico (Brucks/Epic/Amplify) [verificado como técnica]. Que o GTA use isso: [secundário] |
| "À distância, textura no lugar da geometria" | Verdadeiro para qualquer impostor ou billboard |
| "Capturas em várias camadas horizontais (fatias de profundidade)" | A única evidência pública (a palmeira) mostra **faixas horizontais de geometria** recortando o cartão, e **não** fatias de profundidade. Fatias de profundidade são outra variante (seção 1.10) |
| "Footprint de cada vista reduzido ao mínimo visível" | É o recorte justo por frame, ou por faixa (seção 1.6). A palmeira mostra isso por faixa [secundário] |

**Conclusão:** "GTA usa impostores octaédricos com faixas" é uma hipótese
plausível, mas não confirmada. O que dá para adotar com segurança é a
combinação que as fontes verificadas sustentam: atlas octaédrico, mistura de 3
frames, profundidade e normal para reiluminar, e geometria de recorte justa por
frame. A forma do recorte (estrela ou faixas) é um parâmetro, não uma decisão
fixa.

### 3.4 Outras referências de estado da arte

- **Fortnite:** impostores de hemisfério nas árvores sem Nanite, FramesXY=12,
  2048 [verificado]. O artigo de 2017 da Epic sobre o Battle Royale trata de HLOD
  com Simplygon, não de impostores
  ([Epic](https://www.unrealengine.com/tech-blog/unreal-engine-improvements-for-fortnite-battle-royale))
  [verificado].
- **Unreal 5.7, Nanite Foliage:** na distância a folhagem colapsa em **voxels**,
  sem billboards. O recurso é composto de *Assemblies* e *Skinning* (vento) e
  foi lançado como experimental
  ([UE 5.7](https://www.unrealengine.com/news/unreal-engine-5-7-is-now-available),
  [80.lv](https://80.lv/articles/get-a-glimpse-of-nanite-foliage-with-voxel-representation-in-ue5-7))
  [verificado em notícia]. É a alternativa de longo prazo aos impostores. Ela
  depende de um pipeline de geometria virtualizada que o Ignis não tem.
- **Artigo original do Brucks** (2018,
  [shaderbits.com/blog/octahedral-impostors](https://shaderbits.com/blog/octahedral-impostors)):
  o corpo do texto é carregado por script e não pôde ser lido nesta sessão. Os
  fatos atribuídos ao método aqui vêm da documentação da Epic, do repositório
  [ictusbrucks/ImpostorBaker](https://github.com/ictusbrucks/ImpostorBaker) e
  de implementações derivadas.

---

## 4. Pipeline atual do Ignis e lacunas

### 4.1 O que existe

**Pacote `IGPLANT3`** (`src/botany/representations.rs`):

- `Pack { version: 3, levels, views: Vec<View>, limits_px: [600,140,40,10], … }`.
- Os níveis `levels[0]` (geométrico), `levels[1]` (cartões) e `levels[2]`
  (near) são bakes do gerador com tolerância `span/px`. É o contrato "o gerador
  produz os próprios níveis".
- As imagens vêm de `horizon_lod::compiler::plant_images`, a partir da cena
  local com os padrões de material dobrados na tinta média.
- Cada `View { image, billboard, azimuth, elevation }` aponta para **dois assets
  de malha**: o impostor e o billboard.
- A validação limita `views.len() <= 64`. O salt do hash de receita é
  `"ignis-plant-levels-8"`.
- Materiais com padrão, transparentes, rigados ou com `unique_instances` **não
  recebem imagens**. Nesse caso o pacote registra o aviso "Image atlas
  unsupported material/rig". A memória do projeto registra que isso já acontece
  com as espécies `arv_*`.

**Bake** (`src/horizon_lod/compiler.rs`, `plant_images`, linha ~573):

- Rasterizador de CPU (`Raster`) com 1 amostra por pixel e z-buffer do mais
  próximo.
- Grade latitude-longitude de **3 elevações (−0,35, 0,2 e 0,75 rad, ou −20°, 11°
  e 43°) × 8 azimutes** = 24 vistas.
- Tiles de 64 px com gutter de 8 px (passo de 80 px), 6 por linha, num atlas de
  512².
- Enquadramento pela **esfera envolvente** (`extent = 2·radius`) igual em todas
  as vistas.
- Cada texel guarda um `Sample` completo (cor+rugosidade, metal, altura,
  opacidade, AO, emissão, transmissão). A `foliage_shade` é **multiplicada na
  cor**.
- A normal por texel existe no `Raster`, mas só é usada **nos 81 vértices** de
  uma grade 8×8 que vira a malha do impostor (128 triângulos com `z` do
  z-buffer). O billboard é um quad.
- Mips com média ponderada pela cobertura e dilatação de cor.

**Seleção** (`src/botany/representations/selection.rs`):

- CPU, por grupo de instâncias, a cada quadro. Calcula o diâmetro projetado da
  esfera e escolhe o rank (source, near, geométrico, cartões, impostor,
  billboard) com 10% de histerese.
- A vista do impostor é a **mais próxima** (`max_by` do produto escalar), **sem
  mistura**.
- O billboard é girado pela CPU para a câmera **a cada quadro**. Comentário no
  código: "Billboards turn with the camera, so they always rebuild".
- Tinta por instância ou planta incompleta proíbe as imagens.
- O seletor fica desligado em quadros planetários, com seleção de malha ativa e
  com `planet_air`.

**Desenho** (`src/scene.wgsl` e `src/render_instances.rs`):

- Os assets de impostor e billboard são malhas comuns. Usam `vs_shared` com
  `StaticInstance` de **80 bytes** (`INSTANCE_BYTES = 80` em
  `src/render_cull.rs`) e `fs_main`/`shade_surface`.
- O material é procedural "fixo" (`procedural.x == 3` com texturas ou `2` com
  buffer), em modo Mask com `cutoff 0.3`, ou seja, com `discard`.
- As texturas fixas são três `Rgba16Float` array (`src/render/fixed_materials.rs`),
  **24 B/texel** com mip.
- `fs_distant` é outro caminho: horizonte, cor plana e sem textura. Não é o
  caminho dos impostores de planta.

**Culling na GPU** (`src/render_cull.rs`): faz frustum culling de uma lista
retida em blocos de 1024 instâncias e escreve argumentos indiretos. Fica ativo
só sem horizonte, planeta, microgeometria, regiões ou Z reverso.

### 4.2 Lacunas, por gravidade para o alvo "milhões vistos de avião"

1. **Sem vistas de cima.** A elevação máxima capturada é 43°. De um avião (60° a
   90°) a vista escolhida é a de 43°: silhueta lateral vista de cima, errada. É a
   lacuna mais grave para o alvo.
2. **Seleção e billboards na CPU.** Selecionar por instância e girar billboards a
   cada quadro é O(n) na CPU. Não escala para milhões. O seletor também não roda
   em quadros planetários, onde o jogo vive.
3. **Instância grande.** São 80 B por instância. Cinco milhões de plantas
   ocupam 400 MB só de instâncias. Com 16 B, ocupariam 80 MB.
4. **Sem mistura de vistas.** Há *popping* a cada troca entre 24 vistas
   (espaçamento de ~45° em azimute).
5. **Normais e profundidade grosseiras.** A normal só existe em 81 vértices, e a
   iluminação perde o detalhe da copa. A profundidade em grade 8×8 interpola
   através de buracos da silhueta e deforma a borda.
6. **Desperdício de atlas.** As 24 vistas de 64² ocupam 98.304 texels de 262.144
   (**37,5%** do atlas). Dentro de cada tile, a esfera envolvente desperdiça
   ainda mais. Numa árvore alta, a copa vista de cima ocupa uma fração pequena do
   quadrado 2R.
7. **Memória cara para pouco detalhe.** Na GPU são 3 × `Rgba16Float` = 24 B/texel,
   cerca de 8 MiB por espécie com mips. Na CPU, o `Pack` mantém `Sample` em `f32`
   (48 B/texel, 16,8 MB com mips). O documento `plant-render-packages.md`
   registra 33.554.400 B na CPU e 11.184.816 B na GPU para o arbusto
   pingo-de-ouro, incluindo o atlas de cartões.
8. **Shader pesado.** O impostor passa por `shade_surface`, com caminho de
   material procedural, e por `fs_main`, com `discard`. Isso perde o HSR em GPU
   Apple.
9. **Sem supersampling no bake.** Uma amostra por pixel serrilha as folhas
   finas. A média de cobertura nos mips faz a árvore afinar e sumir a distância.
10. **Iluminação parcialmente assada.** `foliage_shade` vai para a cor, e a tinta
    por parte é dobrada. Isso impede a tinta por instância e a cor de estação.
11. **Cobertura de materiais.** O rasterizador de CPU não avalia padrões e
    detalhes, então espécies inteiras ficam sem impostor.
12. **Sem transição suave.** Só existe histerese. Não há cross-fade, A2C (sem
    MSAA) nem TAA.
13. **Sombra.** A malha do impostor, voltada para a câmera, também é usada no
    passe de sombra. A silhueta projetada é a da vista da câmera, não a da luz.
    Há um único mapa ortográfico, sem cascatas
    (`docs/directional-shadows.md`).
14. **Vento.** Plantas deformadas pelo vento ficam fora do pacote, e o impostor
    não tem vento (`docs/plant-render-packages.md`).
15. **Draws.** São 48 assets de imagem por espécie (24 impostores + 24
    billboards). As instâncias de uma espécie se espalham por até 48 malhas
    diferentes.

### 4.3 Um ativo que já existe: o laboratório `object_impostor` (`IGOIM1`)

`src/render/object_impostor.rs` e o diretório `object_impostor/` formam um
protótipo opt-in que já resolve parte do problema na GPU:

- **Bake na GPU** com o próprio `shade_surface` em MRT (`bake.wgsl`): base,
  normal, profundidade `u16` e índice de parte. Isso dá suporte automático a
  todos os materiais que o renderer desenha.
- **Grade latitude-longitude** de 12 azimutes × 4 elevações, até 1,22 rad (70°).
- **Ray march de profundidade em 4 passos** e **mistura de 2 frames** só em
  azimute (`impostor.wgsl`).
- Cor com `PREMULTIPLIED_ALPHA_BLENDING` e `frag_depth`.
- **Sombra com seleção pela direção da luz e descarte estocástico** pelo alpha
  (`fs_object_shadow`).
- Paleta por parte, o que permite tinta por parte em tempo de execução.

Faltam ao laboratório o mapeamento octaédrico, a mistura de 3 frames, o recorte
justo, a compressão e a integração com o `Pack` das plantas. Ele deve ser a
**base do runtime e do bake na GPU** da proposta, e não um sistema paralelo.

---

## 5. Proposta para o Ignis

Princípios aplicados (de `docs/vision.md` e `CLAUDE.md`):

- O impostor é **um sistema parametrizado**, não "o impostor das árvores". O
  layout, N, a resolução, os canais, o recorte, as camadas de profundidade e o
  vento são parâmetros. Pedras, casas e cenários usam o mesmo caminho.
- O gerador é dono do nível. A imagem é assada a partir de um nível do gerador
  na tolerância que o texel permite.
- Tudo é exposto pelo dispatcher (MCP) ao mesmo tempo que no editor.
- Validar antes de mutar e versionar o formato.

### 5.1 Bake

**Duas implementações, um formato de saída:**

1. **Rasterizador de CPU melhorado** (fase 1). Evolui o `Raster` existente:
   determinístico, sem GPU e suficiente para os materiais já suportados.
   Paraleliza por frame com `std::thread::scope`; o projeto não usa rayon.
2. **Captura na GPU** (fase 5). Reaproveita o bake do `object_impostor` com
   `shade_surface`. Cobre todos os materiais (padrões, anatomia, musgo) e garante
   que o impostor tenha **o mesmo material** que a malha vizinha na transição. A
   CPU fica como fallback quando não há dispositivo.

**Entrada do bake (gerador como dono):** em vez da fonte completa (10,6 M
triângulos na árvore ancestral), usa-se o nível do gerador com tolerância
`span / (frame_px · s)`, onde `s` é o fator de supersampling. É a mesma regra
de `baked(px)` em `compile_placed`, agora com o diâmetro do texel do frame. O
bake fica ordens de grandeza mais barato, e a imagem continua sendo "um nível do
gerador a uma tolerância maior".

**Layout dos frames:**

- `layout: Hemi | Full`, com padrão Hemi.
- `grid: N`, com padrão **8** para arbustos e árvores comuns, 12 para espécies de
  destaque e intervalo validado de 4 a 32.
- `atlas_px`, com padrão **1024** (frames de 128 px) e 512 para arbustos.
- Frames nos vértices da grade hemi-octaédrica (seção 1.2), uma célula por frame
  e gutter de 4 px.

**Recorte justo por frame**, em duas passadas:

1. **Passada de cobertura** em baixa resolução (por exemplo, 64²), enquadrada na
   esfera. Mede o retângulo 2D justo da silhueta no plano do frame,
   `rect_f = [min.x, min.y, max.x, max.y]` em metros, mais 1 texel de margem.
   Mede também os **raios polares** da cobertura em 8 setores angulares a partir
   do centro, o que dá a estrela de recorte (`hull_f: [u8; 8]` normalizados por
   R).
2. **Passada final** com a câmera ortográfica ajustada a `rect_f`, com escala
   **não uniforme** em x e y para preencher a célula inteira. A árvore alta vista
   de lado passa a usar a largura toda, e a copa vista de cima usa o quadrado
   todo. O shader desfaz a escala com o `rect_f` do frame.

```
  célula do atlas (128×128)
  antes (esfera)              depois (rect_f, escala não uniforme)
  +----------------+          +----------------+
  |      .--.      |          |  .----------.  |
  |     ( ** )     |          | (  ********  ) |
  |      '||'      |   ==>    |  '----||----'  |
  |       ||       |          |       ||       |
  |       ||       |          |       ||       |
  +----------------+          +----------------+
  ~25–40% de texels úteis      ~70–90% de texels úteis
```

**Canais** (3 mapas do mesmo tamanho, uma camada por espécie):

| Mapa | R | G | B | A | Formato |
| --- | --- | --- | --- | --- | --- |
| A: superfície | albedo R | albedo G | albedo B | cobertura (alpha) | sRGB; BC7 se houver |
| B: geometria | normal oct X | normal oct Y | profundidade (−R..R ao longo do eixo do frame) | AO da copa (`foliage_light`) | linear; BC7 se houver |
| C: resposta | rugosidade | transmissão | parte (madeira/folha/musgo, amostra nearest) | flexibilidade ao vento | linear; RGBA8 (BC7 perde a parte) |

- A normal fica em **espaço do objeto** e é codificada em octaedro (Cigolle). A
  instância a gira com o yaw e a orientação ao solo.
- A **AO separada da cor** permite reiluminar. Ela é o mesmo `foliage_light` que
  `vs_shared` aplica à malha, avaliado na posição do texel, o que dá
  consistência na transição.
- A **parte** habilita a tinta por instância e por parte, como a paleta do
  `object_impostor`, e a cor de estação aplicada só às folhas. Isso remove a
  regra atual que proíbe imagens quando a instância tem tinta.
- A **flexibilidade** (0 no tronco, 1 nas pontas) é derivada da hierarquia de
  órgãos do gerador (`full.poses[..].parent`) e serve ao tremor de copa.
- O metal e a emissão saem; em vegetação são constantes por espécie. Se algum
  material precisar deles, entram como parâmetro.

**Qualidade do bake:**

- Supersampling de 3×3 por texel, com cobertura = fração de amostras.
- Cor como média ponderada pela cobertura e dilatação de cor nos texels vazios,
  como já é feito.
- **Mips que preservam cobertura:** para cada mip, escolhe-se o limiar de alpha
  que mantém a mesma fração coberta do mip 0, no estilo Castaño. Os mips param em
  `log2(frame_px) − 2` para não misturar células.

**Camadas de profundidade** (parâmetro `depth_layers: 1 | 2`, padrão 1): com 2,
o mapa B ganha uma segunda camada (a superfície de trás, por *depth peeling* no
raster) e o shader passa a usar o iterativo. Só vale ativar depois de medir uma
espécie esparsa (seção 1.10).

### 5.2 Runtime

**Dados por instância distante (16 B)**, num buffer compacto separado do
`StaticInstance` de 80 B:

```
struct FarPlant {            // 16 bytes
  position: vec3<f32>,       // 12 B
  packed: u32,               // yaw:10 | escala log:8 | espécie:10 | semente:4
}
```

A orientação ao solo vem do yaw e da normal do terreno ou do planeta, calculada
no shader. Para instâncias inclinadas, uma variante de 32 B leva um quaternion
compacto.

**Tabela por espécie** (storage buffer): `center`, `R`, N, layout, camada do
array, offset da tabela de frames, `limits_px`, constantes (rugosidade e
transmissão base, metal) e rigidez ao vento. **Por frame** (16 a 24 B):
`rect_f` (4 × f16), `hull_f` (8 × u8) e a faixa de profundidade.

**Seleção na GPU** (estende `render_cull`): um compute por quadro sobre os
blocos da população faz:

1. frustum culling e, quando disponível, Hi-Z;
2. diâmetro projetado, com a mesma fórmula de `Selector::prepare`;
3. escolha de nível: abaixo de `limits_px[impostor]` vai para a lista de
   impostores, e acima disso pertence ao conjunto "perto", tratado pelo seletor
   de CPU atual;
4. variante de recorte por tamanho: **quad (2 triângulos) abaixo de ~20 px e
   estrela (8 triângulos) acima**;
5. faixa de transição, em que a instância entra também numa lista "em fade" com
   fator de dither;
6. escrita compacta e argumentos `draw_indirect` (**um draw por variante de
   recorte para todas as espécies**, porque o atlas é um array com camada por
   espécie).

O seletor de CPU continua dono dos níveis perto (source, near, geométrico e
cartões), mas só sobre o conjunto perto, que tem milhares de instâncias e não
milhões. Ambos avaliam a mesma fórmula com a mesma câmera, então a fronteira é
coerente.

**Vertex shader (`vs_impostor`), esboço:**

```wgsl
// por instância (iguais em todos os vértices):
let s = species[inst.species];
let c = world_center(inst, s);                    // centro da esfera no mundo
let v = to_local(inst, normalize(eye - c));       // direção à câmera no frame local
let g = hemi_oct_encode(clamp_to_hemisphere(v)) * 0.5 + 0.5;
let cell = (g * f32(s.grid - 1));
let (f0, f1, f2, w) = triangle_frames(cell);      // seção 1.3, flat
// cartão: plano voltado à câmera, passando por c - D·R·k (afastado para frente)
// raio do vértice k da estrela = max(hull[f0][k], hull[f1][k], hull[f2][k]) * margem
let p = c + (right * cos(a_k) + up * sin(a_k)) * radius_k + wind_bend(inst, h_k);
out.world = p;  out.frames = vec3<u32>(f0,f1,f2);  out.weights = w;
```

**Fragment shader (`fs_impostor`), esboço:**

```wgsl
let D = normalize(in.world - eye);               // raio, perspectiva-correto
var acc = Surface(); var wsum = 0.0;
for k in 0..3 {
  let F = frame_basis(in.frames[k]);              // reconstruído de (i,j); sem varyings extras
  var uv = plane_uv(in.world, D, F, rect[in.frames[k]]);   // seção 1.4, divisão no FS
  let d  = textureSampleLevel(B, s, uv, layer, lod).b;     // profundidade
  uv     = plane_uv(in.world + D * depth_step(d, D, F), D, F, rect);  // 1 passo
  let a  = textureSample(A, s, uv, layer);
  acc   += decode(a, B, C, uv) * (in.weights[k] * a.a);  wsum += in.weights[k] * a.a;
}
// pré-passada: if wsum < limiar(dither) { discard }  — só na passada de profundidade
// cor: depth Equal, sem discard; luz com o ponto reconstruído
```

**Profundidade:**

- Padrão: **pré-passada** com teste de alpha que escreve a profundidade do
  cartão, mais uma passada de cor com `Equal` e sem `discard`. O cartão é
  **deslocado para frente** em até `k·R` na direção da câmera, para não ser
  cortado pelo terreno em vistas aéreas. Um cartão voltado para a câmera que
  passa pelo centro da árvore afunda a metade de baixo no chão quando visto de
  cima.
- A sombra recebida, a névoa e a atmosfera usam o **ponto reconstruído** pela
  profundidade, não o ponto do cartão.
- Modo de qualidade opcional: `frag_depth` com o ponto reconstruído, para
  interseções corretas com objetos próximos. Desliga o early-z; medir antes de
  adotar.

**Iluminação:** um `fs_impostor` dedicado e enxuto, sem `shade_surface` e
sem o caminho procedural, mas com as mesmas funções de luz:

- difusa com `dielectric` ou Lambert;
- transmissão de folha (o caminho do commit `efb1c5fe`, que deixa o sol
  atravessar as lâminas);
- ambiente pelo `environment_response`;
- AO do mapa B;
- sombra pelo mapa de sombra no ponto reconstruído;
- `atmosphere_surface`.

Lição da memória do projeto: nunca passar `SurfaceMaterial` por valor em WGSL no
Metal.

**Sombras projetadas:**

- O impostor é desenhado no passe de sombra com **frames escolhidos pela
  direção da luz**: uniforme por quadro, mesma tripla de frames para todas as
  instâncias de uma espécie.
- O alpha usa descarte estocástico, como `fs_object_shadow`.
- Só instâncias dentro do volume do mapa de sombra (único, ortográfico) são
  desenhadas.
- Além dele não há sombra projetada. Fica a AO e, em fase futura, o
  escurecimento do terreno sob copa.

**Vento:**

- Uma **textura 2D de vento** de baixa resolução (por exemplo, 64² sobre a
  região visível) é atualizada pela CPU a cada quadro a partir do campo
  analítico de `docs/wind.md`. Usa só o fluxo médio e as rajadas de baixa
  frequência.
- O VS lê o vento no pé da planta e flexiona o cartão: deslocamento ∝ `h²` na
  direção do vento, com amplitude pela rigidez da espécie, que o gerador
  conhece pela altura e pelo diâmetro do tronco.
- O FS aplica o tremor de UV onde a flexibilidade (mapa C) é alta, com amplitude
  que decai com o tamanho projetado.
- **Contrato de transição:** a mesma função de flexão de baixa frequência deve
  ser aplicada aos níveis de malha distantes (cartões e geométrico) no VS.
  Hoje plantas com vento ficam fora do pacote. Sem esse contrato, ou se
  mantém o vento só perto, ou a troca de nível "pula".

**Transição para os níveis de malha:**

- Na faixa de histerese (10% hoje), a instância é desenhada **nos dois níveis**
  com **dither complementar**: máscara de Bayer 4×4 em espaço de tela,
  deslocada pela semente da instância, com limiar `t` num e `1 − t` no outro.
- `t` vem do tamanho projetado, ou de um tempo curto (~0,3 s) para evitar fade
  preso.
- Só as instâncias **em transição** usam um pipeline com `discard`. As outras
  continuam em `fs_opaque` e `fs_impostor` sem `discard`, o que preserva o HSR.
- A2C fica para quando houver MSAA; TAA não existe.

**Além do impostor** (< ~4 px): a árvore vira 1 a 3 pixels e aliasa. O próximo
nível é um campo agregado de floresta (cor, altura e normal de copa) no terreno
ou num HLOD por região, como já previsto em `docs/vegetation-diagnosis.md`, fase
3. Esse nível está fora deste documento, mas é necessário para "milhões vistos de
avião".

### 5.3 Orçamento de atlas e memória

Bytes por espécie com 3 mapas do mesmo tamanho e mips (×4/3):

| Atlas | Grade (hemi) | px/frame | RGBA8 (4 B/texel) | BC7 (1 B/texel)\* |
| --- | --- | --- | --- | --- |
| 512² | 8×8 | 64 | **4,0 MiB** | 1,0 MiB (com C em RGBA8: 2 MiB) |
| 1024² | 8×8 | 128 | **16 MiB** | 4,0 MiB (com C em RGBA8: 8 MiB) |
| 1024² | 16×16 | 64 | 16 MiB | 4,0 MiB |
| 2048² | 12×12 | 170 | 64 MiB | 16 MiB (com C em RGBA8: 32 MiB) |
| Atual (512², 3 × RGBA16F) | 24 vistas | 64 | 8 MiB na GPU, +16,8 MB de `f32` na CPU | — |

\* BC7 exige `TEXTURE_COMPRESSION_BC`, um codificador no bake (dependência nova)
e uma verificação do suporte do adaptador. O projeto não usa compressão de
textura hoje. Nas GPUs Apple, ASTC é a alternativa.

Total para um mundo com **32 espécies** com impostor:

| Configuração | Total |
| --- | --- |
| 1024², 8×8, RGBA8 | 512 MiB (inviável como padrão) |
| 1024², 8×8, A e B em BC7, C em RGBA8 | 256 MiB |
| 512², 8×8, RGBA8 | 128 MiB |
| 1024², 8×8, A e B em BC7, C em RGBA8 de metade da resolução | 128 MiB (4 MiB por espécie) |

Recomendações:

- **Padrão:** 1024², hemi 8×8, A e B em BC7 e C em RGBA8 de metade da
  resolução quando houver BC. Sem BC, 512² RGBA8.
- **Orçamento de residência:** um parâmetro global em MiB. Espécies sem
  instâncias visíveis na região podem sair do array; o array é recriado por
  balde de tamanho, como os baldes 64/256/512 de `fixed_materials`.
- **Pack em disco e na CPU:** guardar **u8** (PNG ou BC já codificado), nunca
  `Sample` em `f32`. Isso remove os 16,8 MB de CPU por espécie.
- **Instâncias:** 16 B × 5 M = 80 MB. A lista de saída por quadro tem o mesmo
  tamanho no pior caso e pode ser 4 B (índice) se o VS reler a instância.

Ordem de grandeza do custo por quadro com **1 M de impostores visíveis**:

- Triângulos: com cerca de 80% em quad e 20% em estrela, ≈ 3,2 M de triângulos
  ≈ **3 ms** no M4 Pro, pela medida de 1 ms/M.
- Pixels: limitados pela tela (1,6 M px a 1600×1000) vezes o overdraw da
  pré-passada. A passada de cor sombreia uma vez por pixel. Cada fragmento de cor
  faz 3 × (A, B, C) + 3 de profundidade = 12 amostras.

### 5.4 Encaixe no `Pack` e versionamento

**Formato novo `IGPLANT4`** (o `MAGIC` muda, e `Pack.version` passa a 4):

```rust
pub struct Impostor {
    pub layout: Layout,              // Hemi | Full
    pub grid: u8,                    // N
    pub atlas_px: u16,
    pub gutter_px: u8,
    pub depth_layers: u8,            // 1 | 2
    pub cutout: Cutout,              // Quad | Star { rays: u8 } | Bands { count: u8 }
    pub frames: Vec<Frame>,          // N² (hemi) — rect, hull, faixa de profundidade
    pub maps: Vec<Map>,              // A, B, C: codificação, mips, bytes, hash
    pub source_level: Tolerance,     // tolerância do nível do gerador usado
    pub bake: BakeInfo,              // cpu|gpu, supersampling, salt do baker
}
pub struct Pack { /* …campos atuais… */ pub impostor: Option<Impostor>, /* views removido */ }
```

- **Remove `views: Vec<View>`** e os 48 assets `_impostor_*`/`_billboard_*`. O
  impostor não é mais malha no catálogo; é um recurso do renderer.
- `limits_px` ganha semântica nova: `[geométrico, cartões, impostor-estrela,
  impostor-quad]`. O billboard deixa de existir como nível próprio, porque é o
  impostor com recorte quad.
- **Validação:**
  - `grid` de 4 a 32; `atlas_px` potência de 2 de 256 a 4096;
    `frames.len() == N²`;
  - `rect` finito e contido em `[-R, R]²`; `hull ≤ 255`;
  - tamanhos de mapa coerentes com mips;
  - orçamento de bytes por pacote (o `MAX_BYTES` atual é 512 MiB).
- **Compatibilidade:** `decode` de `IGPLANT3` devolve "pacote obsoleto". O
  caminho já existente ("companions ausentes ou obsoletos mantêm a renderização
  da fonte") assume, e `prepare_representations` reconstrói. O salt do hash de
  receita passa a `"ignis-plant-levels-9"`. O impostor tem um salt próprio do
  baker, para que mudanças no bake não invalidem os níveis de malha.
- **Landmarks** (`compile_landmark`) e o laboratório `IGOIM1` passam a gerar o
  mesmo `Impostor`. O IGOIM1 é absorvido, sem dois formatos de impostor.
- **MCP e editor (paridade):**
  - `set_representation_policy` ganha `impostor: { layout, grid, atlas_px,
    depth_layers, cutout, compression, supersample }`;
  - `inspect_representations` informa frames, bytes por mapa, **texels úteis
    (%)**, **razão de overdraw por frame** (área do recorte / área coberta),
    tolerância de origem e tempo de bake;
  - `preview_representation` ganha os modos "frame único", "sem mistura",
    "grade de frames", "profundidade", "normal" e "recorte";
  - o painel Vegetação mostra os mesmos campos.
- Na política de impostor por objeto, a tinta por instância deixa de proibir a
  imagem: o canal de parte permite aplicá-la.

### 5.5 Riscos

| Risco | Efeito | Mitigação |
| --- | --- | --- |
| Paralaxe de 1 passo em copa esparsa | Ruído e "fervura" | Modo iterativo por espécie; 2 camadas como último recurso |
| Perda de cobertura nos mips | Árvores somem ou afinam a distância | Mips que preservam cobertura; medir a fração coberta por mip no `inspect` |
| Sem MSAA e sem TAA | Borda serrilhada, dither visível na transição | Transição curta, dither estável por instância, bake com supersampling; A2C quando houver MSAA |
| Divergência de luz entre malha e impostor | Troca visível de tom | Mesmas funções de luz, AO = `foliage_light`, bake na GPU com `shade_surface` (fase 5); comparar com `docs/image-similarity.md` |
| Cartão cortado pelo terreno em vistas aéreas | Base da árvore some | Cartão deslocado para frente; `frag_depth` opcional |
| `discard` e `frag_depth` em GPU TBDR | Perda de HSR, custo de pixel | Pré-passada + `Equal`; `discard` só nas instâncias em fade |
| Triângulos de recorte finos | Custo de montagem maior que o overdraw poupado (Golus) | Recorte por tamanho projetado; medir triângulos e ms, não só fragmentos |
| Memória (32+ espécies) | Centenas de MiB | BC7/ASTC, 512² como fallback, orçamento de residência |
| Dependência de codificador BC7 | Build e tempo de bake | Fase separada; RGBA8 funciona sem ela |
| Bake na GPU exige renderer no preparo | Preparo headless quebra | O CPU fica como fallback com o mesmo formato |
| Vento | Pulo na transição ou planta rígida | Contrato de flexão comum aos níveis distantes; sem vento como fallback explícito e reportado |
| Plantas vivas (crescimento, estações) | Imagem obsoleta | Cor de estação aplicada pelo canal de parte; crescimento invalida pelo hash, como hoje |
| Fronteira CPU/GPU entre seletores | Plantas duplicadas ou ausentes | Mesma fórmula, mesma câmera e faixa de fade explícita; contadores no `inspect` |
| Afirmações sobre o GTA | Decisão baseada em boato | Este documento não depende delas; o recorte é parâmetro |

---

## 6. Plano em fases

As estimativas são em dias de trabalho focado, incluindo validação por build,
clippy e capturas pelo MCP. Seguindo a regra do projeto, não há testes
automatizados novos.

| Fase | Conteúdo | Pronto quando | Estimativa |
| --- | --- | --- | --- |
| **0. Medição** | Cena de banco (o banco de floresta existente, mais uma câmera de avião a 300–1500 m). Registrar a ms do seletor de CPU, triângulos por nível, ms de GPU por passe, memória de atlas e capturas de referência na fronteira de cada nível | Linha de base registrada em `docs/` | 1–2 |
| **1. Bake v4 + desenho básico** | Hemi-octaedro N×N; recorte `rect_f` e `hull_f` por frame; supersampling 3×3; mapas A/B/C em u8 com mips que preservam cobertura; `IGPLANT4` + validação + salt; `fs_impostor` dedicado com **mistura de 3 frames**, plano virtual, normal por texel e AO; recorte em estrela; um draw instanciado por espécie, ainda alimentado pelo seletor de CPU (substituindo views e billboards e removendo a reconstrução por quadro); MCP e painel | Vista de avião correta, sem popping entre frames, sem reconstrução de billboard na CPU, % de texels úteis > 70% no `inspect` | 6–8 |
| **2. Profundidade e sombra** | Correção de 1 passo e iterativa opcional; pré-passada com `Equal`; cartão deslocado contra o terreno; sombra projetada com frames pela luz e alpha estocástico; sombra recebida no ponto reconstruído | Ghosting reduzido em captura A/B; sombra das árvores distantes coerente com a das malhas | 3–4 |
| **3. População distante na GPU** | Buffer `FarPlant` de 16 B; compute de seleção e culling sobre `render_cull`; quad × estrela por tamanho; draw indireto único; seletor de CPU restrito ao conjunto perto; ativo em quadros planetários | 1 M+ de plantas com custo de CPU constante; ms de GPU dentro da estimativa da seção 5.3 | 5–7 |
| **4. Transição e vento** | Dither complementar na faixa de fade (pipeline de `discard` só para instâncias em transição); textura de vento; flexão comum aos níveis distantes; tremor de copa pelo canal de flexibilidade | Sem pulo visível na troca, em captura com vento ativo | 4–5 |
| **5. Bake na GPU e compressão** | Bake com `shade_surface` (do `object_impostor`); espécies `arv_*` e materiais com padrão ganham impostor; BC7/ASTC opcional; array por balde de tamanho com orçamento de residência; absorção do `IGOIM1` | Nenhum aviso "Image atlas unsupported"; memória dentro do orçamento | 5–7 |
| **6. Opcionais medidos** | 2 camadas de profundidade para espécies esparsas; recorte em faixas para espécies altas; MSAA + A2C se o renderer adotar MSAA; campo agregado de floresta abaixo de ~4 px (estudo separado) | Cada item só entra com ganho medido | 3–6 cada |

Total das fases 0 a 5: cerca de **24 a 33 dias**.

---

## Resumo

**Recomendação.** Substituir as 24 vistas latitude-longitude por impostores
**hemi-octaédricos** (8×8 por padrão, 12×12 para espécies de destaque) com
mistura de 3 frames. O bake parte de um nível do gerador na tolerância do texel,
com recorte justo por frame (retângulo e estrela de 8 raios) e mapas
albedo+cobertura, normal+profundidade+AO e rugosidade+transmissão+parte+flexibilidade.
O desenho usa um shader próprio e enxuto, com pré-passada de profundidade e
correção de paralaxe. A escala de milhões exige instâncias de 16 B e seleção na
GPU. Que o GTA use isso não está confirmado: a única evidência é uma imagem
viral, com faixas horizontais de recorte. A técnica se sustenta por Fortnite,
Unreal e Amplify, que são fontes verificadas, e o formato do recorte fica como
parâmetro.

**Primeira fase.** Depois de 1–2 dias de medição, a fase 1 (6–8 dias) entrega:
o bake v4 em CPU (hemi-octaedro, recorte por frame, supersampling, mapas u8 com
mips que preservam cobertura), o formato `IGPLANT4` versionado e o
`fs_impostor` com mistura de 3 frames e normal por texel. Esse impostor é
desenhado instanciado com uma chamada por espécie, ainda pelo seletor atual,
com MCP e painel. Isso corrige a vista aérea, elimina o popping e remove a
reconstrução de billboards na CPU.
