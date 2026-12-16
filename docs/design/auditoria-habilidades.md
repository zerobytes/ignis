# Auditoria: o sistema de habilidades cobre qualquer jogo 3D?

Data: 16 de dezembro de 2026, contra o main em `65797f89` (programas versão 22, influência
versão 5). Substitui a comparação de 9 de dezembro em
[ability-use-cases-vs-ignis.md](ability-use-cases-vs-ignis.md), que é anterior aos Marcos 5 a 24.

**Resposta curta: quase.**

- Dos 100 casos de uso de [ability-use-cases.md](ability-use-cases.md), 63 se fazem hoje só com
  dados (programas, influência e cena) e 2 com uma extensão Rust do jogo.
- Faltam peças da engine em 29. Desses, 19 são pequenos (até um dia cada).
- Os 6 restantes dependem de outra frente: animação, personagens, câmera, UI ou render.
- O núcleo de RPG, MOBA, sobrevivência, ambiente e tiro está coberto.
- As maiores lacunas estão em quatro lugares:
  - o movimento do próprio jogador (pulo, parede, escalar);
  - ameaça e provocação;
  - veículos dirigíveis;
  - compensação de latência para tiro em rede.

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
| 1.1 Tiro | 17 | 10 | 0 | 7 | 0 |
| 1.2 MMO e RPG | 30 | 22 | 0 | 6 | 2 |
| 1.3 Ação e corpo a corpo | 13 | 6 | 0 | 5 | 2 |
| 1.4 Movimento e plataforma | 7 | 1 | 0 | 6 | 0 |
| 1.5 Sobrevivência e criação | 9 | 6 | 1 | 2 | 0 |
| 1.6 Esportes e corrida | 5 | 3 | 1 | 1 | 0 |
| 1.7 Heróis e MOBA | 8 | 7 | 0 | 1 | 0 |
| 1.8 Furtividade e terror | 5 | 2 | 0 | 1 | 2 |
| 1.9 Natureza e ambiente | 6 | 6 | 0 | 0 | 0 |
| **Total** | **100** | **63** | **2** | **29** | **6** |

Dos 29 casos C, 19 precisam de uma peça pequena (até um dia cada) e 10 de uma peça média ou
grande. Toda peça C também pode ser escrita por um jogo como extensão (B). A classe C diz que a
peça é genérica e deveria morar na engine.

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
| T3 dispersão e recuo | C | Recuo, `kick` e `scatter` crescendo com os tiros existem. Falta um valor que leia a velocidade do atirador, para abrir a dispersão andando |
| T4 espingarda | A | `count` e `spread_degrees` no `body` |
| T5 penetração por material | C | `pierce` atravessa atores, não superfícies. Falta atravessar geometria com perda por material |
| T6 dano por parte do corpo e queda | A | `curve(hit_height)`, `curve(caster_distance)` e o fator `zone` da influência. Em personagens com esqueleto, as zonas por osso dependem da animação (D) |
| T7 mira (ADS) | A | `toggle` que renova um status com `mira` e `speed_multiplier`. O FOV é da câmera do cliente |
| T8 sniper com respiração | A | Status empilhável por pulso de `toggle` soma o balanço; segurar a respiração é um status que o zera |
| T9 granada de fragmentação | C | Arco, quique, espoleta e explosão existem. Falta "cozinhar": a espoleta vem do template e não da carga |
| T10 fumaça, clarão, incendiária | C | Fumaça (`blocks_vision`) e incendiária (campo) existem. O clarão cega por distância, mas falta o ângulo (quem estava olhando) |
| T11 lança-foguetes | C | Queda da explosão e empurrão existem. Falta aceleração do projétil |
| T12 lança-chamas | A | `channel`, consulta `cone` por pulso, custo por pulso |
| T13 mina e claymore | A | `volume` com `trap {arm_checks}`; claymore com forma `cone` na direção |
| T14 faca e morte por trás | C | O golpe existe. Falta saber se o atacante está atrás do alvo (ângulo relativo) |
| T15 ataque aéreo | A | Ponto marcado, `volume` com pulsos e atraso |
| T16 drone e torreta | A | `summon` de template com objetivos `use_program` e `order` |
| T17 escudo balístico | C | `defense block` existe, mas sem direção: falta "só de frente" |

### 1.2 MMO e RPG

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| R1 bola de fogo | A | `cast {ticks}`, portador `body`, status com `pulse` |
| R2 curas | A | Alvo, consulta `allied`, `chain {falloff}` |
| R3 HoT, DoT, escudos | A | `pulse` de status, `layers` da influência, barra de escudo com `rate` (provado) |
| R4 buffs e debuffs | A | `modifiers` por pilha, recepção `scale` e `vulnerable` |
| R5 controle | C | Atordoar, silenciar, enraizar, lentidão, cegueira, desarmar e sono que quebra com dano existem. Falta medo: forçar a fuga do alvo |
| R6 provocação e ameaça | C | Falta uma tabela de ameaça e um efeito que force o alvo de um NPC |
| R7 dissipar, purificar, roubar | C | `dispel {tags, max}` existe. Falta roubar: mover o status para o lançador |
| R8 canalização interrompível | A | `cast_movement interrupt`; reação `received` com `interrupt` no próprio lançador |
| R9 carregar e soltar | A | `hold` e o contexto `charge` |
| R10 alternável com custo | A | `toggle {pulse_ticks}` com custo na fase `pulse` |
| R11 recarga global, por tag, cargas | A | `cooldown {global_ticks, tags}`, `charges` |
| R12 pontos de combo | A | Status empilhável, atributo, `dispel` (provado) |
| R13 recurso secundário | A | Reação `received` que soma numa barra; `rate` rápida; várias barras |
| R14 custo em vida, escudo, lacaio | C | Vida e escudo como custo existem. Falta selecionar as próprias invocações (sacrificar um lacaio) |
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
| R27 resetar recarga de outra | C | Falta um efeito que altere recargas |
| R28 imunidade | A | `immune_tags` |
| R29 formas de área | A | Esfera, cone, anel, linha, caixa, cápsula |
| R30 execução abaixo de 20% | C | Falta um valor ou requisito que leia a vida do alvo (o `requires.bars` é do lançador) |

### 1.3 Ação e corpo a corpo

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| M1 varredura da lâmina | D | `sweep` com janela em ticks e acerto único. A janela vir dos eventos do clipe depende da animação |
| M2 combo de 3 golpes | A | `combo {window_ticks, steps}` |
| M3 pesado, em salto, correndo | C | O pesado é `hold`. Falta o pulo do jogador e uma condição de corrida |
| M4 bloqueio, aparo, contra-ataque | C | `block`, `parry`, `riposte_status` e postura existem. Falta o bloqueio só frontal |
| M5 esquiva com i-frames | A | `defense evade` e `displace dash` |
| M6 empurra, derruba, levanta, puxa | C | Empurrar, puxar e derrubar existem. Falta lançar para cima (juggle) |
| M7 agarrar e arremessar | C | `grab` pega objetos da mecânica, não atores |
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
| S7 domar | C | Canal e chance existem. Falta mudar a facção ou o dono do alvo |
| S8 plantar e regar | B | O crescimento é regra de jogo: sistema de extensão com barras da influência |
| S9 flechas recuperáveis | C | Falta o projétil virar item solto ao parar |

### 1.6 Esportes e corrida

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| E1 chutar a bola | A | `hold`, `impulse` com força pela `charge` |
| E2 passe, cabeceio, carrinho | A | Impulso na direção do aliado; carrinho é `dash` mais status |
| E3 turbo do carro | C | Carros existem como Assemblies com motor. Falta o jogador dirigir |
| E4 itens de corrida | B | Armadilha e escudo são A. Seguir a pista é um portador `custom` |
| E5 arremesso de basquete | A | `body` em arco com `pitch_degrees`, `chance` |

### 1.7 Heróis e MOBA

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| H1 ultimate carregada | A | Reação `dealt` e barra (provado) |
| H2 recast | A | `recast {window_ticks, max_recasts}` |
| H3 muro | A | `body {fixed: true}` |
| H4 ricochete e perfuração | A | `bounce`, `pierce` |
| H5 habilidade global | C | Consulta grande existe, mas com teto de 32 alvos |
| H6 marca consumida | A | `filter.status`, `dispel` |
| H7 raio em cadeia | A | `chain` |
| H8 investida arrastando | A | `dash` do lançador com `aura` que desloca os alvos |

### 1.8 Furtividade e terror

| Caso | Classe | Peças ou o que falta |
|---|---|---|
| F1 invisível e disfarce | C | Invisível (`seen_range`) que sai ao atacar (reação `dealt`) existe. Falta o disfarce: mudar a facção percebida |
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
| Recompensa por sequência de abates | C (falta a reação "ao matar") |
| Acertos de raio coerentes com o que o cliente viu (compensação de latência) | C |
| Atravessar paredes finas | C |

### MMO de raides

| Mecânica | Classe |
|---|---|
| Lançamento, canal, cargas e recarga global | A |
| DoT, HoT, escudo, buffs empilháveis | A |
| Curas em alvo, em área e em cadeia | A |
| Talentos que alteram habilidades | A |
| Lacaios com IA | A |
| Ameaça e provocação do tanque | C |
| Execução abaixo de uma fração de vida | C |
| Lançamento empurrado por dano (atraso no cast) | C |
| Áreas no chão com aviso e atraso | A |

### Furtividade com disfarces

| Mecânica | Classe |
|---|---|
| Visão e reconhecimento gradual dos NPCs | A |
| Distração por som | A |
| Invisibilidade, camuflagem, passos abafados | A |
| Itens envenenados e acidentes empurrando de beiradas | A |
| Disfarce que muda como os NPCs te classificam | C |
| Carregar e esconder um corpo | C |
| Golpe furtivo por trás | C |
| Misturar-se a uma multidão | C |

### Mundo aberto urbano

| Mecânica | Classe |
|---|---|
| Armas, munição, recuo | A |
| Planar com paraquedas, nadar | A |
| Nível de procurado que traz reforços | B (listeners mais um sistema do jogo) |
| Dirigir carros e roubar veículos | C |
| Trânsito com IA | C |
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
| Golpe por trás e bloqueio frontal | C |
| Ataque mergulhando de cima | C |
| Trava de alvo | D |

### MOBA

| Mecânica | Classe |
|---|---|
| Habilidades de mira livre, recast, muros, marcas | A |
| Torres e ondas de lacaios | A (`summon`, geradores) |
| Ultimate e níveis que liberam talentos | A |
| Teleporte canalizado para a base | A |
| Ouro por último golpe | C (reação "ao matar") |
| Névoa de guerra | C e D |

### Sobrevivência

| Mecânica | Classe |
|---|---|
| Fome, sede, temperatura | A |
| Coletar, craftar, construir na grade | A |
| Fogueira, fumaça, fogo que se alastra | A |
| Domar animais | C |
| Plantar e colher | B |
| Durabilidade de ferramentas | C |

## O que falta (C)

Em ordem sugerida, juntando os casos que a mesma peça resolve.

| # | Peça | Casos | Estimativa |
|---|---|---|---|
| 1 | Ângulo relativo: valor ou filtro "por trás", "de frente", "olhando para o ponto" | T10, T14, T17, M4 | 1 dia |
| 2 | Valores de estado: barra do alvo e do lançador em fração, velocidade do lançador; leitura do absorvido pelas camadas | R30, T3 | 0,5–1 dia |
| 3 | Reações "ao matar" e "ao morrer" | sequências, último golpe, procs ao abater | 0,5–1 dia |
| 4 | Efeitos de controle: alterar recargas, roubar status, mudar facção ou dono, medo; filtro das próprias invocações; teto de alvos maior | R5, R7, R14, R27, F1, S7, H5 | 2–3 dias |
| 5 | Projéteis: aceleração, espoleta pela carga, virar item ao parar | T9, T11, S9 | 1–2 dias |
| 6 | Ameaça e provocação | R6 | 2–3 dias |
| 7 | Movimento do jogador: pulo, pulo duplo, dash aéreo, parede, escalar, voo vertical, lançar para cima | P1, P3, P5, M3, M6 | 5–8 dias, mais a animação |
| 8 | Agarrar, carregar e arremessar atores | M7, esconder corpo | 2–3 dias |
| 9 | Penetração por material | T5 | 1–2 dias |
| 10 | Portal e mecanismos: teleporte a destino nomeado com velocidade; efeito que aciona motores e dobradiças | P6, P7 | 1–2 dias |
| 11 | Estado por instância de item (durabilidade) | M13 | 1–2 dias |
| 12 | Atraso do lançamento por dano | raides | 0,5 dia |
| 13 | Compensação de latência no host para acertos de raio | tiro em rede | 3–5 dias |
| 14 | Veículos dirigíveis pelo jogador e trânsito | E3, mundo aberto | 5–10 dias |
| 15 | Tempo do ator: rebobinar, câmera lenta local | P4 | 3–5 dias |

Os itens 1 a 6 fecham 19 dos 29 casos em cerca de 7 a 11 dias. Tudo junto dá de 28 a 49 dias.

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
