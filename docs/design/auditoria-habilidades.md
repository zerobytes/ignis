# Auditoria: o sistema de habilidades cobre qualquer jogo 3D?

Data: 16 de dezembro de 2026, contra o main em `65797f89` (programas versão 22, influência
versão 5). Substitui a comparação de 9 de dezembro em
[ability-use-cases-vs-ignis.md](ability-use-cases-vs-ignis.md), que é anterior aos Marcos 5 a 24.

**Atualização no mesmo dia, contra `f61c204a` (programas versão 29).** Os Marcos 28 a 33 (PRs
#127 e #129 a #133) fecharam 16 casos C. A contagem passou de A 63, B 2, C 29, D 6 para
**A 79, B 2, C 13, D 6**. As linhas abaixo já estão com a classe nova; o que mudou está em
[Fechado desde a primeira contagem](#fechado-desde-a-primeira-contagem).

**Resposta curta: quase.**

- Dos 100 casos de uso de [ability-use-cases.md](ability-use-cases.md), 79 se fazem hoje só com
  dados (programas, influência e cena) e 2 com uma extensão Rust do jogo.
- Faltam peças da engine em 13. Seis deles são o movimento do próprio jogador, que outra frente
  está tratando.
- Os 6 restantes dependem de outra frente: animação, personagens, câmera, UI ou render.
- O núcleo de RPG, MMO de raides, MOBA, sobrevivência, ambiente, furtividade e tiro, inclusive em
  rede, está coberto. Veículos de qualquer tipo também.
- As maiores lacunas agora estão em dois lugares:
  - o movimento do próprio jogador (pulo, parede, escalar, voo);
  - projéteis especiais (aceleração, espoleta pela carga, virar item ao parar).

## Classes

| Classe | Significado |
|---|---|
| **A** | Só dados: programas, influência, mecânica e cena, sem código novo |
| **B** | O caminho previsto é uma extensão Rust do jogo (peça registrada ou sistema de extensão) |
| **C** | Falta uma peça genérica na engine |
| **D** | A jogabilidade existe ou é simples, mas o caso depende de outra frente (animação, personagens, câmera, UI, render) |

## Contagem

| Gênero | Casos | A | B | C | D |
|---|---|---|---|---|---|
| 1.1 Tiro | 17 | 14 | 0 | 3 | 0 |
| 1.2 MMO e RPG | 30 | 28 | 0 | 0 | 2 |
| 1.3 Ação e corpo a corpo | 13 | 9 | 0 | 2 | 2 |
| 1.4 Movimento e plataforma | 7 | 1 | 0 | 6 | 0 |
| 1.5 Sobrevivência e criação | 9 | 7 | 1 | 1 | 0 |
| 1.6 Esportes e corrida | 5 | 3 | 1 | 1 | 0 |
| 1.7 Heróis e MOBA | 8 | 8 | 0 | 0 | 0 |
| 1.8 Furtividade e terror | 5 | 3 | 0 | 0 | 2 |
| 1.9 Natureza e ambiente | 6 | 6 | 0 | 0 | 0 |
| **Total** | **100** | **79** | **2** | **13** | **6** |

Na primeira contagem (`65797f89`) eram A 63, B 2, C 29, D 6. Toda peça C também pode ser escrita
por um jogo como extensão (B). A classe C diz que a peça é genérica e deveria morar na engine.

## Provas pelo MCP

Montei uma cena de teste (fora do repositório) com programas novos e medi com `inspect_vitality`
e `influence inspect`:

| Caso | Como | Resultado |
|---|---|---|
| R12 pontos de combo e finalizador | O golpe aplica no lançador um status empilhável (máximo 5) que soma 1 ao atributo `combo`. O finalizador causa `20 × combo` (atributo do instigador) e dissipa o status num estágio `after` | 3 pontos → 60 de dano, 5 pontos → 100, 0 pontos → 0 |
| H1 ultimate carregada por dano | Reação `dealt` soma 25 numa barra `ultimate` (rota da natureza `carga`); a ultimate custa 100 | Recusada com `insufficient ultimate` antes; depois de 4 acertos, sai com 400 de dano |
| T2/T6 sniper instantâneo | Portador `ray`, dano `100 × curva(hit_height) × curva(caster_distance)` | A 8 m: corpo 91, cabeça 274. A 20 m: corpo 62, cabeça 185 |
| T2 bala balística a 850 m/s | Portador `body` com template `point`, gravidade 1 e arrasto | Acerta o alvo a 20 m sem atravessar (14 m por tick) |
| R3/R15 escudo e roubo de vida | Camada `escudo` (300) sobre `vida`; estágio `after` cura `0,5 × previous` | No blindado, o escudo cai 300 → 200, a vida fica intacta e o roubo é 0. No alvo sem escudo, 100 de dano e 50 de cura |

No escudo, o roubo de vida conta só o que chegou à vida: `previous` é o aplicado depois das
camadas. É o comportamento documentado, mas um jogo que queira roubar também do escudo precisa de
outra leitura. Fica anotado na lista abaixo.

## Casos de uso

### 1.1 Tiro

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| T1 rifle automático | A | `channel {pulse_ticks}` para a cadência, barras `pente` e `municao`, `transfer` na recarga, status que bloqueia a tag dos tiros, `requires.bars` para recarga tática ou vazia |
| T2 hitscan e balístico | A | Portador `ray`; `body` com template `point`, gravidade e arrasto (850 m/s provado) |
| T3 dispersão e recuo | A | Recuo, `kick` e `scatter` crescendo com os tiros; o valor `caster_speed` (versão 24) abre a dispersão andando |
| T4 espingarda | A | `count` e `spread_degrees` no `body` |
| T5 penetração por material | A | Raio com `penetration {power}` (versão 27): cada acerto custa densidade × espessura, e o dano cai com a força que sobra (`penetration`) |
| T6 dano por parte do corpo e queda | A | `curve(hit_height)`, `curve(caster_distance)` e o fator `zone` da influência. Em personagens com esqueleto, as zonas por osso dependem da animação (D) |
| T7 mira (ADS) | A | `toggle` que renova um status com `mira` e `speed_multiplier`. O FOV é da câmera do cliente |
| T8 sniper com respiração | A | Status empilhável por pulso de `toggle` soma o balanço; segurar a respiração é um status que o zera |
| T9 granada de fragmentação | C | Arco, quique, espoleta e explosão existem. Falta "cozinhar": a espoleta vem do template e não da carga |
| T10 fumaça, clarão, incendiária | C | Fumaça (`blocks_vision`) e incendiária (campo) existem. O clarão cega por distância, mas falta o ângulo (quem estava olhando) |
| T11 lança-foguetes | C | Queda da explosão e empurrão existem. Falta aceleração do projétil |
| T12 lança-chamas | A | `channel`, consulta `cone` por pulso, custo por pulso |
| T13 mina e claymore | A | `volume` com `trap {arm_checks}`; claymore com forma `cone` na direção |
| T14 faca e morte por trás | A | `curve(facing_angle)` (versão 24): 0 de frente, 180 pelas costas |
| T15 ataque aéreo | A | Ponto marcado, `volume` com pulsos e atraso |
| T16 drone e torreta | A | `summon` de template com objetivos `use_program` e `order` |
| T17 escudo balístico | A | `defense` com arco (versão 24): só de frente |

### 1.2 MMO e RPG

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| R1 bola de fogo | A | `cast {ticks}`, portador `body`, status com `pulse` |
| R2 curas | A | Alvo, consulta `allied`, `chain {falloff}` |
| R3 HoT, DoT, escudos | A | `pulse` de status, `layers` da influência, barra de escudo com `rate` (provado) |
| R4 buffs e debuffs | A | `modifiers` por pilha, recepção `scale` e `vulnerable` |
| R5 controle | A | Atordoar, silenciar, enraizar, lentidão, cegueira, desarmar, sono que quebra com dano e medo (`flee`, versão 25) |
| R6 provocação e ameaça | A | `threat` por NPC e efeito `taunt` (versão 26), provados com o chefe da raide |
| R7 dissipar, purificar, roubar | A | `dispel {tags, max}` e `steal` (versão 25) |
| R8 canalização interrompível | A | `cast_movement interrupt`; reação `received` com `interrupt` no próprio lançador |
| R9 carregar e soltar | A | `hold` e o contexto `charge` |
| R10 alternável com custo | A | `toggle {pulse_ticks}` com custo na fase `pulse` |
| R11 recarga global, por tag, cargas | A | `cooldown {global_ticks, tags}`, `charges` |
| R12 pontos de combo | A | Status empilhável, atributo, `dispel` (provado) |
| R13 recurso secundário | A | Reação `received` que soma numa barra; `rate` rápida; várias barras |
| R14 custo em vida, escudo, lacaio | A | Vida e escudo como custo; o filtro das próprias invocações (versão 25) escolhe o lacaio a sacrificar |
| R15 roubo de vida e de mana | A | Estágio `after` com `previous` (provado); componente com `bar` fixa para drenar mana |
| R16 proc | A | Reação `dealt {chance}` |
| R17 crítico, esquiva, bloqueio, aparo, resistência | A | Valor `chance`, `defense` (`evade`, `block`, `parry`), recepção `resist`. Uma esquiva passiva por sorteio seria uma operação de recepção `custom` |
| R18 pet ou lacaio | A | `summon`, `order`, `use_program` |
| R19 totens e armadilhas | A | `volume`, `trap`, `summon` |
| R20 ressurreição | A | `revive {units}`, `filter.dead` |
| R21 teleporte, blink, troca | A | `displace teleport`, `swap` |
| R22 metamorfose | D | `form` troca colisor, atributos e loadout. O modelo é uma caixa: falta o modelo de verdade (personagens) |
| R23 transformar o inimigo | D | `form` e `blocks: all` no alvo. Mesmo limite do modelo |
| R24 montaria | A | `ride {steer}`; reação `received` com `release` |
| R25 passivas | A | `passive`, `reaction`. Regenerar fora de combate: reação `received` aplica um status "em combate", e a passiva exige `without_tags` |
| R26 talentos | A | `patches` |
| R27 resetar recarga de outra | A | Efeito `cooldown {programs, change_ticks}` (versão 25) |
| R28 imunidade | A | `immune_tags` |
| R29 formas de área | A | Esfera, cone, anel, linha, caixa, cápsula |
| R30 execução abaixo de 20% | A | `target_health` como valor e filtro de vida (versão 24) |

### 1.3 Ação e corpo a corpo

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| M1 varredura da lâmina | D | `sweep` com janela em ticks e acerto único. A janela vir dos eventos do clipe depende da animação |
| M2 combo de 3 golpes | A | `combo {window_ticks, steps}` |
| M3 pesado, em salto, correndo | C | O pesado é `hold`. Falta o pulo do jogador e uma condição de corrida |
| M4 bloqueio, aparo, contra-ataque | A | `block`, `parry`, `riposte_status`, postura e o arco de defesa (versão 24) para o bloqueio só frontal |
| M5 esquiva com i-frames | A | `defense evade` e `displace dash` |
| M6 empurra, derruba, levanta, puxa | A | Empurrar, puxar, derrubar e lançar para cima com `throw {pitch_degrees}` nos alvos (versão 28) |
| M7 agarrar e arremessar | A | `carry` e `throw` (versão 28) em atores vivos ou mortos; `grab` continua para objetos da mecânica |
| M8 corrente com lâmina | A | `body {rope}` ou `assembly {tether}`, `reel`, `pull` |
| M9 arma que volta | A | `return_after_ticks` |
| M10 postura e stagger | A | Barra de postura, `block.posture`, reação `bar_zeroed` |
| M11 finalização sincronizada | D | Depende da animação sincronizada de dois atores |
| M12 arma encantada | A | Status com `sources` ou `patches` que acrescentam um componente |
| M13 durabilidade | C | Itens são contagens: falta estado por instância |

### 1.4 Movimento e plataforma

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| P1 pulo duplo, dash aéreo, deslizar, parede | C | `dash` existe. O jogador não pula (a entrada é só no plano: andar, andar furtivo, correr) |
| P2 gancho | A | `displace pull` e `swing` |
| P3 escalar, borda, parede | C | Falta no controlador de personagem (e a animação depois) |
| P4 rebobinar o próprio tempo | C | Falta histórico por ator e câmera lenta local |
| P5 planar, voar, nadar | C | Planar (`gravity_multiplier`) e nadar (campo) existem. Falta voar com eixo vertical na entrada |
| P6 portal | C | Falta teleporte a um destino nomeado mantendo a velocidade |
| P7 caixas e mecanismos | C | Empurrar caixas existe. Falta um efeito que acione motores e dobradiças (alavanca) |

### 1.5 Sobrevivência e criação

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| S1 cortar e minerar | A | Árvore como holder com recepção por natureza, `breaks`, `give` |
| S2 pescar | A | `body {rope}`, `reel`, meio da mecânica (demo existente) |
| S3 construir | A | `structures`, `build`, grade, custo, `occupied`. A pré-visualização é UI |
| S4 comer e beber | A | `cast`, `consumes`, `pulse`, `requires.bars` |
| S5 craftar | A | `cast` interrompível, `consumes`, `give` |
| S6 fogueira e tocha | A | Campo com status. A luz é render |
| S7 domar | A | Canal, chance e o efeito `tame` (versão 25): o NPC vira invocação do lançador |
| S8 plantar e regar | B | O crescimento é regra de jogo: sistema de extensão com barras da influência |
| S9 flechas recuperáveis | C | Falta o projétil virar item solto ao parar |

### 1.6 Esportes e corrida

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| E1 chutar a bola | A | `hold`, `impulse` com força pela `charge` |
| E2 passe, cabeceio, carrinho | A | Impulso na direção do aliado; carrinho é `dash` mais status |
| E3 turbo do carro | C | Dirigir existe (`vehicles`, versão 29: carro de rodas com motorista). Falta o turbo: um efeito que acelere o veículo (impulso num corpo da mecânica ou multiplicador do acelerador) |
| E4 itens de corrida | B | Armadilha e escudo são A. Seguir a pista é um portador `custom` |
| E5 arremesso de basquete | A | `body` em arco com `pitch_degrees`, `chance` |

### 1.7 Heróis e MOBA

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| H1 ultimate carregada | A | Reação `dealt` e barra (provado) |
| H2 recast | A | `recast {window_ticks, max_recasts}` |
| H3 muro | A | `body {fixed: true}` |
| H4 ricochete e perfuração | A | `bounce`, `pierce` |
| H5 habilidade global | A | Consulta grande com até 255 alvos (versão 24) |
| H6 marca consumida | A | `filter.status`, `dispel` |
| H7 raio em cadeia | A | `chain` |
| H8 investida arrastando | A | `dash` do lançador com `aura` que desloca os alvos |

### 1.8 Furtividade e terror

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| F1 invisível e disfarce | A | Invisível (`seen_range`) que sai ao atacar, e disfarce como status de facção (versão 25) |
| F2 distração | A | Corpo lançado com `impact_stimulus` de som |
| F3 visão térmica e marcar | D | Marcar através de paredes é A (`mark`). A visão térmica é render |
| F4 lanterna com bateria | A | `toggle` com custo por pulso e estímulo de visão. A luz é render |
| F5 arrombar e hackear | D | O minijogo é UI |

### 1.9 Natureza e ambiente

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| N1 congelar água, incendiar grama | A | `field_rules` e `build` de uma peça fixa no ponto |
| N2 raio pela água | A | Campo da água aplica `molhado`; `chain` com `filter.status` |
| N3 vento | A | `volume` com `impulse` nos corpos |
| N4 terremoto | A | Área com status de queda e `breaks` |
| N5 muro de terra | A | `body {fixed: true}` |
| N6 druida | A | `volume` com cura; `status blocks: movement` |

## Por gênero de referência

Mecânicas descritas de forma genérica, sem nomes nem conteúdo de jogos.

### Tiro militar em primeira pessoa

| Mecânica | Classe |
|---|---|
| Armas com cadência, pente, reserva e recarga | A |
| Tiro instantâneo e bala balística | A |
| Zonas do corpo e queda por distância | A (caixa); D (osso) |
| Recuo que sobe a câmera e dispersão | A |
| Mira com zoom | A (jogo); D (FOV) |
| Granadas de arco com espoleta e fumaça | A; cozinhar é C |
| Recompensa por sequência de abates | A (reação `kill`, versão 24) |
| Acertos de raio coerentes com o que o cliente viu (compensação de latência) | A (versão 27, protocolo 17) |
| Atravessar paredes finas | A (penetração por densidade, versão 27) |

### MMO de raides

| Mecânica | Classe |
|---|---|
| Lançamento, canal, cargas e recarga global | A |
| DoT, HoT, escudo, buffs empilháveis | A |
| Curas em alvo, em área e em cadeia | A |
| Talentos que alteram habilidades | A |
| Lacaios com IA | A |
| Ameaça e provocação do tanque | A (versão 26) |
| Execução abaixo de uma fração de vida | A (versão 24) |
| Lançamento empurrado por dano (atraso no cast) | A (versão 24) |
| Áreas no chão com aviso e atraso | A |

### Furtividade com disfarces

| Mecânica | Classe |
|---|---|
| Visão e reconhecimento gradual dos NPCs | A |
| Distração por som | A |
| Invisibilidade, camuflagem, passos abafados | A |
| Itens envenenados e acidentes empurrando de beiradas | A |
| Disfarce que muda como os NPCs te classificam | A (versão 25) |
| Carregar e esconder um corpo | A (versão 28: corpos chamam atenção onde estão) |
| Golpe furtivo por trás | A (versão 24) |
| Misturar-se a uma multidão | C |

### Mundo aberto urbano

| Mecânica | Classe |
|---|---|
| Armas, munição, recuo | A |
| Planar com paraquedas, nadar | A |
| Nível de procurado que traz reforços | B (listeners mais um sistema do jogo) |
| Dirigir carros e roubar veículos | A (versão 29: `alight` no motorista, `board` no assento dele) |
| Trânsito com IA | A (rota com motorista NPC que freia, versão 29) |
| Pular, escalar, cobertura | C |
| Ragdoll ao ser atingido | D |
| Roda de armas e celular | D |

### Ação de espadas exigente

| Mecânica | Classe |
|---|---|
| Fôlego que paga golpes e esquivas | A |
| I-frames, aparo e contra-ataque | A |
| Postura que quebra | A |
| Cura com cargas limitadas | A |
| Ataque especial da arma | A |
| Golpe por trás e bloqueio frontal | A (versão 24) |
| Ataque mergulhando de cima | C |
| Trava de alvo | D |

### MOBA

| Mecânica | Classe |
|---|---|
| Habilidades de mira livre, recast, muros, marcas | A |
| Torres e ondas de lacaios | A (`summon`, geradores) |
| Ultimate e níveis que liberam talentos | A |
| Teleporte canalizado para a base | A |
| Ouro por último golpe | A (reação `kill`, versão 24) |
| Névoa de guerra | C e D |

### Sobrevivência

| Mecânica | Classe |
|---|---|
| Fome, sede, temperatura | A |
| Coletar, craftar, construir na grade | A |
| Fogueira, fumaça, fogo que se alastra | A |
| Domar animais | A (versão 25) |
| Plantar e colher | B |
| Durabilidade de ferramentas | C |

## O que falta (C)

Em ordem sugerida, juntando os casos que a mesma peça resolve.

| # | Peça | Casos | Estimativa |
|---|---|---|---|
| 1 | Projéteis: aceleração, espoleta pela carga, virar item ao parar | T9, T11, S9 | 1–2 dias |
| 2 | Clarão pelo ângulo até o ponto da explosão (o `facing_angle` mede até o lançador) | T10 | 0,5 dia |
| 3 | Turbo: efeito que acelera um veículo | E3 | 0,5 dia |
| 4 | Portal e mecanismos: teleporte a destino nomeado com velocidade; efeito que aciona motores e dobradiças | P6, P7 | 1–2 dias |
| 5 | Estado por instância de item (durabilidade) | M13 | 1–2 dias |
| 6 | Movimento do jogador (outra frente): pulo, pulo duplo, dash aéreo, parede, escalar, voo vertical | P1, P3, P5, M3 | 5–8 dias, mais a animação |
| 7 | Tempo do ator: rebobinar, câmera lenta local | P4 | 3–5 dias |
| 8 | Misturar-se a uma multidão (furtividade por gênero, fora dos 100 casos) | — | 1 dia |

Os itens 1 a 5 fecham 8 dos 13 casos em cerca de 4 a 7 dias.

## Fechado desde a primeira contagem

| Marco (PR) | Versão | Peças | Casos |
|---|---|---|---|
| 28 (#127) | 24 | `facing_angle`, `target_health`, `caster_health`, `caster_speed`; filtros de ângulo e vida; até 255 alvos; reações `kill` e `death`; arcos de defesa; atraso do lançamento por dano | T3, T14, T17, R30, M4, H5, sequências de abates, último golpe, atraso no cast |
| 29 (#129) | 25 | Medo, status de facção (disfarce, encanto), `steal`, `cooldown`, `tame`, filtro das próprias invocações | R5, R7, R14, R27, S7, F1 |
| 30 (#130) | 26 | Tabelas de ameaça e `taunt` | R6 |
| 31 (#131) | 27 | Compensação de atraso no host e penetração por densidade | T5, tiro em rede, paredes finas |
| 32 (#132) | 28 | `carry`, `throw`, `who: carried`; corpos que chamam atenção | M6, M7, esconder corpo |
| 33 (#133) | 29 | Veículos: assentos, motorista jogador ou NPC, rodas, direção, esteiras, rota que freia | Dirigir e roubar veículos, trânsito (E3 segue C pelo turbo) |

## O que depende de outras frentes (D)

- **Animação:**
  - hitboxes por osso em personagens;
  - a janela do golpe vinda dos eventos do clipe;
  - finalizações sincronizadas;
  - poses de recarga e de lançamento (M1, M11, T6 com esqueleto).
- **Personagens:** o modelo de verdade em metamorfoses e transformações (R22, R23). Hoje o
  desenho é uma caixa redimensionada.
- **Câmera:** FOV da mira, trava de alvo, câmera de abate.
- **UI:**
  - pré-visualização de construção;
  - minijogos;
  - roda de armas;
  - barra de lançamento (os dados já saem no `hud`).
- **Render:** visão térmica, luz dinâmica da lanterna e da fogueira, fumaça densa.
- **Física de personagem:** ragdoll.
