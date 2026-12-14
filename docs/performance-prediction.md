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
  `scene_instances`, `scene_surface_fields`, `scene_collective_lod`,
  `scene_atmosphere`, `scene_impostors`, `scene_guides`) só para obter a fração
  de cada uma; o tempo de cada parte é essa fração aplicada ao tempo do passe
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
