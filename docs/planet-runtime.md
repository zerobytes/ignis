# Runtime planetário — integração EAF-199 em andamento

O runtime opt-in já percorre fisicamente a esfera e transporta o referencial do
jogador enquanto instala/retira terreno nativo. A demo antiga `earth-walk` é um
bake fixo; o passeio planetário usa `scripts/open_planet_walk.py` e
`artifacts/planet-runtime/`. Não confundir os dois modos.

## Executar e controlar

```sh
cargo build --locked --release --bin ignis
python3 scripts/open_planet_walk.py --seed 731199
```

`--prepare-only` prepara e verifica pelo MCP sem janela. `--skip-prepare` abre
os arquivos já preparados. Uma janela existente com o mesmo contexto é
reutilizada; contexto diferente recusa duplicação. Um executável corrente em
`target/release/ignis`, acessado pelo symlink de Ignis Play, sem cópias históricas.

A montagem tem diâmetro terrestre real **12.742.000 m**, agora com a receita de
[cadeias e vale](planet-mountain-chains.md) de31operações (a montagem inicial
abaixo usava23), WASD/mouse, Shift600 m/s, Tab primeira/terceira pessoa, P pausa
e R reinicia **preservando o modo planetário**. O personagem pode perder apoio
ao sair de uma crista em alta velocidade; gravidade/colisões continuam físicas.
A curvatura não é exagerada para ficar visível à altura dos olhos.

MCP e CLI usam a mesma implementação:

- `LoadPlanetRuntime {path}` lê configuração relativa ao projeto.
- `SetPlanetRuntime {config}` instala candidato validado; `config:null` desativa
  explicitamente e reinicia a cena autoral.
- `InspectPlanetRuntime` informa pose/global Position1, terreno residente,
  nascimentos/retiradas, distância física acumulada e estado do controlador.
- `--continuous --planet-runtime CONFIG --first-person player` abre sem agente.

Ativação requer paused/tick0/continuous/offline e um Player box/KCC pequeno,
sem outros atores/componentes de gameplay. É uma restrição explícita deste
adapter inicial, **não limite de diâmetro ou de área mundial**. Configuração
inclui documento planetário, ator, spawn radial do centro do corpo, nível,
subdivisões, raio físico, cor/material e compilação atmosférica.

## Física, origem e continuidade

O KCC existente continua sendo a autoridade do movimento. Após cada passo,
seu deslocamento real é convertido em pose radial f64. Referencial tangente,
velocidade, observações do controlador, orientação da câmera e luz são
transportados; o corpo volta à pequena origem residente sem renascer nem
trocar identidade. Gravidade segue o raio, com magnitude g*(R/(R+h))².
O centro global Position1 conserva células inteiras enormes e nunca vira f32.

Cada tile conserva geometria e anchor canônicos imutáveis. Instâncias/corpos
mudam de transform; samplers não reiniciam na borda. Normais vêm do gradiente
do mesmo campo esférico, inclusive entre faces; seu Arc identifica um derivado
separado no cache GPU. Coordenadas de material e direção global da luz também
conservam seus domínios. A grade diagnóstica XZ é suprimida apenas neste modo.

Colisão usa a triangulação completa da fonte, sem ATM/LOD gráfico. Contatos
genéricos f32 travaram o primeiro ensaio terrestre aos22,6 km: o motor
planetário passou a usar SAT contínuo f64 triângulo/cuboide com13eixos e BVH
existente. A margem projetada é conservadora, não uma pele euclidiana arredondada
exata. Testes incluem piso grande, afastamento, parede fina e extensão finita;
esse dispatcher é opt-in planetário e não substitui os contatos do mundo legado.

## Residência e cobertura real

Recursos candidatos (malha, derivação atmosférica e SharedShape quando físico)
ficam prontos antes da troca dos conjuntos. Física e visual têm raios distintos.
Refresh ocorre após64 m de deslocamento3D; recursos sobreviventes conservam
geometria GPU. Saídos são retirados também do catálogo, não só das instâncias.
Há orçamentos de4096tiles e2M vértices fonte por residência; pedido excessivo
falha inteiro, preserva cobertura anterior e pausa a execução. Não enumera nem
materializa a superfície completa do planeta.

ATM simplifica aparência, mas não autoriza sozinho apagar terreno. Este primeiro
adapter exige atmosfera positiva, fundo igual ao ar, terreno difuso opaco e
ausência de layers/edge_softness ativo/shadows/IBL/F0/metallic/transmission.
O perfil opcional [horizonte finito](planet-finite-horizon.md) oferece outro
contrato para a visão local: distância final explícita, cobertura completa até
ela e silhueta ainda contrastada no limite. O caminho atmosférico original
descrito abaixo continua sendo o padrão quando esse perfil está ausente.

Combina bound real de material×iluminação com erro de omissão ≤2*C*exp(−density*d),
C arredondado para cima e10% do orçamento color_error. A receita usa density0,0008
e color_error0,002: raio visual aproximadamente11,5 km, mais512 m de prefetch
para deslocamento, passo seguinte e câmera relativa de até125 m.
PlayerView é obrigatório; câmera livre/editor não recebem cobertura presumida.

O corte deve caber na projeção existente (far30 km); clima sem certificado ou
cobertura maior é recusado, **não silenciosamente truncado ou alterado**.
Ar limpo, iluminação mais geral e visão orbital precisam de uma representação
distante adicional. Depth32/empates e ATM impedem inferir um certificado RGB8
universal só pela fórmula linear; os oráculos nativos abaixo são evidência
amostral, não promessa para todo conteúdo, resolução ou GPU.

## Provas integradas

`tests/planet_runtime.rs`, release explícito incluindo o ensaio ignorado:

- Esfera2 km:6289,87 m pelo KCC/11583ticks; retorno0,64 m, quatro faces e
  dois polos, identidade preservada e reset continua planetário.
- **Terra12.742 km**:2.401.944 passos físicos, **40.030.192,91 m percorridos**,
  retorno **14,13 m** da origem (um passo tem16,67 m a1000m/s), quatro faces
  e ambos os polos, grounded e mesmo indivíduo. Centro com células
  ±9007199254740993, sem relógio acelerado, teleporte de rota ou GPU nesse ensaio.
- Ativação inválida atômica e persistências incompletas recusadas.

Não usar apenas soma de ângulos para declarar uma volta: o teste exige progresso
meridiano desembrulhado, retorno global, faces/polos e identidade, a partir dos
resultados reais do KCC. Consultas geométricas continuam sendo prova separada.

Os testes internos verificam normais compartilhadas entre todas as costuras
residentes e invalidação GPU por mudança visível de um derivado, com apenas um
payload enviado e igualdade RGB8 com upload frio. `render_residency` compara
catálogos mutáveis com oráculo frio; ver [incremental-residency.md](incremental-residency.md).

Oráculo de cobertura GPU: seis poses nativas (polo, borda de face e troca de
residência), FOV45/60/90, três formatos de viewport. Frustum/oclusão ON×OFF
preservam RGB8 exato; residência normal/ATM contra raio1,5× e fonte completa
difere no máximo1nível RGB8. Sem atmosfera as mesmas vistas expõem11402pixels
da faixa distante omitida, evitando um teste vazio. É evidência desses casos
difusos, não certificado universal de todos os materiais ou profundidades.

Preparação MCP inicial no build **e071400322a33c01** (histórico), seed731199: dois percursos
no relevo atingiram14.901,49 m e14.560,47 m da origem, grounded, com372/378tiles
criados e150/155retirados; conjuntos finais222/223visuais e2físicos. Capturas
primeira/terceira pessoa inspecionadas, sem borda quadrada aparente nesses casos.
Inicial:216tiles/1.769.472triângulos fonte; frustum reteve61tiles e499.712triângulos,
40instâncias receberam material atmosférico econômico (erro declarado0,001528).
Geometria selecionada27,43MiB, **não RAM/VRAM total**. Oclusão está habilitada,
mas a política existente dispensa o passe abaixo de1M triângulos candidatos;
não foi forçada só para mostrar um contador ativo. IGL/ICB permanecem OFF.

44testes release focados (40em7alvos de integração e4unitários contato/normais/
GPU), Clippy selecionado com-Dwarnings, fmt, Python AST e diff aprovados.
Relatórios/capturas correntes em `artifacts/planet-runtime/`; `verification.json`
inclui build, percursos e adapters gráficos de cada captura.

Demo inicial aberta em PLAY/primeira pessoa, **PID93648/PPID1**, binário via
symlink Ignis Play; AX e screenshot da janela conferidos, processo sobreviveu
à saída do cliente MCP. `artifacts/earth-walk/launch.json` guarda o contexto da
única janela corrente, incluindo a nova configuração planetária. Essa janela
foi substituída pela receita de cadeias/PID10923; contexto e evidência atuais
em [planet-mountain-chains.md](planet-mountain-chains.md). Preservar a
janela humana em builds seguintes até coordenar a substituição. Aceite humano
do passeio e perfil de desempenho durante streaming continuam separados.

## Contratos ainda não migrados

Runtime é de sessão, separado da autoria Scene. Cena109/replay119/conteúdo7,
protocolo5/checkpoint3/PSV1 permanecem com seus contratos atuais. Checkpoint/save
portátil, SaveScene e multiplayer são **recusados** enquanto o modo está ativo,
para não perder estado primário silenciosamente. Fonte `.ignis-planet` e
configuração são reproduzíveis, mas não são save de uma partida planetária.
NPCs, habilidades, mundo multiator, navegação global e persistência/undo deste
runtime ainda precisam migrar. EAF-199 permanece In Progress, com aceite humano
da nova demonstração separado das provas automatizadas.

## Checklist estático de performance do runtime

- Caminho quente tipado Rust: sem JSON, arquivo, agente, socket ou worker novo
  por frame; matriz pequena por tile residente, sem regenerar vértices a cada
  origem. Transporte e SAT usam valores na pilha.
- Sampler/gradientes/cook/ATM só na entrada fria de tiles; SharedShape e fontes
  imutáveis compartilhadas por Arc. Memória acompanha a janela residente.
- Cache GPU conserva sobreviventes e layouts nativos24/48/64B; frustum,
  oclusão e ATM existentes participam. IGL1/ICB1 experimentais continuam OFF.
- Mudança de catálogo ainda recompõe streams CPU. Preparação/uploads são
  síncronos e podem causar pausas; não se promete streaming assíncrono, ausência
  de hitch, orçamento global de VRAM ou FPS sem medição.
- Não se muda near/far isoladamente, não se elimina geometria física por LOD e
  não se acumula histórico de tiles/builds.

## Primeiro contrato integrado: residência e referenciais

`planet/residency.rs` fornece endereços estáveis `Tile { face, level, xy }` nas
seis faces da mesma esfera cúbica usada pelo compilador. O endereço independe
da origem residente. Cache deve combinar esse endereço com identidade/revisão
ou digest da fonte e parâmetros do bake; um nome de tile sozinho não identifica
seu conteúdo.

`QueryPlanet.plan_residence { document, request }` recebe pose, nível e raios
físico/visual em metros. Seleciona regiões nas seis faces, incluindo arestas e
cantos, sem singularidade de longitude/polo. São conjuntos separados, com o
físico contido no visual. A resposta declara `resources_installed:false`.
O raio visual é pedido do chamador, **não certificado atmosférico automático**.
Não retirar cobertura só porque um pedido passou nesse planejador.

A busca desce uma árvore de cones conservadores: cada retângulo normalizado da
face está contido no cone de seus quatro cantos. Pontos dentro de uma esfera
de raio `d` ao redor do observador radial `r` estão contidos no cone de abertura
`asin(d/r)` quando d<r; quando d>=r conservamos todas as direções. Isso independe
da altura do relevo. O orçamento de 4.096 tiles rejeita o pedido inteiro; não
entrega um subconjunto com buracos. É um orçamento de uma operação de residência,
não limite de extensão do planeta.

`Anchor` faz projeção/inversa e transporte rígido f64 entre referenciais
tangentes. Sagita e altura usam expressões estáveis; o centro global nunca entra
em f32. O tile conserva geometria local imutável e seu anchor canônico. Mudança
de origem deve alterar transforms de instâncias/corpos, sem reamostrar/rebakear
os vértices ou invalidar derivados gráficos pela mera mudança do observador.

Três testes agregados cobrem todas as faces, arestas/cantos/polos, subconjuntos
físicos/visuais, determinismo, rejeição de pedidos inválidos/excessivos e
transporte de ponto/velocidade/altura submétrica numa volta de 512 referenciais.
A última é **prova matemática de frames**, não caminhada física.

Checklist estático: busca hierárquica limitada, sem enumerar a área do planeta;
endereços inteiros e conjuntos ordenados determinísticos; cálculo tipado sem
JSON, GPU, I/O, worker ou lock; projeção/transporte sem alocação. Listas de
residência alocam somente em uma consulta explícita. Fonte/Scene/replay/PSV1 e
física corrente não foram alterados por esse primeiro contrato.

## Coordenação com nanites

Consulta autorizada em 03/11 ao chat `nanites`. A fonte já passa pelo caminho
nativo de Asset/Instance; frustum, buffers estáticos residentes, streams por
canais, oclusão e resumos atmosféricos são capacidades distintas de residência.
Handoff detalhado recebido; não importar pesquisa experimental como otimização
validada automaticamente. O primeiro adapter de caches está documentado em
[incremental-residency.md](incremental-residency.md).

Dois riscos identificados no início e tratados pela integração acima:

- `meshes::Frame` e `render_instances::Gpu` tinham invalidação por geração/conjunto
  global. Entrar/sair um tile pode limpar geometria GPU de tiles sobreviventes.
  Foi necessário desacoplar identidade de geometria, placement e origem, e limitar
  retenção/eviction. Manter Arcs imutáveis é necessário e não suficiente.
- Near 0,05 m/far 30 km são recompostos também pelo shader de oclusão. Mudar só
  FAR em `picking` pode produzir falsa oclusão. O primeiro recorte não deve
  alterar esses coeficientes isoladamente. View e consumidores também usam Y
  como up; referencial transportado precisa ser coerente em todos eles.

As reservas são systems para fonte/residência/física, e renderer/distant/shaders
sob coordenação com nanites. Mundo aprovado e cena botânica não são substituídos
pela montagem planetária. O primeiro contrato puro acima está no commit4bd2003;
a integração GPU incremental inicial está em74e3775.

## Barco a motor no lago

Em execução planetária local com câmera do jogador e hidrografia, **B**
embarca o jogador e reposiciona o barco em águas abertas. O mapa procura o
centro do maior quadrado com pelo menos 10 m de lado, profundidade mínima de
1,5 m nas amostras e sem vazão fluvial. O critério favorece espaço para
manobrar. Ele não classifica os lagos por área total.

| Controle | Ação |
| --- | --- |
| W | Acelerar |
| Shift + W | Potência máxima |
| A / D | Virar a bombordo / estibordo |
| S | Frear e depois engatar a ré |
| Soltar W e S | Reduzir a potência e seguir por inércia |
| Mouse, roda e Tab | Olhar, ajustar zoom e alternar a câmera |
| L | Alternar as ondas grandes no lago atual |
| Espaço | Retirar o barco e iniciar o voo de inspeção |

A API da sessão e o MCP aceitam a operação abaixo. Um objeto vazio seleciona
os valores padrão. A potência aceita 5 a 180 kW, a massa com carga aceita
400 a 1200 kg e o rumo inicial é medido em graus a partir de −Z, positivo
para +X no referencial local.

```json
{"op":"set_planet_boat","config":{"power_kw":85,"mass_kg":720,"heading_degrees":35}}
```

Use `set_player_view_input` com `x` para o leme e `z` para a potência
(−1 avança, +1 dá ré). O leme permanece relativo ao casco ao girar a câmera.
`inspect_planet_runtime` inclui `boat` com velocidade sobre o terreno, rumo,
acelerador, balanço, inclinação longitudinal, contato com o fundo e número de
amostras da esteira. `config: null` remove o barco no ponto atual e devolve
o jogador à física de caminhada, que pode levá-lo ao fundo. Use Espaço para
sair sobre água profunda. O barco só existe na sessão.

A resistência e a propulsão dependem da imersão. Se a popa sair da água,
o motor perde tração até voltar a mergulhar. Sondagens no perímetro e na
quilha interrompem o avanço contra o fundo ou obstáculos nas superfícies
residentes. A colisão é aproximada e pode deixar passar um objeto estreito
entre sondagens. A câmera e o jogador acompanham o convés.

## Ondas e flutuação em uma bacia

**L** ativa a ondulação no lago sob o jogador. Pressione novamente para
desligar. Isso funciona independentemente de haver um barco. A configuração
é local à sessão e se aplica a uma única bacia conectada. Os valores padrão
são uma condição de teste para marola forte. A direção indica para onde as
ondas viajam em graus no referencial local da ativação, com zero em −Z.

```json
{"op":"set_lake_waves","config":{"significant_height_m":1.45,"peak_wavelength_m":16,"travel_degrees":190}}
{"op":"sample_planet_water","local_xz_m":[2,0]}
{"op":"set_lake_waves","config":null}
```

A altura significativa define a escala estatística de oito componentes de
períodos, amplitudes e direções diferentes. As cristas individuais variam.
A velocidade de fase depende da gravidade e do comprimento de onda. As
cristas avançam e recuam na margem rasa. A configuração não estima a altura com
base no vento ou no tamanho da bacia. A física e a malha usam as mesmas
fases e uma leve assimetria entre crista e vale. A superfície visível ainda
inclui o detalhe de vento, chuva e turbulência.

`sample_planet_water` consulta a posição em metros no sistema local do
jogador e retorna nível relativo à origem, profundidade, gradiente e
velocidade da água, ou `null` em terra. A flutuação usa a altura local e
a velocidade de entrada na água em pontos distribuídos pelo corpo.
`Surface::support_n` calcula a força vertical por coluna com base no volume
imerso, gravidade, massa suportada e amortecimento. Corpos rígidos dinâmicos
recebem impulsos nos pontos de apoio. O modo planetário de passeio continua
limitado a um jogador, sem composição livre de atores. O casco integra
altura, arfagem e balanço com inércia e limites de rotação. Não simula
capotagem, alagamento ou quebra estrutural. A leitura `boat` inclui
`wet_stations`, `vertical_m_s`, `support_g` e `slam_count`.

A pressão lateral, a proa e o retorno do casco à água excitam o mesmo
campo de ondas de contato descrito em [Weather](weather.md). O campo do
casco usa 241 × 241 amostras espaçadas em 40 cm e duas etapas a cada tick.
A janela acompanha o barco em células inteiras e absorve as ondas perto
do limite de 48 m. As alturas alimentam a malha e o empuxo. O estado da
esteira se perde ao retirar ou reposicionar o barco. A espuma de popa
acompanha o caminho por até 2,5 segundos ou 32 m e pode sumir enquanto
as ondas ainda se propagam. A vazão média e o volume da bacia permanecem
inalterados.

### Avanço e recuo na margem

O nível médio do lago serve de referência. Os vértices da praia guardam
a diferença entre esse nível e a cota do terreno, inclusive acima da linha
de água. A malha reserva uma faixa dentro da área de influência da bacia.
As ondas atrasam e ficam mais assimétricas ao chegar ao raso. A crista pode
cobrir um trecho normalmente seco e o vale pode expor parte do leito.
A altura do terreno e o alcance da interpolação da bacia limitam o avanço.
A esteira do casco também pode alcançar a borda, mesmo com **L** desligado.

`sample_planet_water` usa a profundidade instantânea e devolve `null` no
recuo se o ponto ficar seco. `perennial_water` continua descrevendo a
hidrografia média. A flutuação consulta a superfície móvel, enquanto a
sondagem de segurança do barco ainda usa a profundidade de repouso.

Com o sistema de superfícies ativo, cada passagem molha solo, vegetação
baixa e pedra. A película residual seca conforme o material e o clima. A
iluminação do fundo e a imersão da grama usam a profundidade variável na
janela local. Em `inspect_surface_wetness`, `runup_cells` conta as células
normalmente secas com mais de 1 mm de água na última atualização. O campo
`runup_elevation_m` indica a maior cota dessas células acima do nível médio,
em metros. Ambos cobrem a janela de 24 × 24 m próxima ao jogador, com
amostragem a cada 0,1 s. Fora dela a onda continua percorrendo o lago.

### Contato das ondas com o relevo

Perto do jogador, a Ignis amostra o chão das superfícies residentes em
uma grade de 64 × 64 colunas de 50 cm. A grade acompanha o jogador em
passos de 2 m e mantém a água e o fluxo das células em comum. A cada
passo de física, o simulador de águas rasas do Earthwork calcula as
trocas entre vizinhas. A seção molhada começa na cota mais alta entre
os dois fundos. Quando a água não alcança essa cota, o fluxo se interrompe
mesmo que houvesse movimento no passo anterior. O desnível e a inércia
permitem que a água suba, se acumule, desvie e volte pela encosta.

O espectro do lago e a esteira alimentam o lado submerso da grade.
A faixa de espraiamento recebe água pelas faces das colunas. A superfície
visível, a flutuação e a umidade consultam o mesmo campo de alturas.
`inspect_planet_runtime.shore_flow` mostra o custo do passo em microssegundos,
a velocidade horizontal máxima, o número de células em movimento e as
taxas extremas de subida e descida na faixa normalmente seca.

A interação detalhada é local. A partir de aproximadamente 10 m por
eixo, uma transição gradual recupera a ondulação analítica até a borda da
grade. O fundo de cálculo é limitado a 4 m de profundidade. A alimentação
pelo lago é prescrita, sem balanço global de volume entre bacia e chuva.
Obstáculos menores que a amostragem podem passar despercebidos. Não há
erosão nem persistência de poças de espraiamento fora da grade.
