# Escala do multiplayer: 600 jogadores num host

Análise e andamento (veja [Andamento](#andamento)). O alvo é um host autoritativo com cerca de 600 jogadores conectados,
todos lutando contra um chefe mundial que invoca mini chefes, além de centenas de NPCs. Este
documento descreve como o multiplayer funciona hoje (protocolo 9), onde ele quebra nessa escala e
uma fila de trabalho com estimativas.

## Como funciona hoje

- **Autoridade:** o host roda a simulação inteira a 60 Hz. Os clientes mandam entrada e
  operações, como pressionar e soltar slots de habilidade, e recebem o mundo replicado. A
  simulação é determinística, mas o multiplayer não depende disso: o cliente só desenha o que
  recebe.
- **Quadros:** a cada 6 ticks (10 Hz), `network/host.rs` captura um `replica::Frame` do mundo
  inteiro (atores, corpos, projéteis, deixas). O mesmo quadro vai para todos os clientes, por um
  canal `watch`.
- **Codificação:** em `network/replica.rs`, cada ator é um id, bandeiras por eixo e posições em
  milímetros como varint de delta. O delta é feito contra o último quadro que o cliente confirmou
  (`ack`). Pacotes iguais, com o mesmo quadro e a mesma base, são reaproveitados entre clientes
  (`wire::Hub::packet`).
- **Transporte:** QUIC (quinn). Deltas vão como datagramas fragmentados em pedaços de 1000 bytes.
  Um quadro completo vai como blob confiável, no máximo um por segundo por cliente. Um delta acima
  de 32 KiB vira quadro completo.
- **Dono:** cada cliente recebe o próprio `OwnerView` (programas, HUD e locomoção) nos ticks de
  quadro.
- **Predição:** o jogador local é desenhado à frente do snapshot, extrapolado pela entrada segurada
  (até 0,2 s). Não há reconciliação nem colisão.
- **Limites atuais:**
  - `MAX_PLAYERS` = 1000 sessões;
  - `MAX_ACTORS` = 4096 desde o marco de escala de entidades;
  - quadro de até 1 MiB;
  - 256 deixas por quadro.

## Onde quebra com 600 jogadores

Conta para um ator em movimento no delta: cerca de 2 bytes de id, 1 de bandeiras e 2 a 3 por eixo
que mudou, ou seja, perto de 9 bytes.

1. **Sem gerenciamento de interesse,** todo cliente recebe todos os atores. Com 600 jogadores e
   cerca de 700 NPCs, invocações e chefes, são 1300 atores mudando a cada quadro:
   - cerca de 12 KB por quadro, ou 120 KB/s (1 Mbit/s) por cliente a 10 Hz;
   - no host, 600 × 120 KB/s ≈ 72 MB/s (≈ 580 Mbit/s) de upload.

   Isso é caro, mas o pior é o próximo item.
2. **A regra "delta acima de 32 KiB vira quadro completo"** é um defeito nessa escala. Em combate,
   com corpos, projéteis e deixas, o delta passa de 32 KiB. O quadro completo só sai uma vez por
   segundo por cliente, então o cliente cai para 1 Hz, e cada quadro completo pesa centenas de KB.
3. **Uma base por cliente:** cada cliente confirma um tick diferente, então o reaproveitamento de
   pacotes quase não acontece com perda e latência variadas. O host codifica até 600 deltas por
   quadro, todos na mesma thread do `Hub`, travada por `Mutex`.
4. **O `OwnerView` em JSON** vai inteiro a cada quadro, com HUD, programas e inventário. Somado
   por 600 donos, é muito texto.
5. **Deixas e projéteis são globais,** com 256 deixas por quadro para o mundo inteiro. Com 600
   jogadores usando habilidades, o teto estoura e o cliente perde efeitos que estavam perto dele.
6. **Custo do host por jogador fora da rede:**
   - O controlador de personagem já roda em paralelo, e a simulação mede 4,8 ms por tick com 600
     atores (marco anterior).
   - Os pedidos de habilidade passam por `queue_program` com até 1024 pedidos por tick
     (`MAX_PENDING`). Com 600 jogadores apertando ao mesmo tempo isso basta, mas não sobra muito.
   - Pacotes de influência são até 2048 por tick (`MAX_PACKETS_PER_TICK`).
7. **Predição sem reconciliação:** com o host a 10 Hz e latência real, o jogador sente
   escorregões quando a extrapolação erra, como ao bater numa parede ou sofrer um empurrão.

## Fila de trabalho

Estimativas em dias de trabalho, na ordem sugerida. Cada item é um PR com medição.

| # | Item | O que muda | Estimativa |
| --- | --- | --- | --- |
| 1 | **Relevância por cliente** | Cada cliente tem um conjunto de interesse: os atores num raio (por chunk, reaproveitando os chunks do nível de detalhe), o próprio grupo, os alvos e quem o atacou, e entidades marcadas como sempre relevantes (o chefe mundial). O quadro de cada cliente só leva esse conjunto, e atores que entram ou saem do conjunto viram `NEW` ou somem. | 4–6 |
| 2 | **Prioridade e orçamento de banda** | Cada ator relevante acumula prioridade por distância, velocidade e importância (chefe, alvo atual), e o cliente tem um orçamento de bytes por quadro (por exemplo 48 KB/s). Os mais prioritários entram no quadro, e os outros esperam o próximo, com a prioridade crescendo até entrarem. Isso troca o "delta grande vira quadro completo" por um quadro parcial. | 3–4 |
| 3 | **Codificação em paralelo e por base compartilhada** | Os deltas por cliente rodam no pool de threads da simulação (`parallel.rs`). Com a relevância por chunk, clientes no mesmo chunk e com a mesma base compartilham pacotes. Bases antigas são descartadas por idade, sem `Mutex` global. | 2–3 |
| 4 | **Quantização e compressão** | Posições relativas ao chunk, em centímetros, com 16 bits por eixo. Orientação em 8 bits. Vida só quando muda. Um compressor leve (LZ4) no quadro completo. | 2 |
| 5 | **Deixas e projéteis por interesse** | Deixas e projéteis só para quem está no raio, com teto por cliente e não global, e prioridade para quem participa do evento. | 1–2 |
| 6 | **`OwnerView` binário e por mudança** | HUD e programas do dono em formato binário, mandados só quando mudam, como já é feito para as posições. | 2 |
| 7 | **Predição com reconciliação** | O cliente guarda as entradas não confirmadas. Ao receber a posição autoritativa do dono, ele volta para ela e reaplica as entradas com o mesmo controlador de personagem, que roda no cliente contra a geometria estática. O resultado é suavizado quando a correção é pequena. | 5–7 |
| 8 | **Interpolação dos outros** | Os outros atores são desenhados um pouco no passado, com 100 ms de buffer, interpolando entre quadros. Isso esconde perda e a cadência de 10 Hz. | 1–2 |
| 9 | **Prova de carga** | Um cliente sem janela, que só manda entrada e confirma quadros, rodado em centenas de instâncias contra um host com a cena de chefe mundial. A prova mede a banda por cliente, o upload do host, a CPU do host por fase e a latência de entrada até o efeito. | 3–4 |
| 10 | **Partição do host (se preciso)** | Se um host só não aguentar, a simulação do chefe e da arena continua num host, e regiões vizinhas vão para outros, com entrega de jogadores entre hosts. Só vale a pena depois da medição do item 9. | aberto |

Total até a prova de carga: cerca de 23 a 32 dias.

## Andamento

### Itens 1 e 2: relevância por cliente e orçamento de banda (14 de dezembro de 2026)

Em `network/relevance.rs`. O host continua capturando um quadro do mundo a 10 Hz. Cada conexão
monta a própria visão dele:

- **Conjunto de interesse:**
  - o próprio ator do cliente;
  - os atores, projéteis e deixas num raio dele (`radius_meters`, 60 m por padrão);
  - as entidades da lista `always`, como o chefe mundial, a qualquer distância.

  Um ator que entra no raio chega como `NEW`, e um que sai é removido.
- **Orçamento:** `bytes_per_second` (48 KB/s por padrão) vira um teto por quadro. Os atores que
  mudaram acumulam prioridade a cada quadro:
  - peso `importância / (1 + distância / 10 m)`;
  - quem está em `always` pesa 4;
  - o próprio ator sempre entra.

  Os mais prioritários entram no quadro. Os outros ficam, na visão do cliente, com o estado que ele
  já tem, até entrarem. A remoção sempre entra. O quadro completo (primeira visão, ou base perdida)
  vai inteiro pelo canal confiável, uma vez por segundo, como antes.
- **Delta:** contra a última visão que o cliente confirmou, guardada por conexão (12 quadros).
  Datagrama perdido só faz esses atores irem de novo.
- **Formato:** a visão é um `replica::Frame` válido, então o protocolo (10 na época) não mudou.
- **Como ligar:**
  - `start_multiplayer_host` com `relevance: {radius_meters, bytes_per_second, always}`; sem o
    campo, todo cliente recebe o mundo inteiro, como antes;
  - `ignis --server` liga com os padrões;
  - `inspect_multiplayer_host` mostra a configuração, os bytes por conexão e as atualizações
    adiadas.
- **Medidor sem rede:** `ignis.replication_estimate` (MCP, `extension`) avança a cena quadro a
  quadro. Para cada jogador da cena, ele codifica o que um cliente receberia com o mundo inteiro e
  com a relevância.

Medidas em release, M-series de 14 núcleos:

| Cena | Medida | Mundo inteiro | Com relevância |
| --- | --- | --- | --- |
| `npc-stress-1300` (1 jogador, 1300 NPCs espalhados) | medidor, 60 quadros | 26,2 KB/s, quadro completo de 69 KB | 1,4 KB/s, 54 atores na visão |
| `npc-stress-1300` | cliente QUIC real | 26,1 KB/s, 1301 atores | 1,7 KB/s, 53 atores |
| `world-boss-raid` (600 jogadores juntos, `always: ["chefe"]`) | medidor, 600 clientes | 25,2 KB/s por cliente, 15,1 MB/s no host | 24,8 KB/s por cliente, 14,9 MB/s no host; 1206 atores na visão, 13 atualizações adiadas por quadro |
| `world-boss-raid` | 2 clientes QUIC reais | 25,6 KB/s por link | 25,2 KB/s por link |
| `world-boss-raid`, orçamento de 16 KB/s | 2 clientes QUIC reais | — | 13,4 KB/s por link; o orçamento segura, e os atores longe esperam a vez |

O que as medidas mostram:

- Com todos no mesmo raio, a relevância quase não corta. Quem segura a banda é o orçamento.
- A conta da seção anterior (120 KB/s) era pessimista: a maioria dos atores não muda os três eixos
  a cada quadro, e o mundo inteiro da raid fica em cerca de 25 KB/s.
- Com o raio, o upload do host já fica abaixo da meta de 40 MB/s.
- **Custo de CPU:** codificar 600 visões levava 125 ms por quadro numa thread só, acima dos 100 ms
  de um quadro a 10 Hz. O item 3 resolveu isso.

Ainda falta no conjunto de interesse:

- o próprio grupo, os alvos e quem atacou o cliente;
- o raio por chunk do nível de detalhe;
- o peso por velocidade.

### Item 3: codificação em paralelo (14 de dezembro de 2026)

Com a relevância ligada, as visões não são mais montadas nas tarefas de socket:

- **Codificador único:** a cada quadro, o host entrega ao codificador o quadro e, para cada link
  aberto, o tick confirmado e o ator do cliente. O codificador é uma thread com um pool rayon
  próprio (metade dos núcleos, de 1 a 8 threads), separado do pool da simulação.
- **Montagem:** ele monta todas as visões em paralelo e deixa o pacote de cada link no `Slot`
  dele. A tarefa de socket do link só envia.
- **Sem trava global:** o `Mutex` global do `Hub` sai do caminho. Cada link tem o próprio
  `Interest`, e só a thread do codificador mexe nele.
- **Atraso:** se o codificador ficar dois quadros atrás, ele descarta os velhos e codifica só o
  mais novo (`skipped_frames` no inspect).
- **Visão mais barata:**
  - o quadro e a base são percorridos juntos, em ordem de id;
  - a aparência é comparada por ponteiro;
  - o raio é testado com distância ao quadrado;
  - a prioridade só fica guardada para quem está esperando.

| Medida | Antes | Depois |
| --- | --- | --- |
| 600 visões da raid, medidor | 125 ms por quadro, 1 thread | 11,7 ms por quadro, 7 threads |
| 4 clientes QUIC reais na raid | — | 0,30 ms por quadro no codificador, nenhum quadro descartado |
| Bytes por cliente | 24,8 KB/s | 24,8 KB/s (iguais) |

Com 11,7 ms de 100 ms por quadro, o compartilhamento de pacotes por chunk e base, que a fila
previa, não é necessário agora. Ele fica para depois da prova de carga (item 9), se ela mostrar que
falta.

### Item 4: quantização e compressão (14 de dezembro de 2026)

Protocolo 11.

- **Posições em centímetros:**
  - atores, projéteis e deixas vão no fio em centímetros, em varint de delta como antes;
  - a captura arredonda as posições ao centímetro, então um ator que só treme abaixo de 1 cm não
    muda mais no quadro.
- **Quadro completo comprimido:** deflate no nível mais rápido (`flate2`, que a engine já usa),
  num stream do tipo 3. O cliente descomprime com teto de 1 MiB. Os deltas continuam crus, porque
  varints pequenos quase não comprimem.

| Medida (release) | Protocolo 10 | Protocolo 11 |
| --- | --- | --- |
| Raid, 600 clientes, medidor | 24,8 KB/s por cliente, 14,9 MB/s no host | 5,9 KB/s por cliente, 3,5 MB/s no host |
| Raid, quadro completo | 59,5 KB | 10,6 KB |
| Raid, 2 clientes QUIC reais | 25,0 KB/s por link | 6,6 KB/s por link |
| 1300 NPCs, mundo inteiro, medidor | 26,2 KB/s, quadro completo de 69 KB | 13,7 KB/s, quadro completo de 9,5 KB |
| 1300 NPCs, com relevância | 1,4 KB/s | 0,7 KB/s |

O que as medidas mostram:

- Na raid, boa parte do corte vem dos 600 jogadores parados, que tremiam abaixo de 1 cm a cada
  quadro.
- Com os NPCs andando (cena de 1300), o corte é de cerca de metade.
- Com isso, o orçamento de 48 KB/s não adia mais nada na raid.
- **Ainda não feito:**
  - orientação em 8 bits: o quadro ainda não leva orientação dos atores; as poses de avatar vão em
    `f32`;
  - posições relativas ao chunk em 16 bits: com deltas em varint, a posição absoluta só vai no
    nascimento.

### Item 5: deixas e projéteis por interesse (14 de dezembro de 2026)

- **Log da simulação:**
  - o registro de deixas passou de 256 para 2048;
  - o limite de 128 deixas tocando ao mesmo tempo agora só vale para as partículas que o host
    desenha (as mais novas) e não descarta mais deixas;
  - uma deixa conta como perdida se sai do registro ainda tocando.
- **Quadro do mundo:** guarda todas as deixas do registro, e projéteis até 4096. O teto de 256
  deixas passou a valer por visão de cliente. O quadro sem relevância manda as 256 mais novas.
- **Visão do cliente:**
  - só as deixas e os projéteis no raio entram;
  - acima do teto ou do orçamento, ficam os mais perto do cliente: as deixas dele e da luta em que
    ele está;
  - não há um id de participante na deixa replicada, então a prioridade é pela distância.
- **Delta de deixas (protocolo 11):**
  - antes, cada quadro repetia todas as deixas da janela, que é de 60 ticks depois do fim;
  - agora o delta só leva as deixas mais novas que a base, e o cliente mantém as da base enquanto
    estão na janela;
  - o tick da deixa vai relativo ao tick do quadro.
- **Raid com deixas:** `world-boss-raid` ganhou deixas de golpe nos programas `hit` e
  `golpe_chefe`, então o medidor mede uma luta com efeitos.

| Raid com deixas, 600 clientes, medidor | Antes do delta de deixas | Depois |
| --- | --- | --- |
| Deixas no quadro do mundo | até 293 (o antigo teto global cortava em 256) | até 293 |
| Deixas por visão | 168 | 168 |
| Banda por cliente, com relevância | 23,8 KB/s | 6,9 KB/s |
| Banda por cliente, mundo inteiro | 32,4 KB/s | 8,6 KB/s |
| Upload do host | 14,3 MB/s | 4,1 MB/s |

Com 2 clientes QUIC reais, o resultado foi 7,5 KB/s por link, com as deixas chegando e ficando na
janela.

### Item 6: `OwnerView` binário e por mudança (14 de dezembro de 2026)

Protocolo 12.

- **CBOR:** as mensagens do host (`Welcome` e `Update`) vão em CBOR (`ciborium`, que a engine já
  usa), com os mesmos formatos serde. A entrada do cliente continua em JSON, e o `Hello` também,
  então um cliente de versão errada ainda é recusado com uma mensagem clara.
- **HUD por mudança:**
  - o HUD de programas e a locomoção do dono só vão quando mudam desde o último envio na conexão;
  - uma conexão nova recebe tudo de novo;
  - se a tarefa de escrita ainda não mandou uma mudança e chega uma vista nova, a mudança passa
    para a vista nova.
- **Tempos absolutos no fio:**
  - o HUD tinha campos que mudavam a cada quadro: o `tick`, o `cooldown_left` dos programas e o
    `left` dos estados;
  - no fio, o `tick` igual ao do quadro vira 0, e os tempos restantes viram o tick em que terminam
    (`protocol::hud_to_wire`);
  - o cliente guarda o HUD como chegou e o refaz para o tick de cada vista (`hud_from_wire`);
  - assim o HUD só muda quando algo acontece, como um golpe, um gasto ou um estado novo.
- **Contrato dos jogos:** o cliente vê o mesmo HUD de antes, porque os tempos restantes contam para
  baixo a cada vista. Com um cliente real, uma recarga de 60 ticks contou 59, 53, …, 5, 0.

| Bytes do dono por cliente | Protocolo 11 (JSON, a cada quadro) | Protocolo 12 |
| --- | --- | --- |
| Raid (HUD de `hit`, barras de energia e vida) | 6,9 KB/s | 1,0 KB/s |
| `program-multiplayer` (dois programas, inventário) | 8,0 KB/s | 1,0 KB/s |

Com isso, a raid fica em cerca de 8,5 KB/s por cliente, somando quadros e dono.

### Item 7: predição com reconciliação (14 de dezembro de 2026)

Em `network/prediction.rs`, só no cliente. O protocolo não muda.

- **Histórico de entradas:** o cliente guarda cada movimento que manda, com a hora do envio, por
  até 2 s.
- **Reaplicação:**
  - o ator do dono é desenhado na última posição autoritativa (o `OwnerView`);
  - por cima dela, o cliente reaplica as entradas no trecho que o host ainda não viu: de um RTT
    antes da chegada da vista até agora, no máximo 0,5 s, em passos de 1/60 s;
  - a entrada em vigor em cada instante é a última enviada antes dele, enquanto estiver dentro do
    prazo de 250 ms que o host também usa;
  - a velocidade sai da locomoção do dono (andar, furtivo, correr).
- **Colisão:**
  - cada passo desliza contra as caixas fixas do quadro replicado: cada eixo anda se não entrar
    numa parede;
  - caixas cujo topo fica até 0,3 m acima dos pés contam como chão ou degrau;
  - antes, a extrapolação de até 0,2 s atravessava a parede e voltava no quadro seguinte.
- **Correção:**
  - quando chega uma vista nova, a diferença entre o que estava desenhado e a nova reaplicação vira
    uma correção de tela, que some em cerca de 0,1 s;
  - acima de 2 m, o ator salta direto para a posição nova.
- **Inspeção:** `inspect_multiplayer_client` mostra `reconciliation`:
  - correções e saltos;
  - erro médio e máximo;
  - RTT;
  - entradas guardadas.

Teste com host em tempo real e cliente QUIC local (RTT ≈ 1 ms):

- O jogador corre 2 s contra uma parede, desliza 1 s ao longo dela e para.
- **Erro:** 51 correções, com erro médio de 10 cm, máximo de 72 cm (nas trocas de entrada) e
  nenhum salto.
- **Parede:** a posição desenhada mais avançada foi x = 3,454, contra a face da parede menos meia
  largura em 3,45, então o previsto não entra na parede.

Ainda falta:

- colisão com terreno e malhas, porque o cliente só conhece as caixas fixas replicadas;
- aceleração do controlador: o cliente usa a velocidade direto, e isso explica o erro máximo nas
  trocas;
- latência simulada para medir com RTT de WAN.

### Item 8: interpolação dos outros atores (14 de dezembro de 2026)

Em `network/interpolation.rs`, só no cliente. O protocolo não muda.

- **Histórico:** a cada quadro aplicado, o cliente guarda as últimas 4 posições de cada ator, com
  o tick do host e a vida.
- **Relógio do host:**
  - o cliente estima o relógio do host pela chegada dos quadros;
  - um quadro adiantado puxa a estimativa rápido, e um atrasado puxa devagar, para o jitter não
    fazer o desenho recuar;
  - o tick desenhado nunca volta.
- **Desenho:**
  - os outros atores são desenhados 7 ticks (cerca de 117 ms) no passado, entre os dois quadros em
    volta desse instante;
  - um quadro perdido só alarga o trecho interpolado;
  - quando a vida muda, ou o ator anda mais de 8 m entre dois quadros (teleporte), ele não desliza
    pelo caminho;
  - o ator do dono continua desenhado pela predição.
- **Inspeção:** `inspect_multiplayer_client` mostra `interpolation` (atraso, tick desenhado e
  atores acompanhados) e, com `actors`, a posição desenhada de cada ator (`drawn`).

Teste com host em tempo real: dois clientes QUIC locais; um anda em círculo a 3 m/s, e o outro o
observa com amostras a cada 10 ms durante 4 s.

| Ator observado | Variação da velocidade desenhada (desvio/média) | Amostras parado | Maior passo entre amostras |
| --- | --- | --- | --- |
| Último quadro (antes) | 3,03 | 90 % | 0,30 m |
| Interpolado | 0,01 | 0 % | 0,03 m |

Falta medir com perda de pacotes, porque a injeção de perda do cliente não está exposta no MCP.

### Item 9: prova de carga (14 de dezembro de 2026)

`ignis loadtest --address IP:port --certificate FILE --clients N --seconds S --warmup W` roda N
clientes sem janela num processo só. `FILE` é o `certificate_der` do `inspect_multiplayer_host`.

- **O que cada cliente faz:**
  - entra;
  - decodifica todo quadro no seu replica e confirma;
  - anda numa direção que gira devagar, mandando um movimento a cada 50 ms.
- **Aperto de mão:** o host aceita 32 apertos de mão ao mesmo tempo e recusa o resto. O teste
  escalona as conexões e tenta de novo com espera.
- **Relatório (JSON):**
  - banda por cliente;
  - quadros por segundo;
  - atores na visão;
  - bases perdidas;
  - latência de entrada: do envio de um movimento até o `OwnerView` confirmar aquele movimento
    (`input_ack`).
- **Tempo por fase no host:** o `inspect_multiplayer_host` mostra, por tick, a admissão (sessões e
  entradas), a simulação e o quadro (captura, vistas do dono e entrega ao codificador), além do
  pior tick.

Rodada no M-series de 14 núcleos:

- host e clientes na mesma máquina, por loopback;
- cena `world-boss-raid`, `relevance: {"always": ["chefe"]}`;
- 600 clientes, um em cada jogador da cena, todos andando;
- 10 s de aquecimento e 20 s medidos.

| Meta | Medido | |
| --- | --- | --- |
| Banda por cliente ≤ 64 KB/s em combate | 11,2 KB/s em média, 15,8 KB/s no pior (UDP com o QUIC) | ✓ |
| Upload do host ≤ 40 MB/s | 6,3 MB/s de quadros e mensagens do dono; 6,7 MB/s em UDP nos clientes | ✓ |
| Tick do host ≤ 16,7 ms com simulação e rede | 15,6 ms: admissão 0,37, simulação 14,1, quadro 1,14; 58,2 ticks/s; pior tick 41,6 ms | ✓, no limite |
| Latência ≤ 2 quadros + RTT | p50 51 ms, p95 101 ms, p99 103 ms, máx. 150 ms (RTT ≈ 1 ms) | ✓ |

Também medido:

- **Conexões:** 600 de 600, nenhuma falha.
- **Quadros:** 9,4 por segundo em média e 8,8 no pior cliente. O host fez 58,2 ticks/s, e então
  9,7 quadros/s.
- **Atores na visão:** 467 em média, porque os jogadores se espalham para fora do raio de 60 m.
- **Bases perdidas:** nenhuma.
- **Codificador:** 11,2 ms por quadro em média nas 7 threads, sem quadros descartados.
- **CPU do host:** 4,7 núcleos.

O que a prova mostra:

- A partição do host (item 10) não é necessária para esse alvo.
- O gargalo agora é a simulação: 14,1 ms com 600 jogadores andando, contra 7,1 ms com eles
  parados. O tick do host fica no limite de 16,7 ms.
- O próximo ganho está no tick com muitos jogadores em movimento: o controlador de personagem e a
  percepção dos NPCs sobre 600 alvos que se mexem.
- Ressalva: com clientes e host na mesma máquina, os 600 clientes disputam CPU com o host. O
  número do host tende a melhorar com os clientes em outra máquina.

### Depois da prova: o tick de simulação com 600 jogadores andando (14 de dezembro de 2026)

Perfil por amostragem (`sample` do macOS num binário com símbolos), com 600 clientes do
`ignis loadtest` andando na raid. A fase `actors` do tick era quase tudo:

| Parte | Tempo no fio da simulação |
| --- | --- |
| Controlador de personagem (em paralelo) | ~3,5 ms |
| Percepção dos NPCs (em paralelo) | ~2,7 ms |
| Navegação | ~1 ms |
| Buscas por id em texto (`BTreeMap<String, _>`) nos laços por ator | ~1 ms |

Na percepção, quase metade da CPU ia em juntar e ordenar os candidatos de cada NPC.

O que mudou:

- **Percepção:** quando o alcance da visão cobre mais da metade dos atores (uma multidão em volta
  do chefe), o NPC varre o catálogo na ordem dele, em vez de juntar as células da grade e ordenar.
  O teste de alcance em `sense_actor` descarta os de longe do mesmo jeito, e o resultado é igual.
  A CPU da percepção caiu de 13,2 para 9,6 mil amostras.
- **Navegação e patrulha:** cada NPC achava a própria entidade com uma busca linear por id,
  quadrática na multidão. Agora usam um índice por id montado uma vez por tick. A navegação caiu
  de ~1 ms para ~0,27 ms.
- **Controlador:** em multidão, o contato entre personagens domina. Cada personagem calcula, a cada
  passo, contato com o chão e com os vizinhos. Há uma opção nova por personagem,
  `character_controller.pass_through_characters` (cena 155): o personagem atravessa outros
  personagens, como é comum em MMOs. O padrão continua bloqueando. A cena `world-boss-raid` liga a
  opção em todos os personagens.

Medido com 600 clientes andando, 15 s, cada caso rodado duas vezes. A máquina tinha outras
compilações rodando, então os números variam:

| Raid | Tick de simulação |
| --- | --- |
| Antes (prova de carga) | 14,1 ms |
| Agora, personagens se bloqueando | 11,8 e 13,2 ms |
| Agora, personagens se atravessando (a cena) | 6,6, 8,2 e 9,2 ms |

Determinismo:

- replay gravado com 14 threads e rodado com 1: igual na raid, na raid com bloqueio, em
  `npc-stress-1300`, `npc-passages` e `npc-population-scale`;
- checkpoint retomado: igual;
- cena salva e recarregada: igual.

Os demos `boss`, `stress`, `npc`, `movement` e `lod` passam no `--check`.

Ainda falta:

- **Bloqueio em multidão:** para manter o bloqueio entre personagens com 600 jogadores, o próximo
  passo é o próprio controlador: a gravidade faz cada personagem no chão colidir com o chão e
  repetir a detecção de apoio a cada passo.
- **Buscas por texto:** sobra cerca de 1 ms delas nos laços por ator. A troca é indexar os estados
  por posição do ator em vez de por id.

### Predição sobre o relevo e malhas (14 de dezembro de 2026)

Até aqui a predição do dono só deslizava em caixas fixas e mantinha a altura da última vista. Agora:

- **Conteúdo visual 20:** leva `collision_meshes`, as instâncias de malha que são superfícies
  físicas. O cliente monta as mesmas superfícies que o host (`surfaces::prepare_meshes`, com a
  mesma BVH de triângulos) ao receber o conteúdo.
- **Chão:** a cada passo, a predição procura o chão mais alto sob o ator até a altura de degrau,
  entre:
  - o topo das caixas fixas replicadas;
  - um raio para baixo nas malhas;
  - a altura do espelho do earthwork.
- **Movimento:**
  - sobe rampas até cerca de 45°;
  - desce encostas grudando até 0,3 m abaixo;
  - bate em paredes de malha, quando o corpo acima do degrau toca os triângulos;
  - mantém a folga de repouso do controlador.
- **Queda:** fora do chão, cai com gravidade a partir da velocidade vertical vista entre as duas
  últimas vistas do dono.

Teste com host em tempo real e cliente QUIC local, na cena `terrain-walk` (terreno de malha de até
3 m de altura):

| Percurso | Antes (altura fixa) | Agora |
| --- | --- | --- |
| Correndo pelo terreno, ida e volta (7 s) | 87 correções; erro médio 14,3 cm; máximo 44 cm | 88 correções; erro médio 5,8–6,1 cm; máximo 30–45 cm |
| Correndo para fora da borda e caindo 26 m | 55 correções; erro médio 58 cm; máximo 2,5 m; 6 saltos | erro médio 3,8 cm; máximo 28 cm; nenhum salto |
| Parede de caixa (teste do item 7) | erro médio 10 cm; máximo 71 cm; x desenhado 3,454 | igual |

Ainda falta:

- a aceleração do controlador;
- o limite de rampa e o degrau exatos de cada personagem (a predição usa 45° e 0,3 m);
- a colisão com outros personagens.

### Simulador de rede e medições sob latência e perda (15 de dezembro de 2026)

**Simulador.** `network/conditions.rs` põe um relé UDP no processo do cliente, entre ele e o host.

- **O que o relé faz:** cada datagrama espera a latência de ida, mais um jitter aleatório, ou se
  perde. As duas direções sofrem o mesmo, então o RTT é cerca de duas vezes a latência.
- **QUIC por cima:** o QUIC mede o RTT, retransmite o que vai por stream e perde os datagramas
  (quadros delta, entradas e confirmações), como num caminho real.
- **Como usar:**
  - pelo MCP: `connect_multiplayer {conditions: {latency_ms, jitter_ms, loss_percent, seed}}`;
  - durante a conexão: `set_multiplayer_conditions`;
  - na prova de carga: `ignis loadtest --latency-ms --jitter-ms --loss-percent`, com um relé por
    cliente;
  - os contadores de enviados e perdidos aparecem em `inspect_multiplayer_client`
    (`network_conditions`).

**Problema 1: bases antigas.** Com 50 ms de latência, o cliente aplicava só 5 dos 10 quadros por
segundo e o resto dava `need_baseline`.

- Causa: o host codifica o delta contra o último quadro que o cliente confirmou. Com RTT maior
  que um quadro, essa base não é a mais nova do cliente, e o cliente só aceitava delta sobre o
  quadro atual.
- Correção: o cliente guarda os últimos 12 quadros, a mesma janela do host, e aplica o delta
  sobre a base certa (`older_baselines` conta esses casos).
- Com isso, 100 ms de RTT (e também 230 ms com jitter de 30 ms) voltaram a 10 quadros por
  segundo, sem `need_baseline`.

**Problema 2: quadro perdido.** Um quadro perdido deixava a interpolação sem amostra nova: o ator
parava e depois saltava.

- Correção: passando da última amostra, o ator segue na última velocidade por até um quadro.

Medido com host em tempo real e clientes QUIC locais, quinta condição com RTT de cerca de 230 ms.

Interpolação (um jogador andando em círculo a 3 m/s, visto por outro cliente):

| Condição | Antes: amostras paradas / maior passo | Agora |
| --- | --- | --- |
| Sem simulador | 0 % / 3 cm | 0 % / 3 cm |
| 50 ms ± 10 | 37 % / 29 cm (5 quadros/s) | 0 % / 4 cm |
| 100 ms ± 30 | — | 0 % / 4 cm |
| 100 ms ± 30, 5 % de perda | 5 % / 33 cm | 0 % / 5 cm |
| 100 ms ± 30, 10 % de perda | 9 % / 30 cm | 0 % / 5 cm |

Predição do dono (`terrain-walk`, correndo ida e volta):

| Condição | Correções | Erro médio | Máximo | Saltos |
| --- | --- | --- | --- | --- |
| Sem simulador | 103 | 5,3 cm | 45 cm | 0 |
| 50 ms ± 10 (RTT 114 ms) | 182 | 3,3 cm | 54 cm | 0 |
| 100 ms ± 30 (RTT 232 ms) | 167 | 4,5 cm | 38 cm | 0 |
| idem, 5 % de perda | 166 | 4,1 cm | 39 cm | 0 |
| idem, 10 % de perda | 145 | 20 cm | 1,36 m | 0 |

Com 10 % de perda, o erro vem das entradas perdidas no caminho para o host. O host segue com a
entrada anterior até o próximo reenvio (100 ms), enquanto o cliente já previu a nova. O próximo
passo é mandar as últimas entradas de forma redundante em cada datagrama, o que muda o protocolo.

Medir sem rede pelo MCP tem uma ressalva: em modo contínuo (host ligado), a resposta de `step`
traz o `snapshot` inteiro em JSON, e isso custa mais que o tick.

### Raid em combate (15 de dezembro de 2026)

`examples/world-boss-raid-combat.scene.json` sai de `scripts/make_raid_combat.py`, só com dados,
a partir da raid:

- duas armas como fontes: `espada_longa` (golpe corpo a corpo) e `cajado_magico` (raio à
  distância);
- três classes como fontes: `guerreiro` (espada, golpe forte), `mago` (cajado, bola de fogo que
  explode em área) e `curandeiro` (cajado, cura num aliado e cura em área);
- 400 guerreiros, 350 magos e 250 curandeiros entre os 600 jogadores e os 400 heróis; os 200
  lacaios são guerreiros;
- vida por classe e uma barra `mana` com regeneração;
- o chefe com 9 milhões de vida, golpe, pisada em área, rajada (projétil que explode) e a
  invocação de capitães; os capitães com 150 mil de vida, golpe e brado em área.

`ignis loadtest --fight` faz cada cliente jogar com o seu ator usando só o que recebe: o HUD do
dono (slots, recargas, alcance, papéis) e os atores replicados com facção (protocolo 15) e as
relações de facção do conteúdo (conteúdo 21). O cliente anda até o hostil mais próximo, usa os
programas ofensivos nele quando está no alcance e cura o aliado mais ferido abaixo de 90 %. Os
NPCs usam os mesmos programas pelos objetivos `use_program`.

Luta de 3 minutos, 600 clientes no loopback, release, 14 núcleos:

| Medida | Valor |
| --- | --- |
| Ticks por segundo | 60,0 do começo ao fim |
| Simulação por tick | 8,3–11,4 ms (atores 5,2–6,6; corpos 0,9–3,3; influência e programas 0,7–1,0) |
| Snapshot por tick | 1,5–1,8 ms; codificação dos 600 links no pool de rede: 12,7 ms por quadro |
| Upload do host | 4,1–5,6 MB/s em combate (15,8 MB/s nos primeiros 10 s, com quadros completos) |
| Banda por cliente | 10,0 KB/s em média, 13,9 KB/s no máximo, 10 quadros/s |
| Latência de entrada | p50 52 ms, p99 101 ms, máximo 152 ms |
| Operações de programa | 82.415 em 186 s (443/s), 11 recusadas (alvo já morto) |
| CPU do host | 2,3–3,2 núcleos |

Linha do tempo: os lacaios caem em 12 s, os capitães invocados morrem aos poucos, e o chefe chega
a 28 % (2,5 de 9 milhões) aos 3 minutos, com 40 jogadores e 136 heróis de pé. Dano total 10,1
milhões, cura 1,33 milhão. Replays da cena batem com 1 e 8 threads.

O tick sobra (cerca de 11 ms de 16,7). O gargalo da luta era a navegação, corrigida (ver
[controlador de personagem](../character-controller.md)). A banda por cliente fica bem abaixo da
meta de 64 KB/s.

## Metas para a prova

- **Banda por cliente:** no máximo 64 KB/s em combate, com 600 jogadores e o chefe no mesmo raio.
- **Upload do host:** no máximo 40 MB/s (cerca de 320 Mbit/s) com 600 clientes.
- **Tick do host:** no máximo 16,7 ms com a simulação e a rede juntas. A rede roda fora da thread
  da simulação, e a captura do quadro fica abaixo de 1 ms.
- **Latência:** do aperto de botão ao efeito no cliente, no máximo 2 quadros de rede mais o RTT.
