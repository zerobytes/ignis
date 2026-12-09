# Arquitetura de habilidades e ações na Ignis

Estado: proposta conceitual para discussão, sem código. Ela parte da [lista de casos de uso](ability-use-cases.md) e do sistema de habilidades do Unreal (`LoS/Abilities`).

## 0. A ideia central

**"Habilidade" não deve ser um subsistema. Ela é uma composição.**

A bola de fogo, a granada, o golpe de espada, o anzol, a lava que queima e a porta que abre são a mesma coisa vista por engenharia. Em cada uma, algo dispara, escolhe onde agir, leva um efeito até lá, resolve esse efeito sobre o estado do mundo e publica o que aconteceu. Se cada uma dessas etapas for uma peça genérica, com contrato próprio e conhecida por todos os sistemas, então o que criamos para habilidades vira alicerce da física, da IA, dos itens, do ambiente e da interface. O caminho inverso também vale.

Por isso a pergunta não é "como fazer um sistema de habilidades flexível". A pergunta é **"qual é o menor vocabulário de peças que, combinadas, descrevem todas as ações de qualquer jogo?"**. Habilidade passa a ser só um dos consumidores desse vocabulário.

Conceitos de engenharia em que a proposta se apoia:

| Conceito | Onde entra |
|---|---|
| Arquitetura em camadas com inversão de dependência | Camadas de cima dependem de contratos das de baixo, nunca o contrário |
| Composição em vez de herança | Uma ação é um grafo de peças, não uma classe "Fireball" |
| Registro de tipos (Strategy + plugins) | Cada tipo de peça é um trait com implementações registradas por nome; as nativas usam o mesmo registro que um jogo usa |
| Compilador: autoria → validação → IR → runtime | JSON é a fonte; o runtime executa uma forma compilada, compacta e indexada |
| Interpretador de programas por dados | O executor interpreta grafos de estágios, como uma máquina virtual pequena |
| Command pattern e transações | Toda mutação passa pelo dispatcher: validar, planejar e só então aplicar |
| Eventos tipados com ordem determinística | Desacoplam quem causa de quem reage, e alimentam o replay |
| Dados orientados a componentes | Estado em tabelas por tipo, não em objetos; sistemas são funções sobre essas tabelas |
| Portas e adaptadores (hexagonal) | A física, a rede e a apresentação são adaptadores atrás de contratos |

## 1. Camadas

Cada camada só conhece as camadas abaixo dela. Uma camada de baixo nunca menciona "habilidade", "arma" ou "jogo".

```
 L6  Jogo ........................ propósito: regras, listeners, conteúdo
 L5  Fontes e progressão ......... personagem, item, arma, forma, talento, montaria
 L4  Programas ................... grafo de estágios: habilidade, uso de item, interação, perigo, IA
 L3  Núcleo de gameplay .......... atributos, recursos, modificadores, estados, efeitos, condições
 L2  Mecanismos .................. corpos, trajetórias, corda, meios, formas e consultas, movimento
 L1  Fundação .................... tempo fixo, identidade, quantidades, tags, eventos, comandos, RNG
```

| Camada | Responsabilidade | Não pode |
|---|---|---|
| **L1 Fundação** | Relógio fixo de 60 Hz, IDs com geração, quantidades inteiras com escala, registro de tags, fila de eventos, dispatcher de comandos, RNG com semente por execução, registro de tipos | Conhecer qualquer conceito de gameplay |
| **L2 Mecanismos** | Simulação física e espacial: corpos, trajetórias, corda, meios (água, ar), formas e consultas espaciais, deslocamento de atores | Saber o que é dano ou de quem é a culpa |
| **L3 Núcleo de gameplay** | Estado numérico e semântico dos atores: atributos, recursos, modificadores, estados com duração, efeitos que alteram esse estado | Saber como algo chegou até o alvo |
| **L4 Programas** | Orquestrar no tempo: quando disparar, onde agir, qual transporte usar, quais efeitos aplicar, o que fazer em seguida | Implementar física ou fórmulas por conta própria |
| **L5 Fontes** | De onde vem a capacidade de agir e quais parâmetros ela traz: a arma traz dano e cadência, a forma de urso troca o conjunto de programas | Executar algo; ela só concede e parametriza |
| **L6 Jogo** | O propósito: "o peixe mordeu", "o gol vale 1 ponto" | Contornar as camadas (toda mudança passa por comandos) |

O ponto chave é que **L2 e L3 são independentes entre si**. O efeito "dano" não sabe que veio de um projétil, e o projétil não sabe que carrega dano. Quem conecta os dois é L4. É isso que deixa o mesmo corpo lançado servir à granada, à bola de futebol e ao anzol, e o mesmo efeito de dano servir à espada, à lava e à queda.

## 2. Vocabulário de peças

Cada peça é um **tipo registrável**: tem nome, esquema de parâmetros, validação, compilação e execução. As peças nativas são implementações registradas como qualquer plugin.

### L1 Fundação

| Peça | O que é | Reutilizada por |
|---|---|---|
| **Quantity** | Inteiro com escala e unidade (pontos de vida, metros, ticks) | Tudo que é numérico e precisa de determinismo |
| **Tag** | Identificador registrado e hierárquico (`dano.fogo`, `estado.atordoado`) | Filtros, imunidades, cooldowns compartilhados, IA, interface, áudio |
| **Clock / Schedule** | Agenda de pulsos no tempo de simulação | DoT, canal, recarga de cargas, crescimento de planta, criação de item |
| **Event** | Fato tipado e imutável publicado numa fila ordenada | Reações, procs, IA (percepção), interface, listeners do jogo, replay |
| **Command** | Pedido de mutação validado e transacional | MCP, jogador, NPC, rede, listeners do jogo |
| **Context** | Envelope que viaja pelo pipeline: fonte, alvo, ponto, direção, magnitude, carga, tags, execução de origem | Todas as peças de L4 |

### L2 Mecanismos

| Peça | O que é | Reutilizada por |
|---|---|---|
| **Shape** | Geometria abstrata: esfera, cápsula, caixa, cone, anel, linha, malha | Área de efeito, visão do NPC, gatilho, colisão de arma, audição, seleção no editor |
| **Query** | Shape mais filtro mais ordenação mais limite, aplicada ao mundo num instante | Alvos de área, sensores de IA, "objetos alcançáveis" para interação, mira assistida |
| **Trajectory** | Lei de movimento: reta, balística com arrasto, perseguição, curva, ligada a osso, raio instantâneo | Projéteis, pulo do NPC, câmera, bola, peças arremessadas |
| **Body** | Corpo físico: ponto analítico ou corpo rígido, com massa, atrito, quique | Granada, pedra, bola, carro, cadáver ragdoll |
| **Anchor** | Um ponto onde algo pode se prender: ponto de um corpo, osso, ponto do mundo, ou posição ao longo de um Link (fixa ou deslizante) | Todas as ligações, encaixes de itens na mão, câmera presa a um osso |
| **Link** | Restrição entre duas âncoras. A família é parametrizada: distância (mín/máx), elasticidade, flexão, torção, limites de ângulo, eixo de dobradiça, mola, deslizamento, ruptura, recolher. Corda, corrente, haste rígida, dobradiça, mola e solda são valores de parâmetro, não tipos | Nunchaku, mangual, kusarigama, chicote, anzol, gancho, porta, ponte, reboque, ragdoll, cipó |
| **Assembly** | Grafo de corpos ligados por Links, autorado como um objeto só e instanciado inteiro | Armas articuladas, veículos com reboque, vara de pesca completa, personagens, móveis, plantas |
| **Medium** | Volume com propriedades físicas e tags: água, lama, vento | Flutuar, nadar, lentidão em lama, desvio de projétil por vento |
| **Displacement** | Mover um ator: impulso, dash, teleporte, puxar até um ponto, trocar de lugar | Habilidades de movimento, empurrão de explosão, armadilhas, plataformas |
| **Contact** | Resultado físico de um toque: quem, onde, normal, velocidade, material | Impacto de projétil, golpe de espada, dano de queda, som de passo |

### L3 Núcleo de gameplay

| Peça | O que é | Reutilizada por |
|---|---|---|
| **Attribute** | Valor nomeado por entidade, com base mais contribuições | Velocidade, dano causado, resistência, alcance, cadência, tamanho |
| **Modifier** | Contribuição a um atributo: somar, multiplicar, substituir; com filtro por tags e prioridade | Buff, equipamento, talento, terreno, clima, dificuldade |
| **Resource** | Atributo com saldo, capacidade e regeneração | Vida, mana, fúria, munição, combustível, stamina, durabilidade, fome |
| **Status** | Pacote temporário de modificadores, tags e agendas, com regra de acúmulo | Buff, debuff, DoT, HoT, atordoar, invisível, montado, forma de urso |
| **Effect** | Operação atômica sobre L3 ou L2 que devolve um resultado medido | Dano, cura, alterar recurso, aplicar status, dissipar, deslocar, invocar, emitir evento |
| **Condition** | Predicado puro sobre o contexto | Requisitos, gatilhos, filtros, IA, interface (botão desabilitado) |
| **Value** | Parâmetro que pode ser literal, leitura de atributo, curva ou expressão do contexto | Todos os números de todas as peças |

**Value** é a peça que mais gera reuso de parâmetros. O dano do golpe não é `40`, é `arma.dano × carga × (1 + força/100)`. Assim, a arma (L5) fornece o número, o talento modifica, e o programa (L4) continua o mesmo.

Dano, cura e qualquer alteração de barra seguem o [pipeline de influência](influence-pipeline.md), que funciona tanto para habilidades quanto para interações físicas entre objetos.

**Effect devolve o que realmente aplicou** (dano efetivo, excedente, bloqueado). Roubo de vida, geração de fúria e procs leem esse resultado. Eles nunca recalculam o pedido.

### L4 Programas

| Peça | O que é |
|---|---|
| **Program** | Definição imutável: grafo de estágios, custos, cooldowns, requisitos, modo de ativação |
| **Stage** | Nó do grafo: um gatilho que o inicia, uma seleção, um transporte, uma lista de efeitos e os próximos estágios |
| **Trigger** | O que inicia um estágio: início, soltar, pulso, contato, entrar ou sair de um meio, expirar, evento, condição |
| **Selector** | Como escolher onde agir: si mesmo, alvo, ponto, direção, Query, herdado do estágio anterior |
| **Carrier** | Como o efeito chega: instantâneo, raio, corpo com trajetória, corda, varredura ligada à animação, volume persistente, invocação |
| **Activation** | Política de entrada: apertar, segurar e soltar, canalizar, alternar, recast, combo, passiva, reação a evento |
| **Execution** | Instância viva de um programa: estado, relógios, estágios ativos, recibos |
| **Budget** | Limites de profundidade, estágios simultâneos e efeitos por tick, para cadeias nunca serem infinitas |

O **Carrier** é a ponte entre L4 e L2. Um Carrier "corpo" usa Body e Trajectory, e o corpo lançado pode ser uma Assembly inteira (a ponta e a corrente de uma kusarigama). Um Carrier "volume" usa Shape, Query e Clock. O programa nunca toca a física diretamente.

### L5 Fontes

| Peça | O que é |
|---|---|
| **Grant** | Concessão de um programa a uma entidade num slot, com origem rastreável |
| **Source** | Quem concede: personagem, item equipado, forma, status, montaria, zona |
| **Loadout** | Conjunto ativo de grants. Trocar de arma ou de forma troca o loadout |
| **Parameter set** | Valores que a fonte injeta nos Values do programa (dano, tipos, cadência, alcance da arma) |
| **Patch** | Talento ou modificador de programa: altera parâmetros ou estágios de outro programa de forma declarada |

## 3. Pipeline comum

Toda ação de qualquer sistema passa pelo mesmo pipeline:

```
Trigger → Condition → Cost (reserva) → Select → Carry → Resolve (Effects) → Outcome → Events
   ↑                                                                                   │
   └────────────────────────────── outros estágios e programas ────────────────────────┘
```

1. **Trigger.** Algo pede: input, IA, evento, contato, relógio.
2. **Condition.** Predicados puros sobre o contexto. Falhar não muda nada.
3. **Cost.** Valida e reserva os recursos. A cobrança acontece na fase autorada.
4. **Select.** Resolve onde agir e produz alvos ou um ponto.
5. **Carry.** Leva o contexto até lá, podendo levar tempo e gerar contatos.
6. **Resolve.** Executa os efeitos como uma transação por destinatário.
7. **Outcome.** Registra o que foi aplicado de fato.
8. **Events.** Publica fatos que podem disparar outros estágios, dentro do Budget.

Consumidores desse pipeline, além das habilidades:

| Consumidor | Exemplo | Peças que usa |
|---|---|---|
| Ambiente | Lava, espinhos, gás tóxico | Medium ou Shape + Clock + Effect, sem Source |
| Interação | Abrir porta, puxar alavanca | Query de alcance + Condition + Effect de estado |
| Itens consumíveis | Poção, comida | Program com Activation de canal + Effect |
| Veículos | Turbo, buzina | Resource + Displacement + Event |
| IA | "Usar habilidade 2 se aliado < 30%" | Condition + Query, as mesmas das habilidades |
| Física pura | Dano de queda, colisão de carro | Contact → Effect de dano |
| Interface | Botão desabilitado, barra de cooldown | Condition e Execution, só leitura |

## 4. Matriz de reuso

Cada peça é criada uma vez e usada por vários sistemas.

| Peça | Habilidades | IA | Itens | Ambiente | Física | Interface | Editor |
|---|:-:|:-:|:-:|:-:|:-:|:-:|:-:|
| Shape / Query | ● | ● (sensores) | ● | ● | ● | | ● (seleção) |
| Trajectory / Body | ● | ● (pulo) | ● (arremesso) | | ● | | ● (prévia) |
| Anchor / Link / Assembly | ● | ● (ragdoll) | ● (armas, vara) | ● (ponte, porta) | ● | | ● (montagem) |
| Medium | ● | ● (nado) | | ● | ● | | |
| Attribute / Modifier | ● | ● (traços) | ● | ● (clima) | ● (massa, atrito) | ● | |
| Resource | ● | ● (necessidades) | ● (munição) | | | ● | |
| Status | ● | ● (medo) | ● | ● | | ● | |
| Effect | ● | ● | ● | ● | ● (queda) | | |
| Condition | ● | ● | ● | ● | | ● | ● (validação) |
| Event | ● | ● (percepção) | ● | ● | ● | ● | ● |
| Clock / Schedule | ● | ● (rotinas) | ● (craft) | ● (plantas) | | ● | |

## 5. Casos da lista compostos com as peças

| Caso | Composição |
|---|---|
| **R1** Bola de fogo | Activation apertar, cast de 2 s → Stage A: Carrier corpo (Trajectory reta, 8 m/s) → no contato, Stage B: Query esfera 3 m → Effects: dano `fogo` e Status queimadura (Clock 1 s × 5) |
| **T2** Tiro 7,62 | Activation apertar com cadência → Carrier corpo ponto (balística, 850 m/s, arrasto) → no contato: dano por Value `arma.dano × zona_do_corpo × queda_por_distância` |
| **T9** Granada | Activation segurar e soltar (carga = força) → Carrier corpo rígido (quica) → Trigger espoleta 3 s → Query esfera → dano mais Displacement impulso |
| **M1** Espada | Activation apertar, combo de 3 → Carrier varredura ligada ao osso da lâmina entre dois eventos da animação → por Contact: dano com Value da arma, uma vez por alvo |
| Nunchaku | Assembly: bastão A + Link (corrente, 0,3 m, sem elasticidade) + bastão B. Um Anchor prende o bastão A à mão. O golpe é um Contact do bastão B, que balança pela física e não por uma animação |
| **M8** Kusarigama | Carrier corpo (Assembly: lâmina + Link corrente 6 m, outra ponta ancorada na mão) → no contato: dano + Stage "puxar": Displacement puxar alvo até a origem; ou, se o contato foi com terreno, puxar a si mesmo |
| **S2** Pescar | Assembly vara (Link flexível) + linha (Link 30 m, recolher) + boia (Anchor deslizante a 1 m) + anzol; Carrier lança o anzol → Trigger entrou em Medium `água` → Event `anzol_na_água` (o jogo decide quando o peixe morde) → Activation recast: recolher |
| **R21** Teleporte | Selector ponto com Query de chão válido → Effect Displacement teleporte |
| **R22** Metamorfose | Effect aplica Status "forma de urso": modificadores, troca de modelo e troca de Loadout enquanto durar |
| **N6** Druida | Selector ponto → Carrier volume persistente (Shape esfera, Clock 1 s × 8) → por pulso: cura em aliados |
| **R15** Roubo de vida | Effect dano → Outcome `dano_aplicado` → Effect cura na fonte com Value `outcome × 0,2` |
| **E1** Chute | Activation segurar e soltar → Effect Displacement impulso na bola (Body), direção da mira, força pela carga |
| Lava (ambiente) | Medium `lava` com Clock 0,5 s → Effect dano `fogo` em quem estiver dentro. Nenhuma "habilidade" envolvida |

Todos esses casos usam as mesmas peças. Nenhum precisa de código próprio na engine.

## 6. Modelo de dados e execução

- **Autoria:** documentos JSON versionados por tipo de peça, cada um com o próprio esquema e versão (não uma versão global da cena).
- **Compilação:** valida referências, resolve tags e IDs para índices, achata o grafo de estágios num IR compacto e calcula os budgets. Erros aparecem aqui, antes de mutar qualquer estado.
- **Runtime:** tabelas por tipo (atributos, status, execuções, corpos). Sistemas rodam em ordem fixa por tick, e cada fase lê um snapshot e escreve por comandos. Eventos saem numa fila ordenada por (tick, fase, ID).
- **Transação:** cada Resolve monta um plano, valida e aplica tudo ou nada. Isso já existe na Ignis e continua.
- **Determinismo:** RNG por execução com semente registrada, ordem estável, inteiros nos recursos. O replay guarda só as entradas.
- **Extensão:** um plugin Rust registra novos tipos de qualquer peça (Effect, Carrier, Shape, Trajectory, Condition, Trigger, Value). O esquema MCP e o editor se montam a partir do registro.

## 7. Relação com o que já existe

| Peça | Unreal (`LoS/Abilities`) | Ignis hoje |
|---|---|---|
| Program / Stage / Trigger | Program, Stage, Trigger (12 tipos), NextStages | Definição plana, sem estágios |
| Activation | Press, HoldRelease, Channel, Toggle | Cast e canal |
| Selector / Query / Shape | Selection, Query com 6 formas | Self, ator, espacial; área esférica |
| Carrier / Trajectory | Travel: Direct, Linear, Arc, Homing, Ray, com perfurar, quicar, voltar, disparos múltiplos, cadeia | Direto e projétil reto; corpo, corda e meios existem só em `mechanics` |
| Effect | Ações abertas: efeito, atributo, vital, estado, limpar, mover, invocar, sinal | Enum fechado com 9 variantes |
| Attribute / Modifier / Status | GAS | Registro de atributos, buffs, agendas periódicas |
| Value | Escala por carga e magnitude recebida | Literais |
| Source / Loadout / Patch | Loadout e equipamento em outra pasta | Só grants por ator |
| Event | Tags de evento, Signal | Recibos e eventos de `mechanics`, sem ligação entre eles |
| Budget | MaxStageActivations, profundidade | Limites fixos por recurso |

O seu sistema do Unreal já tinha o desenho certo de L4. O que esta proposta acrescenta: separar L2 e L3 como alicerce compartilhado por todos os sistemas, a peça Value, as Fontes em L5 e o registro de tipos como único caminho de extensão.

## 8. Decisões em aberto

1. **Granularidade do Stage.** Grafo livre de estágios (como no Unreal) ou uma sequência com ramos limitados? O grafo é mais expressivo, a sequência é mais fácil de inspecionar e de gerar por IA.
2. **Linguagem do Value.** Expressões livres (uma mini linguagem) ou um conjunto fechado de operações (somar, multiplicar, curva, ler atributo)?
3. **Status versus Effect.** O Status é um Effect com duração ou uma peça própria? A proposta trata como peça própria, porque IA, interface e dissipar consultam o Status diretamente.
4. **Armazenamento de componentes.** Abrir o `struct Entity` fixo agora (tabelas por tipo registradas por plugin) ou depois da primeira prova?
5. **Migração.** Reescrever o executor atual sobre as peças, ou envolvê-lo como implementação inicial de algumas delas e migrar aos poucos?
