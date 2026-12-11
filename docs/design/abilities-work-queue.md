# Fila de trabalho das habilidades

Fila viva, em ordem. Cada item fecha como um marco:

1. um commit;
2. PR para a `main`, com merge na hora;
3. atualização do status aqui.

Status: `feito`, `em andamento`, `próximo` ou `na fila`.

A fila terminou em 2026-12-11 com o item 7: os programas são o único sistema de habilidades.

Regra até o item 7 (histórica): **não mexer no sistema antigo de habilidades nem nos NPCs**
(`src/abilities.rs`, `src/ability_policy.rs`, percepção, objetivos, mente, tática). As peças que os NPCs vão precisar são
criadas do lado das habilidades, como dados e consultas, prontas para a migração. Os conceitos vêm de
[npc-ability-concepts.md](npc-ability-concepts.md) (seções §1 a §6).

## Feito

| Marco | Conteúdo | PR |
|---|---|---|
| 1–5 | Influência, programas, ligações e Assemblies, filtro de colisão e persistência, fontes, status, deslocamento e forma | [#12](https://github.com/zerobytes/ignis/pull/12) |
| 6 (item 1) | Slots do jogador, estímulos, ficha de decisão, origem da mira, movimento no cast, interrupção e percepção em status | [#13](https://github.com/zerobytes/ignis/pull/13) |
| 7 (item 2) | Varredura, disparos múltiplos, teleguiado, perfurar, quicar, voltar e estímulos de voo e de impacto | [#14](https://github.com/zerobytes/ignis/pull/14) |
| 8 (item 3) | Passivas, reações e procs com sorteio determinístico, cadeia e orçamento, marcas e listeners de dados | [#15](https://github.com/zerobytes/ignis/pull/15) |
| 9 (item 4) | Curvas, fluxo aleatório por execução (crítico, faixa, dispersão), queda por distância, zona por altura e armadura com penetração | [#16](https://github.com/zerobytes/ignis/pull/16) |
| 10 (item 5.1) | Combos, bloqueio com postura, aparo, esquiva e reação a barra zerada | [#17](https://github.com/zerobytes/ignis/pull/17) |
| 11 (item 5.2) | Cadência, pente e reserva, recarga por `transfer`, recuo e mira por atributos da dispersão | [#18](https://github.com/zerobytes/ignis/pull/18) |
| 12 (item 5.3) | Invocações com dono, lado, duração e limite; holders por template; muros fixos; armadilhas que armam | [#19](https://github.com/zerobytes/ignis/pull/19) |
| 13 (item 5.4) | Campos com tags e regras entre si e com meios: fogo alastra, água apaga, fumaça cega | [#20](https://github.com/zerobytes/ignis/pull/20) |
| 14 (item 5.5) | Gancho, balanço, montaria e soltar; gravidade por status para planar, flutuar e nadar | [#21](https://github.com/zerobytes/ignis/pull/21) |
| 15 (item 5.6) | Itens empilháveis, inventário por pilhas, item equipado como fonte, custo em item, dar e construir | [#22](https://github.com/zerobytes/ignis/pull/22) |
| 16 (item 5.7) | Deixas em eventos de programa (partículas, som, rótulo de animação) e leitura de HUD | [#23](https://github.com/zerobytes/ignis/pull/23) |
| 17 (item 5.8) | Painel Habilidades no editor e edição por entrada pelo MCP (put, remove, check) | [#24](https://github.com/zerobytes/ignis/pull/24) |
| 18 (item 5.9) | Perfil por tick, tetos globais maiores e passivas e corpos sem custo quadrático | [#25](https://github.com/zerobytes/ignis/pull/25) |
| 19 (item 5.10) | Colisor da forma com validação de espaço (programas versão 14) | [#26](https://github.com/zerobytes/ignis/pull/26) |
| 20 (item 6) | Multiplayer com o host como autoridade: intenção `program`, HUD do dono, corpos e formas no quadro | [#27](https://github.com/zerobytes/ignis/pull/27) |
| 21 (item 7.1) | Objetivo `use_program` dos NPCs com a política completa (programas versão 15) | [#28](https://github.com/zerobytes/ignis/pull/28) |
| 22 (item 7.2) | Sensores dos NPCs lendo sons, clarões, marcas e modificadores de percepção dos programas | [#29](https://github.com/zerobytes/ignis/pull/29) |
| 23 (item 7.3) | Mente pontuando objetivos de programa pelos papéis da ficha; tática guardando o alcance dos programas | [#30](https://github.com/zerobytes/ignis/pull/30) |
| 24 (item 7.4) | Reviver, linha de visão, dispel com limite, requisito de barra, lançamento fixo e pose nos programas (versão 16); interações e rotinas nas barras da influência | [#32](https://github.com/zerobytes/ignis/pull/32) |
| 25 (item 7.5) | As 36 cenas antigas e as suítes de passagem em programas; programas de modelos de NPC; recepção `scale` (influência versão 4) | [#34](https://github.com/zerobytes/ignis/pull/34) |
| 26 (item 7.6) | Executor antigo, seus 12 comandos, intenções de rede, formato e docs removidos; protocolo 7, replay 151, checkpoint 5, save portátil 2 | [#35](https://github.com/zerobytes/ignis/pull/35) |

## Fila

### 1. Programas nas mãos do jogador e prontos para a IA — `feito`

Contrato em [programs.md](../programs.md#jogador-percepção-e-decisão--marco-6-versão-3).
Ficou para o item 7: os sensores lendo estímulos e percepção, e o objetivo `use_program`.

**Jogador:**

- ligar programas aos controles (slots ou atalhos por dados, mira pelo cursor e pela câmera já
  existentes, segurar e soltar, cancelar);
- paridade MCP e editor: o mesmo comando do dispatcher.

**Conceitos dos NPCs, do lado das habilidades:**

- **Estímulos** (§1): efeito `stimulus` e campos de portador (`on_launch`, `on_impact`,
  `while_alive`), com som `{raio, anônimo}` e visual `{raio, duração, revela_emissor}`. Os estímulos
  vão para uma fila limitada com cota por fonte e domínio próprio, inspecionável por MCP. Os sensores
  dos NPCs só passam a lê-la na migração (item 7).
- **Ficha de decisão** (§3): uma consulta `programs sheet {actor, program}` que devolve, sem efeitos:
  - alcance, custo e se pode pagar;
  - recarga e cargas;
  - modo de ativação e relação;
  - `role` e `expects` declarados;
  - estimativa por fonte e patches.
- **Requisitos de evidência** declarados (§2), validados e expostos na ficha. Quem os aplica é a
  política do NPC, no item 7.
- **Proveniência da mira** (§2): `aim_observation` na execução, quando quem pede informa a origem
  do ponto.
- **Cast**: `cast_movement` (livre, interrompe acima de uma velocidade, trava), `interruptible` e o
  efeito `interrupt` (§3).
- **Percepção em status** (§5): modificadores declarados de ver, ser visto, ouvir e ser ouvido, e
  meios com tag `bloqueia_visao`. Guardados e inspecionáveis; os sensores os aplicam no item 7.

### 2. Golpe por varredura e projéteis avançados — `feito`

Contrato em [programs.md](../programs.md#golpes-e-projéteis--marco-7-versão-4). Os ossos e os
marcadores de animação ainda não existem na simulação, então a janela do golpe é declarada em
ticks, e o caminho segue um arco, um socket ou um corpo de mecânica.

- Portador `sweep`: um volume ou forma ligada a um osso, ou a um socket, entre dois eventos de
  animação. Entrega uma vez por alvo, com recibo, e combina com as Assemblies (nunchaku já é físico).
- Projéteis:
  - teleguiado (alvo congelado ou ponto, curva limitada);
  - perfurar N alvos;
  - quicar N vezes;
  - voltar ao lançador;
  - disparos múltiplos com abertura;
  - estímulos de voo e de impacto (§1).

### 3. Reações, passivas, procs, marcas e listeners (L6) — `feito`

Contrato em [programs.md](../programs.md#programas-automáticos--marco-8-versão-5). O sorteio dos
procs já é determinístico (hash do tick, do portador, do programa e do evento); o item 4 pode
reaproveitá-lo para valores aleatórios. Os sensores dos NPCs lerem as marcas fica para o item 7.

- Ativação `passive` e `reaction` (ao receber dano, ao aplicar status, ao entrar num meio), com
  orçamento contra laços.
- Procs com chance (precisa do RNG do item 4).
- Marcas: status que revela o portador como evidência rotulada (§5) e que alimenta outros programas.
- Listeners do jogo por dados: "evento X → programa Y" (o `anzol_na_agua`, por exemplo).

### 4. Valores mais ricos — `feito`

Contrato em [programs.md](../programs.md#valores-mais-ricos--marco-9-versão-6). A simulação não
tem hitboxes por parte do corpo: a zona é a altura do acerto no alvo (`hit_height`), e a
influência já tinha o fator de interface `zone`.

- Curvas.
- RNG por execução com semente gravada (crítico, chance, dispersão), replay determinístico.
- Zona por hitbox ou parte do corpo.
- Queda por distância.
- Penetração e armadura como atributos de influência.

### 5. Levantamento restante — `feito`

Sub-itens, cada um vira marco quando chegar a vez:

1. **Corpo a corpo** — `feito` ([programs.md](../programs.md#corpo-a-corpo--marco-10-versão-7)):
   - combos;
   - bloqueio, aparo e i-frames, como status com janela e tags;
   - postura (barra de influência).
2. **Tiro** — `feito` ([programs.md](../programs.md#tiro--marco-11-versão-8)):
   - cadência;
   - pente, recarga e munição (barra ou recurso da fonte);
   - dispersão e recuo (valores com RNG);
   - ADS (status de mira que muda parâmetros).
3. **Invocações, muros e armadilhas** — `feito` ([programs.md](../programs.md#invocações-muros-e-armadilhas--marco-12-versão-9)):
   - portador e efeito `summon` (entidade ou Assembly com dono e duração);
   - armadilhas por gatilho de contato ou meio, com estímulos (§1).
4. **Mundo reativo** — `feito` ([programs.md](../programs.md#mundo-reativo--marco-13-versão-10)): materiais e naturezas reagindo (fogo em grama, água apagando), meios
   alterando percepção (fumaça §5).
5. **Movimento** — `feito` ([programs.md](../programs.md#movimento--marco-14-versão-11)):
   - gancho e balanço (Link com recolher, que já existe);
   - movimento em meio (nado, voo);
   - montaria como fonte (L5).
6. **Itens, inventário e construir** — `feito` ([programs.md](../programs.md#itens-inventário-e-construir--marco-15-versão-12)): objeto como fonte (já há grab), inventário por slots, e
   colocar estruturas.
7. **Apresentação** — `feito` ([programs.md](../programs.md#apresentação--marco-16-versão-13)):
   - eventos de programa para animação, VFX (partículas existentes) e som;
   - HUD: barras, recargas, status.
8. **Painel no editor** — `feito` ([programs.md](../programs.md#painel-no-editor--marco-17)): criar e editar programas, fontes, status e patches, com paridade MCP.
9. **Escala** — `feito` ([programs.md](../programs.md#escala-e-perfil--marco-18)): centenas de execuções e status vivos dentro de orçamento; perfil por tick.
10. **Colisor da forma** — `feito` ([programs.md](../programs.md#colisor-da-forma--marco-19-versão-14)): a metamorfose troca também o colisor, com validação de espaço.

### 6. Multiplayer — `feito` ([programs.md](../programs.md#multiplayer--marco-20))

O host simula execuções, status, slots, movimentos e variantes, e o cliente manda intenções de
slot e recebe o HUD do dono e os corpos e formas no quadro. Ficam para depois: deixas (partículas
e som) no cliente, predição e o planeta.

### 7. Migração das habilidades antigas e da IA dos NPCs — `feito`

Marcos:

- **7.1 — `feito`** ([programs.md](../programs.md#npcs-usando-programas--marco-21)): o objetivo
  `use_program` com a política abaixo.
- **7.2 — `feito`** ([programs.md](../programs.md#sentidos-dos-npcs--marco-22)): sensores lendo
  os estímulos dos programas, as marcas e os modificadores de percepção.
- **7.3 — `feito`** ([programs.md](../programs.md#mente-e-tática-pela-ficha--marco-23)): mente e
  tática pontuando pela ficha.
- **7.4 — `feito`** ([programs.md](../programs.md#o-que-faltava-para-aposentar-as-habilidades-planas--marco-24)):
  o que só o executor antigo fazia passa a existir nos programas (reviver, linha de visão, dispel
  com limite, requisito de barra, lançamento fixo, pose de lançamento) e interações e rotinas
  passam a usar as barras da influência.
- **7.5 — `feito`** ([programs.md](../programs.md#cenas-antigas-convertidas--marco-25)): as 36
  cenas e as suítes que usavam habilidades de passagem passam a usar programas; modelos de NPC
  recebem programas; recepção `scale` da influência para os multiplicadores de dano.
- **7.6 — `feito`** ([programs.md](../programs.md#executor-antigo-removido--marco-26)): removido o
  executor antigo, seus comandos, intenções de rede (com as suítes de rede e de escala que ainda
  falam com ele), formato e docs. Como
  ninguém usa a engine fora daqui, não há conversor permanente nem compatibilidade com cenas
  antigas.

Conteúdo:

- Converter `ability_catalog` e os `grants` planos em programas, fontes e status.
- Objetivo `use_program` nos NPCs com a política completa (§2–§4):
  - evidência;
  - aliados;
  - limiar de vida;
  - dispel por tag;
  - aproximação;
  - território;
  - mira congelada com visão contínua;
  - reservas de apoio.
- Sensores lendo os estímulos dos programas (§1) e os modificadores de percepção (§5).
- Mente e tática pontuando pela ficha de decisão (§3).
- As 36 cenas de exemplo com habilidades planas e as suítes de teste antigas passando pelo caminho
  novo. Só então aposentar o executor antigo.
