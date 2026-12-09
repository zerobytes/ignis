# Habilidades e ações na Ignis: casos de uso

Lista de trabalho para desenhar um sistema de habilidades e ações abstrato e reutilizável. Os casos são guias para descobrir parâmetros, nunca caminhos especiais no código. Cada caso tem um ID para podermos citá-lo no design.

Fontes: a sua mensagem de 08/12, o seu sistema do Unreal (`LoS/Abilities`, out/2026) e o estado atual da Ignis.

---

## 1. Por gênero

### 1.1 Tiro (FPS/TPS, de Call of Duty a Battlefield)
- **T1** Rifle automático: cadência, rajada, semi/auto, pente, recarga (tática/vazia), munição em reserva.
- **T2** Tiro instantâneo (hitscan) versus projétil balístico a 850 m/s com queda e arrasto.
- **T3** Dispersão que cresce com disparos e movimento e diminui parado; recuo que mexe a câmera.
- **T4** Espingarda: N projéteis por disparo com cone de espalhamento.
- **T5** Penetração: atravessa madeira e perde dano, para no concreto (por material).
- **T6** Dano por parte do corpo (cabeça, tronco, membros) e queda de dano por distância.
- **T7** Mira com zoom (ADS) que muda dispersão, velocidade e FOV.
- **T8** Sniper com respiração prendida e balanço da mira.
- **T9** Granada de fragmentação: arremesso em arco, quica, espoleta com tempo, "cozinhar" segurando.
- **T10** Granada de fumaça (bloqueia visão de jogadores e NPCs), flashbang (cega por ângulo e distância), incendiária (área persistente).
- **T11** Lança-foguetes: projétil com aceleração, dano de explosão com queda por distância, empurrão.
- **T12** Lança-chamas: cone contínuo de curto alcance, consome combustível por tick.
- **T13** Mina e claymore: colocadas no chão, armam após atraso, disparam por proximidade ou direção.
- **T14** Faca e coronhada: corpo a corpo rápido, morte instantânea por trás.
- **T15** Ataque aéreo e killstreak: marca ponto, atraso, sequência de impactos.
- **T16** Drone ou torreta posicionável: invoca uma entidade que tem as próprias habilidades.
- **T17** Escudo balístico portátil que bloqueia projéteis por direção.

### 1.2 MMO e RPG (de World of Warcraft a Diablo)
- **R1** Bola de fogo: cast de 2 s, projétil, dano de fogo e DoT de queimadura.
- **R2** Cura direta, cura em área, cura em cadeia que salta para 3 aliados com perda por salto.
- **R3** HoT, DoT, escudo que absorve X de dano (Protection over Time), escudo que se regenera.
- **R4** Buffs e debuffs: +% dano, −% velocidade, vulnerabilidade a um tipo de dano, acumulando até N vezes.
- **R5** Controle: atordoar, silenciar (impede habilidades com tag), enraizar, lentidão, medo, sono que quebra com dano, cegueira, desarmar.
- **R6** Provocação e ameaça (taunt/threat) para tanques.
- **R7** Dissipar, purificar, roubar um buff do inimigo.
- **R8** Canalização (raio contínuo, chuva de meteoros) que é interrompida por movimento ou por dano.
- **R9** Carregar e soltar: quanto mais segura, mais dano e alcance.
- **R10** Alternável (toggle): aura ligada que consome mana por segundo.
- **R11** Cooldown global, cooldowns compartilhados por categoria, cargas (3 cargas, recupera 1 a cada 10 s).
- **R12** Combo de recursos: gera "pontos de combo" e gasta tudo num finalizador que escala com eles.
- **R13** Recurso secundário: fúria que sobe ao apanhar, energia que regenera rápido, almas, runas.
- **R14** Custo em vida (feitiço de sangue), custo em vida de outro (sacrificar um lacaio), custo em escudo.
- **R15** Roubo de vida e de mana proporcional ao dano realmente causado.
- **R16** Proc: 10% de chance ao acertar de disparar outra habilidade.
- **R17** Crítico, esquiva, bloqueio, aparo, resistência.
- **R18** Invocar pet ou lacaio com IA e habilidades próprias.
- **R19** Totens e armadilhas no chão.
- **R20** Ressurreição e "renascer com 30% de vida".
- **R21** Teleporte para um ponto, blink na direção da mira, troca de lugar com o alvo.
- **R22** Metamorfose (urso, gato, corvo): troca de modelo, atributos, movimento e conjunto de habilidades enquanto durar.
- **R23** Transformar o inimigo (ovelha): troca o modelo dele e o desabilita.
- **R24** Montaria: muda locomoção e velocidade, cancela ao receber dano.
- **R25** Passivas: +10% crítico, regeneração fora de combate, reação "ao receber dano".
- **R26** Talentos que modificam outra habilidade (bola de fogo agora explode em área).
- **R27** Habilidade que reseta o cooldown de outra.
- **R28** Imunidade temporária a uma categoria de efeito.
- **R29** Área com formas variadas: círculo, cone, anel (dano só na borda), linha, caixa.
- **R30** Habilidade que só funciona com o alvo abaixo de 20% de vida (execução).

### 1.3 Ação e corpo a corpo (de Dark Souls a God of War)
- **M1** Espada: varredura da lâmina sincronizada com a animação, janela de acerto, acerta cada alvo uma vez por golpe.
- **M2** Combo de 3 golpes com janela de entrada; o próximo golpe depende do anterior.
- **M3** Ataque pesado carregado, ataque em salto, ataque correndo.
- **M4** Bloqueio com escudo (frontal, consome stamina), aparo com janela curta, contra-ataque.
- **M5** Esquiva com quadros de invencibilidade (i-frames).
- **M6** Golpe que empurra, derruba, levanta no ar (juggle), puxa.
- **M7** Agarrar e arremessar um inimigo ou objeto.
- **M8** Arma de corrente ou corda com lâmina (kusarigama, dardo de corda): lança a ponta, acerta, puxa o alvo ou puxa a si mesmo, gira em área.
- **M9** Arma arremessável que volta (machado, bumerangue, chakram).
- **M10** Postura e stagger: barra que, cheia, abre o inimigo para golpe crítico.
- **M11** Execução contextual (finisher) com animação sincronizada dos dois atores.
- **M12** Arma encantada temporariamente (lâmina de fogo adiciona componente de dano).
- **M13** Durabilidade da arma.

### 1.4 Movimento e plataforma (de Prince of Persia a Titanfall)
- **P1** Pulo duplo, dash aéreo, deslizar, correr na parede.
- **P2** Gancho (grappling hook): prende numa superfície e puxa, ou balança como pêndulo.
- **P3** Escalar, pendurar na borda, pular entre paredes.
- **P4** Rebobinar o tempo do próprio ator (alguns segundos), câmera lenta local.
- **P5** Planar, voar, nadar, mergulhar (troca de meio).
- **P6** Teleporte por portal (entra num, sai no outro, preserva velocidade).
- **P7** Empurrar ou puxar caixas, alavancas, interagir com mecanismos.

### 1.5 Sobrevivência, coleta e criação (de Minecraft a Valheim)
- **S1** Cortar árvore, minerar rocha: ferramenta tem tipo e eficiência por material.
- **S2** Pescar: lança anzol com linha, espera mordida, recolhe com tensão.
- **S3** Construir: coloca peça com pré-visualização, validação de encaixe e custo em materiais.
- **S4** Comer e beber: restaura recursos ao longo do tempo, com tempo de uso.
- **S5** Craftar: consome itens, leva tempo, pode ser interrompido.
- **S6** Fogueira e tocha: área persistente que aquece e ilumina.
- **S7** Domar animal (canalizado, chance de sucesso).
- **S8** Plantar e regar.
- **S9** Arco com flechas recuperáveis do chão.

### 1.6 Esportes e corrida (de FIFA a Rocket League)
- **E1** Chutar a bola: força e efeito proporcionais ao tempo segurado e à direção.
- **E2** Passe para companheiro (mira assistida em aliado), cabeceio, carrinho.
- **E3** Turbo do carro: consome recurso, aplica força contínua.
- **E4** Item de corrida: projétil perseguidor que segue a pista, armadilha deixada para trás, escudo.
- **E5** Cesta de basquete: arremesso balístico com chance pela distância.

### 1.7 Heróis e MOBA (de Overwatch a League of Legends)
- **H1** Ultimate carregada por dano causado ou curado.
- **H2** Habilidade que muda conforme o estado (segunda ativação faz outra coisa: "recast").
- **H3** Muro ou barreira invocada que bloqueia projéteis e movimento.
- **H4** Ricochete e projétil que perfura N alvos.
- **H5** Habilidade global (atinge todos os inimigos no mapa).
- **H6** Marca no alvo que outra habilidade consome para um efeito extra.
- **H7** Raio que salta entre alvos (cadeia).
- **H8** Viagem em linha arrastando inimigos (investida).

### 1.8 Furtividade, tática e terror
- **F1** Ficar invisível (sai ao atacar), disfarce.
- **F2** Distração: arremessar objeto que faz barulho e atrai NPCs (usa a audição).
- **F3** Visão térmica, marcar inimigos através de paredes.
- **F4** Lanterna com bateria, isqueiro.
- **F5** Arrombar fechadura (minijogo), hackear.

### 1.9 Natureza, elementos e ambiente
- **N1** Congelar água e criar uma ponte; incendiar grama que se espalha.
- **N2** Raio que encadeia pela água.
- **N3** Vento que empurra corpos e projéteis.
- **N4** Terremoto: área que derruba atores e destrói objetos.
- **N5** Muro de terra que ergue geometria temporária.
- **N6** Druida: área no chão que cura com HoT; raízes que prendem.

---

## 2. Por dimensão (o que o sistema precisa parametrizar)

### 2.1 Como é ativada
Apertar; segurar e soltar (carga com mínimo e máximo); canalizar; alternar ligado/desligado; segunda ativação (recast); combo encadeado; passiva sempre ativa; reação a evento ("ao receber dano", "ao matar", "ao acertar crítico"); automática por IA; contextual (só perto de algo).

### 2.2 Quem pode usar e quando
Cooldown, cooldown global, cooldown compartilhado por tag, cargas, taxa de recarga por atributo. Requisitos e bloqueios por tags de estado (atordoado, silenciado, montado, na água, no ar). Condição sobre atributos (vida < 20%, alvo com marca). Ocupação: exclusiva, simultânea, ou que interrompe outra. Movimento durante a preparação: livre, interrompe, trava, mais lento.

### 2.3 Custos
Um ou vários recursos; em fases diferentes (início, execução, por pulso, ao soltar); com recurso alternativo (fallback); com multiplicador por atributo; em vida, escudo, munição, itens ou vida de outro; geração de recurso (ganha fúria ao acertar); devolução ao cancelar (opcional).

### 2.4 Seleção e mira
Si mesmo; ator escolhido; ponto; direção; nenhum (global); mira assistida; trava de alvo; alvo por cursor em plano ou terreno; última posição conhecida. Filtros: aliado, inimigo, neutro, objeto, vivo, morto, com tag, alvejável, com linha de visão.

### 2.5 Entrega (como chega)
Direta; raio instantâneo (hitscan); projétil reto; balístico com gravidade e arrasto; perseguidor; arremessado com física (quica, rola); preso a corda; varredura de arma ligada a osso e animação; volume que viaja (onda); invocação de entidade; cadeia de saltos; múltiplos disparos com espalhamento. Colisão: para, perfura N, quica N, volta à origem, gruda.

### 2.6 Forma e área
Alvo único, esfera, cone, anel, caixa, linha, cápsula, volume autorado. Máximo de alvos e prioridade de escolha. Oclusão. Âncora: origem, alvo, ponto, impacto, chão projetado. Fixa ou seguindo a âncora (aura).

### 2.7 Tempo e fases
Atraso, duração, pulsos, pulso inicial, armar após atraso, disparar uma vez ou várias, espoleta, término ao cancelar, término ao morrer o autor. Encadeamento: a fase B começa quando A acerta, expira, entra num volume, recebe um evento ou após X segundos.

### 2.8 Efeitos
Dano com componentes (tipos com quantidade ou percentual); cura; alterar recurso ou atributo (somar, multiplicar, substituir, encher); aplicar estado com duração e acúmulo; escudo/absorção; dissipar e roubar efeitos; mover (empurrar, puxar, lançar, teleportar, dash, trocar de lugar); invocar entidade; trocar modelo e conjunto de habilidades (forma); ressuscitar; emitir evento ou ruído; mudar o mundo (destruir, criar geometria, acender fogo); interromper; provocar; conceder ou remover habilidades; resetar cooldowns.

### 2.9 Resultado e reação
O efeito devolve o que realmente aplicou (dano efetivo, overkill), para roubo de vida, ganho de recurso e procs. Eventos de impacto, morte, crítico e bloqueio podem disparar outras habilidades, com limite de profundidade.

### 2.10 Fonte e escala
A habilidade pode vir do personagem, de um item ou arma, de uma forma, de um buff temporário ou de uma montaria. A arma contribui com parâmetros (dano, tipos, cadência, alcance). Modificadores de talentos alteram parâmetros de outras habilidades.

### 2.11 Apresentação
Animação (com eventos que disparam a fase de acerto), efeitos visuais por fase, som, tremor de câmera, indicador no chão, HUD (barra de cast, cooldown, cargas). A simulação não pode depender da apresentação, exceto quando o jogo pedir explicitamente que o golpe siga a animação.

### 2.12 Engine
Mesmo executor para jogador, NPC, MCP e rede. Determinismo e replay. Inspeção completa pelo MCP. Escala (milhares de projéteis, centenas de atores). Extensão por plugin Rust para o que os dados não cobrirem.

---

## 3. Onde estamos

- **Seu sistema do Unreal** já tinha boa parte das dimensões 2.1 a 2.9: ativação Press/HoldRelease/Channel/Toggle, custos por fase com fallback, cooldown global e por tag, estágios encadeados por gatilho (impacto, entrada, expiração, evento), formas (esfera, cone, caixa, anel, linha), viagens (direta, linear, arco, perseguidora, raio) com perfurar, quicar e voltar, disparos múltiplos e cadeias, e ações abertas (efeito, atributo, vital, estado, limpar, mover, invocar, sinal), mais escudo, lentidão, ameaça, provocação, forma e ressurreição.
- **Ignis hoje** cobre o núcleo de RPG (seção 1.2) por dados, mas com entregas e efeitos fechados, sem estágios encadeados e sem física, corpo a corpo, movimento, itens nem formas. Detalhe em [casos-de-uso-vs-ignis.md](ability-use-cases-vs-ignis.md).
- **Não coberto nem pelo Unreal:** corda (M8, P2, S2), balística real (T2), penetração por material (T5), varredura de arma por animação (M1), i-frames e aparo (M4, M5), itens e armas como fonte (2.10), manipulação de tempo (P4), alteração do mundo (N1, N5).
