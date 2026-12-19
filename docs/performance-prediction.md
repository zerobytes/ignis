# Benchmark e previsão de desempenho

A Ignis mede uma cena na máquina do desenvolvedor e, a partir dessa medição,
prevê como a mesma cena rodaria em outras máquinas conhecidas (consoles, GPUs
de PC, Steam Deck e outros Macs). Tudo passa pelo dispatcher compartilhado:
o editor, o MCP e a linha de comando usam os mesmos comandos.

## Benchmark

O comando `benchmark` mede a cena aberta, ou a cena indicada em
`settings.scene` (carregada como faz `load_scene`).

```json
{"op": "benchmark", "settings": {
  "scene": "examples/house-e02.scene.json",
  "resolutions": [[960, 540], [1920, 1080]],
  "pose_count": 4, "warmup_frames": 8, "frames": 24,
  "simulation_ticks": 120}}
```

Pela linha de comando (use um build `--release` para tempos de CPU válidos):

```bash
cargo build --release --bin ignis
./target/release/ignis benchmark --scene examples/house-e02.scene.json
```

Opções: `--resolutions 960x540,1920x1080`, `--poses N`, `--frames N`,
`--warmup N`, `--ticks N`, `--label NOME`, `--output CAMINHO`, `--root DIR`.

### O que é medido

- **Poses de câmera determinísticas.** Sem `poses`, a câmera da cena é a pose 0
  e as demais orbitam o alvo dela na mesma distância e altura, em passos
  iguais de ângulo.
- **Duas ou mais resoluções por pose.** A diferença entre elas separa, em cada
  passe, o custo que cresce com os pixels (inclinação em ms por megapixel) do
  custo fixo de geometria e compute.
- **GPU por passe.** Timestamps no início e no fim de cada passe de render e de
  compute do quadro: compactação de superfícies, oclusão hierárquica e de
  instâncias, regiões, sombras (estática, dinâmica ou completa), cena,
  obscurecimento de tela, acabamento das bordas atmosféricas, transparência e
  sua composição, guias, contorno de seleção e resolução HDR. Como a GPU pode
  começar um passe antes de o anterior terminar (no Apple todas as marcas de
  início caem perto do começo do quadro), cada passe é contado a partir do
  maior entre o seu início e o fim do passe anterior; assim a soma dos passes
  é o tempo de GPU do quadro.
- **Partes da cena.** O passe `scene` é medido inteiro. Uma segunda rodada o
  divide em um passe por parte (`scene_boxes`, `scene_earthwork`,
  `scene_instances`, `scene_surface_fields`, `scene_plant_images`,
  `scene_collective_lod`, `scene_atmosphere`, `scene_impostors`, `scene_guides`)
  só para obter a fração de cada uma. A partir da separação das imagens de
  plantas, o custo delas sai de `scene_instances` e fica em `scene_plant_images`.
  O tempo de cada parte é essa fração aplicada ao tempo do passe
  inteiro, porque dividir o passe tem custo próprio em GPUs de tiles.
- **Contadores por passe.** Tipo (`raster`, `depth_only`, `fullscreen`,
  `compute`), pixels do alvo, bytes por pixel dos anexos de cor e
  profundidade, bytes amostrados por pixel nos passes de tela cheia,
  triângulos, instâncias e draws selecionados pela CPU, e itens de trabalho
  nos computes. A GPU ainda pode descartar parte desses triângulos.
- **CPU.** Montagem do quadro, preparo e encode do render (até a submissão) e
  cada fase do tick da simulação (`setup`, `influence_programs`, `actors`,
  `rigid_bodies`, `mechanics`, `granular_scene`, `granular_solver`,
  `after_step`, `earthwork`, `extensions`). A simulação roda numa cópia do
  mundo restaurada de um checkpoint em memória: o mundo aberto não avança.
- **Máquina.** Adaptador e backend do wgpu, chip, núcleos de CPU (performance e
  eficiência), núcleos de GPU e memória (`sysctl` e `system_profiler` no macOS;
  `/proc` e `nvidia-smi` no Linux), e as variáveis `IGNIS_*` que mudam o render.

Os quadros são desenhados fora da tela, sem leitura de volta nem apresentação.
O mundo fica parado durante a medição de GPU, para que todas as rodadas
desenhem o mesmo quadro.

### Relatório

O relatório é um JSON versionado (`"format": "ignis-benchmark"`,
`"version": 1`), gravado por padrão em
`artifacts/benchmarks/<cena>-<máquina>-<data>.json`. Ele traz:

- `measurements`: cada pose × resolução, com mediana, p95, mínimo e máximo de
  cada passe, a soma da GPU, o tempo de parede do quadro, o tempo de CPU e os
  contadores;
- `summary.resolutions`: por resolução, a média entre as poses da mediana de
  cada passe e o pior p95;
- `summary.fits`: por passe, `fixed_ms` e `ms_per_megapixel` ajustados por
  mínimos quadrados sobre as resoluções;
- `simulation`: mediana e p95 do tick e de cada fase;
- `host`, `renderer`, `scene`, `settings`, `environment` e `notes`.

## Previsão em outras máquinas

O comando `predict_performance` lê um relatório de benchmark e prevê o quadro
em máquinas da base de hardware:

```json
{"op": "predict_performance",
 "report": "artifacts/benchmarks/house-e02-apple-m4-pro-20c-2026-12-14.json",
 "targets": ["ps5", "xbox-series-x", "pc-rtx-4090"],
 "resolution": [2560, 1440], "target_fps": 60}
```

```bash
./target/release/ignis predict --report artifacts/benchmarks/<relatório>.json \
  --targets ps5,xbox-series-x,xbox-series-s,steam-deck,pc-rtx-4090 --resolution 1920x1080
```

Sem `targets`, todas as máquinas da base são previstas. A máquina que mediu é
reconhecida pelo nome da GPU e pelo número de núcleos (ou indicada em `host`).
O editor tem a janela **Desempenho…** na barra de menus: ela mede a cena aberta
e mostra a tabela de previsão, usando os mesmos comandos.

Para cada máquina a resposta traz: tempo de GPU por passe com o componente
gargalo e a decomposição, total de GPU e de CPU com faixa de incerteza, FPS
estimado e sua faixa, se o quadro é limitado por GPU ou CPU, o passe mais caro
e a folga contra 16,6 ms e 33,3 ms. `output` salva a previsão em JSON
(`"format": "ignis-performance-prediction"`, `"version": 1`).

### Base de hardware

`src/performance/hardware.json` (`"format": "ignis-hardware"`, `"version": 1`) tem
perfis de GPU (TFLOPS FP32, banda de memória, taxa de preenchimento, taxa de
textura, taxa de triângulos, unidades, clock, se é TBDR), perfis de CPU
(núcleos, clock, desempenho single-thread na escala do Geekbench 6) e
máquinas que combinam uma GPU e uma CPU: PS5, Xbox Series X e S, Steam Deck,
PCs com RTX 4090, 4080, 4070, 4060 Ti, 3070 e 3060 e RX 7900 XTX e 6700 XT, e
Macs M1 a M4 (base, Pro e Max). Cada entrada cita as fontes; `estimated` lista
os campos derivados ou assumidos em vez de publicados (taxa de triângulos,
eficiência de ALU, as taxas dos Macs calculadas por núcleo × clock, o
single-thread das CPUs de console escalado de uma CPU de desktop parecida).
Um projeto pode ter a própria cópia em `assets/perf/hardware.json`; sem ela,
vale a cópia embutida na engine.

### Método

A previsão é feita por passe, não por TFLOPS total.

1. **Tempo do host na resolução-alvo.** Para cada passe, o ajuste do benchmark
   dá `fixo + inclinação × megapixels`. O passe de cena é trocado pelas suas
   partes.
2. **Decomposição em gargalos.** A parte que cresce com os pixels é dividida em
   preenchimento (pixels ÷ taxa de preenchimento), textura (texels ÷ taxa de
   textura) e, nos passes de tela cheia, leitura de memória (bytes amostrados ÷
   banda); o que sobra é ALU de sombreamento. A parte fixa é dividida em
   geometria (triângulos ÷ taxa de triângulos) e o resto é ALU (vértices e
   compute). Cada componente é o tempo mínimo que o pico do host exige,
   limitado ao tempo medido.
3. **Escala por componente.** Cada componente é multiplicado pela razão
   host/alvo do recurso dele: ALU por TFLOPS × eficiência de ALU, preenchimento,
   textura, geometria e banda pelas respectivas taxas.
4. **TBDR contra modo imediato.** Nos Macs os anexos de cor e profundidade
   vivem na memória de tile e não custam banda. Numa GPU imediata (consoles,
   PC) o alvo soma o tráfego de render target: cor escrita e profundidade lida
   e escrita por fragmento, com sobreposição de 1,5, sobre 70% da banda de pico.
5. **CPU.** Encode do render, montagem do quadro e as fases da simulação (a 60
   ticks por segundo, então 2 ticks por quadro numa meta de 30 FPS) escalam
   pela razão de desempenho single-thread, com 30% de cada etapa repartido
   entre os núcleos que o jogo pode usar (7 nos consoles). As CPUs Zen 2 dos
   consoles, a 3,5–3,8 GHz, rendem pouco mais da metade de um núcleo M4 por
   thread.
6. **Faixa.** ±30% sem calibração, ±15% com. FPS = 1000 ÷ max(GPU, CPU).

Os componentes são somados, como se não se sobrepusessem; isso tende a
superestimar o tempo nas GPUs que escondem a latência de memória atrás de ALU.

### Calibração

Quando houver um relatório real medido em outra máquina (mesma cena e mesmas
opções), `calibrate_performance` compara a previsão para aquela máquina, na
maior resolução medida, com o tempo medido e guarda fatores de correção de GPU
e de CPU (este só quando os dois relatórios vêm de builds otimizados) em
`calibrations` da base de hardware do projeto:

```json
{"op": "calibrate_performance", "calibration": {
  "report": "artifacts/benchmarks/<cena>-apple-m4-pro-20c-<data>.json",
  "measured": "artifacts/benchmarks/<cena>-nvidia-geforce-rtx-4090-<data>.json"}}
```

```bash
./target/release/ignis calibrate --report <relatório do Mac> --measured <relatório da outra máquina>
```

`inspect_hardware` devolve a base inteira, com as calibrações.

### Limitações

- Taxas de pico não são desempenho real: caches, compressão de cor e
  profundidade, ocupação, drivers e compiladores de shader mudam o resultado.
  A eficiência de ALU de Ampere, Ada e RDNA 3 (que dobram FP32 só em parte das
  instruções) é uma suposição.
- A taxa de triângulos e as taxas dos Macs são estimativas.
- Contadores vêm da seleção feita pela CPU; descartes na GPU (oclusão,
  culling) não aparecem neles.
- Recursos que dependem de variáveis `IGNIS_*` só entram se estiverem ligados
  no benchmark (o relatório as registra).
- Memória de vídeo, streaming, áudio, rede e o custo do sistema operacional do
  console não entram.
- Os consoles e as GPUs de PC usam APIs (GNM/AGC, D3D12, Vulkan) diferentes do
  Metal do host; a previsão assume o mesmo trabalho em todas.

## Validação numa GPU de PC na nuvem

`scripts/cloud_benchmark.sh` prepara uma máquina Linux com GPU NVIDIA alugada
(RunPod, Vast.ai, Lambda e parecidas) e roda o mesmo benchmark sem janela: o
renderer usa Vulkan sem superfície, desenhando em alvos fora da tela. O script
instala as dependências (`build-essential`, `libvulkan1`, `vulkan-tools`),
registra o ICD Vulkan da NVIDIA quando o contêiner não o traz, confere com
`vulkaninfo` que a GPU aparece, instala o Rust, clona a Ignis (ou usa o
checkout atual), compila em release sem áudio de dispositivo e roda
`ignis benchmark` com as mesmas opções padrão do Mac. Ele recusa o resultado
se o adaptador for o `llvmpipe` (Vulkan por software).

```bash
bash scripts/cloud_benchmark.sh --scene examples/house-e02.scene.json
```

Em contêineres, a GPU só expõe Vulkan com `NVIDIA_DRIVER_CAPABILITIES=all`
(no RunPod, uma variável de ambiente do pod). Uma RTX 3070 ou 4060 Ti fica
perto de um console atual; uma RTX 4090 mostra o teto do PC.

Depois, traga o relatório de volta e compare com a previsão salva:

```bash
scp <usuário>@<máquina>:<relatório> docs/perf/baselines/
./target/release/ignis calibrate \
  --report docs/perf/baselines/house-e02-apple-m4-pro-20c-2026-12-14.json \
  --measured docs/perf/baselines/<relatório da nuvem>.json
```

### Linhas de base

`docs/perf/baselines/` guarda os relatórios medidos no Mac M4 Pro (20
núcleos de GPU, build release) e as previsões feitas a partir deles para RTX
4090, RTX 3070, RTX 4060 Ti, PS5 e Xbox Series X em 1080p e 1440p, para
comparar com a primeira medição real:

- `house-e02`: casa com muitas instâncias e caixas, limitada pela GPU
  (sombreamento de pixels).
- `world-boss-raid`: 600 jogadores e um chefe, limitada pela CPU (a fase
  `actors` da simulação).
