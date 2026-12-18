# O que acontece com cada pá de terra na Ignis

Revisão técnica de 16/12/2026 sobre `bucket-edge` em `2727abb7`. Os arquivos de
`earthwork`, extração em `engine_granular` e solver granular coincidem com a
referência local `origin/main` em `ecb561eb`. Em `massif.rs` a diferença é
um campo de LOD. As observações da revisão descrevem essa base histórica.
O [primeiro incremento](#primeiro-incremento) registra as correções posteriores.

**Conclusão.** Preservaria as colunas, a água rasa, a representação volumétrica
de rocha e os dois tipos de partículas. O primeiro objetivo é poder responder,
depois de qualquer movimento, onde estão cada quilo de sólido e cada litro
de água, e qual esforço permitiu deslocá-los. A dificuldade principal aparece
quando o material passa de uma representação para outra.

O [adendo de arquitetura](#adendo-de-arquitetura) detalha as regras de
ocorrência, a independência entre aparência e corte, o custo medido com a
escavadeira articulada e a meta de 25–30 FPS para o mundo integrado.

## Evidência direta

Usei o executável release já disponível no checkout, via MCP sem janela, em uma
sessão descartável. Identificador de build informado por `inspect` terminado em
`8d92e2d8b1fb3d89`. Não recompilei nem verifiquei a correspondência binária
com o commit. As ferramentas abaixo foram fixadas a um corpo da cena padrão
com deslocamento local, para isolar a transferência. Os volumes são os
informados pelo motor. A medição posterior com a máquina articulada aparece
no [orçamento conjunto](#orçamento-conjunto-no-macbook).

| Situação | Observação | Consequência |
| --- | --- | --- |
| Duas bacias em uma grade 10 × 6, células de 0,5 m, bordas fechadas, sem evaporação | A segunda estava seca após 120 passos. Abri um canal de quatro células, retirando 0,5 m³. Após mais 600 passos a profundidade amostrada na segunda chegou a 9,43 cm. Total de 600 L na leitura, arredondada ao litro. | O canal altera o escoamento durante o jogo. Essa leitura não mede vazão real, equilíbrio final ou erro abaixo de um litro. |
| Célula de 10 cm com 2 L, profundidade de 20 cm, área fechada, sem evaporação. Cavidade de 16 cm de lado, raio de grão de 8 cm | Em um passo o total superficial caiu de 2 L para zero. Nenhum grão criado, zero água nos poros. Sem ferramenta os mesmos 2 L permaneceram. | A retirada parcial desaparece quando não completa um grão de 4,096 L. |
| Niveladora em terreno de 4 m³, sem depressão para preencher, `min_speed=0` | Após um passo restaram 3,5 m³, sem carga nem grãos. | O excedente de 0,5 m³ ficou sem destino. |
| Escavação simples por forma, sem grãos, capacidade de 0,1 m³ | Um único passo carregou 0,5 m³. Duas ações `unload` da mesma ferramenta para destinos distintos no mesmo lote depositaram 0,5 m³ cada. O terreno passou de 4 para 3,5 e terminou em 4,5 m³ com a ferramenta vazia. | Capacidade excedida e carga duplicada. São dois problemas independentes. |
| Fratura de 1 m³ de camada de rocha com densidade de 2.600 kg/m³, destino a 2.000 kg/m³ e expansão de 1,5 | A cena aceitou os parâmetros e gerou 1,5 m³ de fragmentos na coluna. | Pelas densidades declaradas, 2.600 kg viraram 3.000 kg. É uma inconsistência permitida pela configuração, não uma medição de força nem uma extração de maciço. |

## Primeiro incremento

O [contrato de terraplenagem](earthwork.md#accounting-for-material-and-water)
explica o estoque do editor e do MCP. A soma é feita sob demanda. Durante o
passo, a ferramenta reserva espaço local, corta só o que cabe e mantém a
fração de cada material com sua água. A simulação continua em precisão
simples. A soma em precisão dupla permite medir a deriva que antes ficava
oculta pelo arredondamento ao litro.

Inspeção manual por MCP no Mac, em release intermediário `9d328d5045d449bf`,
sem janela. Repeti os casos da tabela com os seguintes resultados.

| Operação | Resultado observado |
| --- | --- |
| Retirada de água | Com 2 L ficaram 1,999999994 L na superfície. Após acrescentar 6 L, um grão levou 4,096 L e sobraram 3,904 L no terreno. |
| Nivelamento | A lâmina deixou alturas de 0,5 e 1,5 m nas duas colunas envolvidas. O estoque permaneceu em 4 m³. |
| Carga e lote recusado | A pá de 100 L levou 100 L. Um lote com descarga seguida de um despejo acima do limite de grãos foi recusado, preservando carga e terreno. Duas descargas válidas no mesmo lote devolveram 100 L e depois zero. Total final de 4 m³. |
| Fratura | Dos 10.400 kg iniciais, restaram 7.800 kg intactos e 2.599,999905 kg em 1,3 m³ de fragmentos. Desvio de 0,095 g, cerca de 9,2 × 10⁻⁹ do total. |
| Depósito fora do centro | Um disco de raio 5 cm sobre uma célula de 1 m acrescentou 250 L como nona camada. As oito anteriores conservaram material e espessura após gravar a edição na cena. |
| Canal | A segunda bacia atingiu 9,43 cm no ponto inspecionado. O estoque final foi de 599,999813 L para 600 L solicitados, desvio de 0,187 mL ou 3,1 × 10⁻⁷. |
| Erosão com dois materiais | Em uma grade 10 × 6 fechada com dois aportes de 1 m³ de água, havia 11,342 L e 1,465 L dos dois sólidos em suspensão após 120 passos. Após 1.120 passos e gravação do terreno, a massa seca caiu cerca de 22,7 g em 39.500 kg (5,7 × 10⁻⁷). |

**Release final do incremento, `d28e3a6c37ae72a0`.** Repeti retirada de água,
nivelamento, carga, recusa do lote, descarga, fratura e canal com os mesmos
resultados. Na [cena da escavadeira](#orçamento-conjunto-no-macbook) o
checkpoint e o save portátil recuperaram os 73 grãos em carga no passo 1.936
e o mesmo inventário, incluindo 0,579 L de argila com 0,174 L de água e
3,437 L de terra na ferramenta. A descarga explícita devolveu a água da
fração ao chão. Depois de restaurar o portátil, transportei água do lago
até o buraco em três viagens. O ponto (1,615 m, −9,159 m) começou seco e
registrou 5,32 cm, 8,85 cm e 10,63 cm após as descargas.

No passo 6.146, a diferença em relação à cena inicial foi de +0,979 mL em
14.000 L de água (7,0 × 10⁻⁸) e +2,88 g em 4.755.663 kg secos (6,1 × 10⁻¹⁰).
A conta inclui 13 grãos de solo ainda ativos e a fração na ferramenta.
As capturas Metal de 960 × 540 mostram grãos esféricos na queda e contornos
da grade na água rasa. A aparência ainda é de protótipo.

| Movimento em solo seco | Passos | Terraplenagem média / pico (ms) | Simulação média / pico (ms) |
| --- | ---: | ---: | ---: |
| Alinhar | 150 | 0,11 / 0,38 | 0,39 / 1,16 |
| Baixar a lança | 150 | 0,10 / 0,55 | 0,36 / 1,39 |
| Puxar e fechar a concha | 180 | 0,56 / 1,06 | 0,87 / 1,68 |
| Reposicionar e levantar | 180 | 1,05 / 3,67 | 1,28 / 4,58 |

Uma passagem por MCP sem janela, com 99 grãos ao levantar, 98 em carga.
O pico da terraplenagem na elevação ficou acima dos 2,92 ms da revisão.
O instante de início da máquina, a trajetória e a quantidade transportada
podem variar. As capturas ocorreram fora dessas medições. A meta de tempo
por quadro com a cena integrada continua pendente.

**Limites.** Uma fração aguarda completar um grão ou uma descarga explícita.
Ainda falta simular sua saída pela boca e sua reação no implemento. A
umidade do chão continua sendo um indicador, sem reservatório subterrâneo.
Na confluência de sedimentos diferentes, a menor contribuição se deposita
antes de continuar o transporte, com dependência da ordem dos fluxos.
Não há ainda um balanço acumulado de entradas e saídas externas, nem um
estoque compartilhado com pedras rígidas antes da absorção. A reserva do lote
cobre limites espaciais, grãos e cargas. Os limites de persistência e a
gravação da cena após uma edição são uma etapa separada.

## Por onde passa a matéria

**Superfície e relevo.** O [Terrain Workshop](../src/terrain_workshop.rs#L262)
processa transporte e drenagem na geração. A [publicação volumétrica](../src/engine.rs#L3891)
produz malha e colisão opcional em pausa. O [solo editável](../src/earthwork.rs#L1138)
usa uma altura superior sobre piso fixo, até oito camadas por coluna, quatro
áreas de até 512² células, de 0,1 a 4 m. A 10 cm são 51,2 m por lado.
Permite valas, aterros e taludes. A mesma coluna não representa o teto e o
piso de uma galeria. Gerar uma montanha com cavidades não torna seu interior
escavável pela concha.

**Corte e carga.** O [passo da simulação](../src/physics.rs#L2019) trabalha o
terreno antes de resolver os corpos. A [força](../src/physics/earthwork.rs#L622)
soma impulsos de contato anteriores com o solo, sem separar dentes. A
[concha](../src/physics/earthwork_loose.rs#L394) amostra a parte inferior dos
colisores com margem de uma célula e corta até 2,5 cm abaixo dela se houver
pressão suficiente. A resistência é consultada no centro da cavidade.
A [lâmina](../src/physics/earthwork_loose.rs#L463) acrescenta um corte ao avançar
mais de 2 cm/s, mesmo quando a pressão foi insuficiente. A
[dureza por camada](../src/earthwork.rs#L1208) ainda pode barrar os dois caminhos.
O quadrilátero se baseia na velocidade do meio do gume projetada em XZ.
Ao girar a concha, as extremidades descrevem arcos diferentes. Um dente fino
pode passar entre centros de células ou mobilizar uma coluna inteira.

O [trabalho de corte](../src/physics/earthwork_loose.rs#L567) é cobrado depois
da remoção, como impulso limitado pela velocidade linear. Com a concha girando
e o centro de massa quase parado, a lâmina pode cortar sem a reação de torque
correspondente. Já os [grãos apoiados](../src/physics/earthwork_loose.rs#L184)
devolvem impulsos no ponto de contato. São contribuições físicas distintas.
A cavidade para criar e reter grãos é uma [caixa](../src/physics/earthwork_loose.rs#L796),
mesmo para esfera ou cilindro. Os colisores reais continuam limitando o movimento.

**Transações.** Em [act_earthwork](../src/physics/earthwork.rs#L230), todas
as descargas leem a carga inicial antes de qualquer baixa. Só oito materiais
seguem para o depósito e a carga inteira é zerada antes do resultado. Um erro
tardio, como falta de espaço em `spill`, pode ocorrer depois de outra mutação.
Em [work_tools](../src/physics/earthwork.rs#L698), a capacidade simples só é
verificada antes do corte. Somente `Dig` recolhe a sobra. [Level](../src/earthwork.rs#L1809)
devolve o solo excedente, que o corpo descarta. Quando tudo é redistribuído
internamente, o trabalho calculado sobre a sobra é zero apesar do corte.
Na [via de grãos](../src/physics/earthwork_loose.rs#L493), a última coluna
pode exceder o espaço restante. O saldo fica na carga abstrata e a criação de
solo não verifica a capacidade global que limita água e `spill`.

**Água e lama.** O [fluxo entre quatro vizinhos](../src/earthwork/water.rs#L368)
responde à altura de terreno mais água. Há fontes, drenos, uma película
residual de 1 mm, erosão e sedimentação. A água age sobre corpos por empuxo
e arrasto. O fluxo da grade ignora o volume imerso de uma pedra ou da
carcaça da máquina. A [coleta](../src/physics/earthwork_loose.rs#L578) chama
[take_water](../src/earthwork.rs#L1484), que já debita o disponível antes da
comparação com 99,9% do grão. A cavidade submersa recebe água sem consultar
se há passagem pela boca.

A [umidade da coluna](../src/earthwork/loose.rs#L325) se propaga por vizinhança
sem debitar água. O solo removido recebe a umidade média do corte e
[retira água](../src/physics/earthwork_loose.rs#L506) sob a posição de criação
na concha, que pode ser outra coluna. O [contato posterior](../src/earthwork/loose.rs#L615)
altera umidade sem preencher o reservatório de poros. A
[massa dinâmica](../src/earthwork/loose.rs#L394) ignora esse reservatório.
Ao [assentar](../src/physics/earthwork_loose.rs#L260), toda a água interna
retorna à superfície. A umidade muda o atrito do grão, mas o
[contato do veículo](../src/physics/mechanics_collision.rs#L56) e o
[repouso da encosta](../src/earthwork.rs#L1934) usam propriedades fixas do material.

**Identidade da rocha.** [Extrair](../src/massif.rs#L1904) já considera juntas
na geometria, tipos internos, blocos serrados, fragmentos e perda local de
conexão. [BreakMassif](../src/engine_granular.rs#L155) exige pausa, limita
a receita a 256 cortes e substitui a cena. A fragmentação por Voronoi ou
serra responde à região solicitada, sem calcular ruptura por esforço do dente.
O [relatório de extração](../src/engine_granular.rs#L349) soma volumes
amostrados. A pedra simulada usa o [volume do molde](../src/granular/solver.rs#L414),
também usado na [absorção](../src/physics/earthwork.rs#L884) com expansão.
Eles podem divergir. O mesmo risco existe na [fratura de camada](../src/earthwork.rs#L1873).
Quando faltam camadas, [squeeze](../src/earthwork.rs#L1188) atribui a espessura
mais fina a um vizinho. A [suspensão](../src/earthwork/water.rs#L624) retém
um único tipo por célula. Preservar o volume total pode esconder mudança de
composição, especialmente grave em mineração.

**Continuidade.** As [pedras convexas](../src/physics/granular.rs#L109)
reagem aos corpos e podem dormir ou ficar ancoradas. Os grãos de solo consultam
[colisores Rapier](../src/physics/earthwork_loose.rs#L110) e outros grãos.
Falta contato direto entre as duas populações. A retirada do solo não transmite
automaticamente a perda de apoio a todas as pedras ancoradas. A
[persistência de earthwork](../src/physics/earthwork.rs#L368) inclui grãos e
ferramentas. Com um documento granular ativo, o [serviço](../src/service.rs#L611)
recusa checkpoint, save portátil e multiplayer. O modo planetário também tem
restrições. Salvar o estado de uma obra mista é requisito inicial.

## Como chegar a uma obra contínua

Proposta de evolução do [plano de mundo editável](editable-world-roadmap.md).
Cada etapa deve produzir uma capacidade utilizável pelos jogos offline.

### 1. Conservar matéria nas operações que já existem

Começar pelas transferências entre coluna, carga, grão, pedra, depósito,
suspensão e água livre. Toda retirada precisa de um destino com espaço reservado.
Calcular os efeitos do lote em ordem sobre o estado provisório das células e
cargas afetadas. Publicá-los juntos quando couberem. Para uma ferramenta em
movimento, limitar o corte ao que pode ser recebido ou desviado. O restante
continua no lugar ou forma uma leira à frente da lâmina.

- Guardar massa seca por material, massa de água e volume de vazios. Uma
  carga de 1 m³ a 1.800 kg/m³ secos pode ocupar 1,2 m³ depois de solta.
  Continua com 1.800 kg secos, agora a 1.500 kg/m³. Se levar 100 L de água
  a 1.000 kg/m³ dentro dos poros, a máquina sustenta 1.900 kg de carga.
- Separar a quantidade física da forma de colisão. Um grão representa uma
  parcela com massa, composição, umidade e velocidade. Frações pequenas podem
  ficar na origem ou em um saldo real da ferramenta, com peso e posição.
  Contabilizar o peso de cada grão uma única vez ao calcular a reação.
- Declarar entradas e saídas externas como chuva, fonte, evaporação,
  bombeamento, descarte e importação autoral. Distinguir a edição livre no
  editor das operações físicas durante a partida. Não permitir que uma
  simplificação de camadas ou de partículas troque o material de origem.
- Mostrar no MCP e no editor, antes do arredondamento, a diferença entre
  estoque final e inicial descontado o fluxo externo, por substância e região.
  Medir trabalho do corte bruto separadamente do saldo transportado. Persistir
  também reservas, pedras, misturas e transferências em andamento.

**Critério de avanço.** Os casos acima fecham os balanços. Uma descarga
repetida não transfere novamente a mesma carga, uma transação recusada não
altera a cena e salvar com a concha cheia preserva cada parcela. Publicar
erro numérico absoluto e relativo, incluindo o acumulado de muitas viagens.

### 2. Fazer o terreno limitar a máquina

Separar no implemento os dentes, o gume, o dorso, as laterais, a cavidade e
as aberturas. Guardar as poses anterior e atual e varrer cada região de corte
no movimento rígido, subdividindo arcos conforme a resolução local. Medir
cobertura parcial por célula e camada. O dorso comprime e empurra. As laterais
confinam. A boca só recebe material que pode atravessá-la.

Para cada faixa do gume, estimar a cunha de solo mobilizada à frente dela
com base em profundidade, largura, ângulo de ataque, peso, coesão, atrito
interno, compactação e água. Usar as pressões configuráveis atuais como
aproximação inicial calibrável. Resolver a reação nos pontos de contato junto
às restrições dos motores e articulações. Contabilizar potência disponível,
tração, gravidade e energia cinética da máquina. O trabalho no contato depende
da velocidade **no dente**, inclusive quando só há rotação. Uma reação lateral
gera torque sobre o braço. Confirmar o corte apenas pelo avanço admissível e
transferir o momento à carga. Se o material resistir, a máquina pode parar,
patinar, levantar um apoio ou desviar.

Esse acoplamento entre solo em repouso, partículas locais e reação agregada
sobre o equipamento tem precedente no [modelo de Servin, Berglund e
Nystedt](https://arxiv.org/abs/2011.00459). A comparação do artigo usa outra
simulação como referência. Para calibrar a Ignis, registrar percurso, ângulo,
força, torque, massa carregada e perfil final contra medições independentes
de máquinas e materiais conhecidos. Variar uma propriedade por vez e reservar
outras trajetórias para avaliar a calibração.

**Critério de avanço.** Repetir o mesmo comando de braço com conchas estreita,
larga e dentada gera perfis e esforços distintos. Um bloco sob o dente
esquerdo produz torque e limita o corte desse lado. Fechar a concha com o
braço parado também consome trabalho. A carga aumenta o esforço de elevação.

### 3. Unir solo, blocos e maciço na mesma região

Tratar a receita do terreno como estado inicial. Cada região persistente
guarda alterações com coordenadas estáveis e uma revisão. Usar colunas onde
há uma superfície simples e blocos volumétricos esparsos onde há rocha,
escavação lateral, vários pisos ou cavidades. Cada porção de matéria pertence
a uma representação por vez. Ao abrir uma galeria, transferir o trecho das
colunas para o volume, conservando camadas, água e massa. Só reverter onde
o relevo couber novamente em uma coluna e o balanço fechar.

1. Consultar o primeiro obstáculo ao longo de cada dente. Uma pedra solta
   pode rolar ou entrar na concha. Uma pedra ancorada reavalia o apoio quando
   o solo sob ela muda. Rocha íntegra resiste conforme o implemento.
2. Usar juntas e estratos para orientar regiões de resistência e dano. Uma
   serra remove a largura do corte e gera finos. Um rompedor acumula dano.
   Reavaliar conectividade e capacidade dos apoios, incluindo vizinhos além
   do bloco editado. Um bloco destacado passa a ter massa própria e desloca
   solo, outros grãos e água. Manter sua identidade se for enterrado.
3. Reaproveitar extração e malhas locais, compactando edições antigas no
   estado do bloco. Preparar malha e colisão fora do passo crítico. Trocar
   revisões de forma coordenada, com colisão local provisória ou adiando
   o corte se a região ainda não estiver pronta. Atualizar navegação, apoios
   e drenagem pela mesma alteração. Evitar um buraco visual com piso invisível.

**Critério de avanço.** Escavar sob um bloco, vê-lo perder sustentação,
transportá-lo e abrir uma reentrância na parede sem pausa. Sair da região,
reabrir o mundo e encontrar a mesma peça, a cavidade e a pilha.

### 4. Fazer a água transformar o trabalho seguinte

Manter água rasa para rios e lagos onde a profundidade é pequena em relação
à extensão horizontal, conforme as [hipóteses das equações de águas
rasas](https://www.hec.usace.army.mil/confluence/rasdocs/hecras/latest/technical-reference/hydraulic-equations/shallow-water-equations).
Medir vazão e velocidade além de volume. Comparar com casos de referência
antes de substituir o fluxo atual. Para conchas, quedas e galerias inundadas,
usar reservatórios conectados por aberturas e partículas locais onde houver
jatos e derramamento. Debitar o que atravessa cada interface uma única vez.

- Uma pedra submersa ocupa espaço e eleva o nível. Tirar a pedra libera esse
  espaço. Levar água embora diminui o estoque. A altura observada combina os
  dois efeitos. Considerar também o volume do fundo retirado pela concha.
- Cada camada armazena água até a capacidade dos poros. Limitar infiltração
  e drenagem pela permeabilidade, saturação e gradiente hidráulico. Integrar
  água subterrânea local para que uma vala abaixo do lençol volte a encher.
  Separar os destinos da precipitação como no [modelo conceitual do USGS
  para a zona não saturada](https://wwwrcamnl.wr.usgs.gov/uzf/investigations/infiltration.html).
- Relacionar saturação, pressão nos poros e compactação à resistência e à
  tração por material. Roda e esteira deixam sulco, expulsam água e alteram
  a próxima passagem. Uma depressão pode reter poça após cessar a chuva.
  Uma camada drenante sobre argila pode saturar junto à interface.
- Separar finos em suspensão, transporte de areia junto ao leito e cascalho.
  Recalcular o apoio da margem quando a corrente remove seu pé. Uma encosta
  escavada por baixo precisa do volume local da etapa anterior.

**Critério de avanço.** A mesma estrada recém-aterrada, compactada e depois
molhada apresenta diferenças mensuráveis de recalque, patinagem, infiltração
e vazão na valeta. Ao virar a concha, a água livre pode sair primeiro e parte
da água permanece no solo depositado.

### 5. Escalar pela atividade da obra

Manter alta resolução em torno de máquinas, cortes, rupturas e frentes de
água, inclusive fora da câmera. Agregar material em repouso sem perder
composição, volume, compactação ou blocos identificáveis. Ligar regiões por
fluxos de borda com lançamentos opostos e atualizar bacias distantes a uma
cadência menor. Persistir alterações sobre uma versão fixa da receita.
O nível de detalhe visual pode mudar sem alterar colisão ou matéria.

Os números históricos de [água e ferramentas](earthwork.md#measured) e
[pilhas de pedras](granular.md#performance-release-apple-silicon-22-cm-stones-3-steps-per-tick)
cobrem cargas diferentes. A [demo de maciços](massif.md#limits) reportou
50–100 ms por passo com cerca de 1.500 pedras. A 60 Hz há 16,67 ms para
**todo** o passo. Medir no cenário misto os percentis 50, 95 e 99, o pior
passo, memória, atraso de colisão e custo por população ativa. Quando faltar
orçamento, reduzir detalhe de representação ou limitar o avanço pendente
sem apagar massa, apoios ou vazão. Avaliar GPU depois de identificar o custo.

## A primeira obra que eu entregaria aos desenvolvedores

Uma estrada de meia encosta entre um afloramento rochoso e uma baixada com
água. A máquina retira a cobertura, encontra um bloco enterrado, troca de
implemento, abre passagem e usa a pedra e o solo separados no aterro. O
aterro intercepta a drenagem e forma um lago a montante. O operador abre um
canal, remove lama, observa a erosão na saída e compacta a via. Depois de
chover, o caminhão volta carregado. Uma valeta mal posicionada deixa água
na pista, e sua correção muda a próxima viagem.

Entregar isso como exemplo de composição. O criador define estratos,
propriedades, geometria e limites dos implementos, articulações e fontes.
O jogo consulta material, resistência, apoio, saturação, carga e vazão, e
recebe eventos com origem, destino e quantidades. Editor e MCP compartilham
os controles e uma leitura por região. A missão pode exigir declive,
capacidade de drenagem e passagem do caminhão. Outros jogos podem usar os
mesmos dados para mineração, agricultura ou construção sem depender de uma
classe especial de retroescavadeira.

## Adendo de arquitetura

Direção do criador da Ignis, 16/12/2026. A liberdade de configurar materiais
e ferramentas e a meta de desempenho valem juntas. Os formatos e valores de
dimensionamento abaixo são propostas para orientar o desenvolvimento.

### Materiais e regras de ocorrência

Um material descreve **do que algo é feito**. Uma regra de ocorrência descreve
**onde e com que frequência aparece**. Várias regras podem produzir o mesmo
material. Qualquer mundo pode ter rocha homogênea e nenhuma inclusão.
O catálogo por jogo deve aceitar IDs, atributos e classificações próprios.
Os [corpos internos atuais](../src/massif.rs#L222) já aceitam nomes, densidade,
cor, tags e geometria de veio, bolsão ou nódulos. Hoje há até oito por maciço.
A proposta acrescenta distribuição espacial condicionada e misturas físicas.

Exemplo fictício de configuração. Os números são ilustrativos. Este formato
ainda não é aceito pelo parser da Ignis.

```yaml
material: fakemonita
exigir:
  relevo: pico
  idade_geologica: jovem
  origem: colisao_de_placas
  distancia_maxima_m: {material: falsomitita, valor: 5}
preferir:
  profundidade_original_m:
    - {metros: 0, peso: 0.01}
    - {metros: 100, peso: 0.2}
    - {metros: 300, peso: 1.0}
ocorrencia:
  chance_por_pico_elegivel: 0.02
  veios_por_pico_sorteado: [1, 3]
  espessura_m: [0.05, 0.30]
  fracao_em_massa_no_veio: [0.08, 0.35]
```

Separar condição obrigatória, preferência, chance, quantidade, forma e teor.
Sortear uma vez por formação com ID estável, usando a semente do mundo e a
versão da receita. A chance não deve variar com o número de células, o sentido
de chegada ou o nível de detalhe. Gerar primeiro a falsomitita, consultar o
campo de distância até ela e recortar os veios à zona válida, inclusive além
da fronteira regional. Resolver dependências na preparação e sinalizar ciclos.
Campos como idade e origem podem ser pintados, importados ou gerados. Um mundo
alienígena pode usar suas próprias categorias sem simular placas tectônicas.

A regra vale na formação. Escavar a vizinha ou baixar a superfície não apaga o
depósito. Materializar apenas as regiões necessárias e guardar as alterações.
Veios estreitos podem ter geometria analítica até o primeiro corte. A massa de
minério extraída deve acompanhar a mistura mesmo que o veio seja menor que um
pixel ou que a célula de superfície. Mostrar ao autor a região elegível, a
incidência realizada e o motivo de exclusão em cada ponto.

### Geometria do trabalho

Separar quatro escolhas componíveis por ferramenta.

| Escolha | Função |
| --- | --- |
| Malha visual | Aparência, animação e desgaste aparente |
| Colisores | Contatos do corpo, paredes, cavidade, apoio e reação |
| Geometria de trabalho | Dentes independentes, caixa orientada, perfil varrido, superfície de separação ou volume fechado |
| Regra de execução | Limites de esforço e materiais, ou corte prescrito pelo jogo, incluindo destino do material |

A mesma pá pode deixar sulcos por dente ou produzir um fundo retangular liso.
A física de contato continua configurável nos dois casos. Uma operação pode
existir sem um corpo visível. A direção e a trajetória são tridimensionais.
Uma serra pode retirar a espessura do corte em pó. Uma separação ideal pode
apenas desfazer ligações entre faces sem retirar massa. Um recorte fechado
pode preservar a peça inteira. A engine deve expor profundidade atingida,
materiais, massas, novas superfícies e componentes destacados.

Um corte local invalida as ligações atingidas. Manter componentes e ligações
entre regiões, conferir caminhos alternativos pelo grafo e detalhar trechos
ambíguos. Um filete distante pode manter duas partes unidas. Distinguir
separação, sustentação e movimento. Uma peça já serrada pode permanecer
apoiada pelo próprio peso. Para cortes da escala de uma montanha, agendar
trabalho por região com uma revisão comum e publicar o resultado coerente.
Sem limite espacial pré-definido por tipo de ferramenta, o custo ainda cresce
com a superfície afetada. Expor progresso, resolução e erro ao jogo.

O [desgaste de rocha existente](rock-edge-wear.md) já cria lascas na geração.
Estender a ideia ao trabalho em jogo. Marcas finas afetam o material visual.
Uma quina quebrada que muda silhueta, apoio ou passagem altera a geometria.
Se sair matéria, conservar sua composição como peça, detrito ou finos. Uma
marca que canaliza água precisa permanecer na representação hidráulica mesmo
quando a câmera deixa de enxergá-la.

### Dados físicos pequenos, detalhe local

O evento localiza o que mudou. A simulação continua enquanto houver fluxo,
instabilidade ou máquina trabalhando. Um estado em repouso pode ser atualizado
por intervalo decorrido até o próximo evento relevante, como transbordamento.

| Situação | Estado e trabalho necessários |
| --- | --- |
| Chuva | Integrar intensidade × área × tempo. Desenhar gotas perto do observador. Manter os volumes recebidos por bacia mesmo longe. |
| Poça | Pré-calcular como o volume de cada depressão varia com o nível e onde transborda. Rever os caminhos de drenagem afetados quando o chão muda. |
| Sulco estreito | Refinar apenas a faixa tocada, guardar o perfil e a menor cota de passagem entre células. Um sulco conectado pode drenar uma poça inteira. |
| Rio ou barragem rompida | Ativar a grade ao longo da frente, com subpassos adequados à velocidade e profundidade. Trocar volumes pelas fronteiras no mesmo intervalo de tempo. |
| Aspecto do solo | Atualizar regiões alteradas em mapas de umidade, rugosidade e marcas. Refazer malha e colisão apenas onde a forma física mudou. |
| Vegetação e atores | Reavaliar suporte de raízes, cobertura, navegação e apoios dentro da região afetada. Compartilhar o vento por campo. Reduzir detalhe visual e frequência de decisões distantes conforme influência. |
| Multiplayer | O host ordena edições concorrentes, confirma saldos e envia alterações por região e revisão. Replicar peças relevantes. Cada cliente reconstrói detalhes cosméticos localmente. |

Exemplo de escala. A 2 cm, um quilômetro quadrado teria 2,5 bilhões de
células, 10 GB para uma única grandeza de 4 bytes. Uma faixa de 4 × 4 m
na mesma resolução precisa de 40 mil células, 160 kB por grandeza. Um mapa
regional a 1 m mais quatro dessas faixas somaria 1,16 milhão de amostras
antes de bordas, estruturas auxiliares e volumes 3D. Isso dimensiona memória,
sem prever tempo de execução. Preservar o relevo fino persistente onde
afeta o jogo, mesmo após liberar os buffers de alta resolução.

#### Prioridades de medição no código atual

1. Preservar os saldos fracionários em vez de reduzir o raio global dos grãos.
   Reduzir o raio à metade exige oito vezes mais grãos para o mesmo volume.
2. Reutilizar a grade de lugares da [cavidade](../src/physics/earthwork_loose.rs#L314)
   e consultar vizinhos por índice espacial. Hoje cada ferramenta percorre a
   lista global e compara os candidatos com os lugares livres.
3. Na [água](../src/earthwork/water.rs#L423), manter alturas por região alterada.
   A fase já restringe fluxos a regiões ativas, mas prepara alturas da área
   inteira. A [umidade](../src/earthwork/loose.rs#L325) copia e percorre a grade.
4. Nos [contatos de pedras com a cena](../src/granular/solver.rs#L1155), filtrar
   por vizinhança antes da consulta convexa, reutilizar contatos com revisão
   válida e adormecer pilhas estáveis. Reservar os contatos detalhados para
   situações em que possam mudar o resultado. Medir cada alteração isoladamente.

### Orçamento conjunto no MacBook

Inspeção adicional da escavadeira articulada na cena externa
`ignis-escavadeira/lago.scene.json` em `27f5605`, grade 128² de 25 cm e 14 m³ de água.
Apple M4 Pro com 14 núcleos de CPU, 20 de GPU e 48 GiB. Mesmo release
`8d92e2d8b1fb3d89` da auditoria, MCP sem janela, `inspect_performance`
reiniciado entre movimentos. Uma passagem em solo seco, a 60 passos/s de
tempo simulado. Inclui a água da cena. Tempos em ms por passo.

| Movimento | Passos | Terraplenagem média / pico | Simulação inteira média / pico |
| --- | ---: | ---: | ---: |
| Alinhar a máquina | 150 | 0,09 / 0,17 | 0,33 / 0,51 |
| Baixar a lança | 150 | 0,10 / 0,62 | 0,38 / 1,01 |
| Puxar o braço e fechar a concha | 180 | 0,55 / 1,00 | 0,86 / 3,08 |
| Reposicionar o braço e levantar | 180 | 1,07 / 2,92 | 1,32 / 3,73 |

Ao final havia 101 grãos, 99 marcados como carga e 0,0375 m³ de saldo
abstrato na ferramenta. A medição cobre a interação atual da máquina com
solo e grãos. Faltam calibração física, imagem apresentada e carga integrada.
O checkout usado antecede as mudanças de vegetação e vento de `origin/main`
em `75193a13` e `d43ba3c7`. A [linha de base histórica](performance-baseline.md)
mostra que contatos de pedras com maciços podem dominar a CPU. Não somar
medições isoladas como se fossem um quadro conjunto.

**Meta solicitada.** 25–30 FPS, ou 40–33,33 ms por quadro apresentado.
Manter como alvo inicial a simulação fixa atual de 60 Hz, com 16,67 ms por
passo e em média 2 a 2,4 passos por quadro. Como hipótese de partida, mirar
10 ms de CPU por passo, dos quais 2 ms para terreno, água e detritos ativos
em conjunto, e 7 ms de preparação de CPU por quadro. A 30 FPS isso usa 27 ms
de caminho serial. Mirar 28 ms de GPU em paralelo, medindo esperas e contenção
de memória. Os picos acima e as medições históricas já indicam riscos.

**Primeira cena de referência proposta.** Medir o Mac como host que também
joga, inicialmente a 1920 × 1080 internos, e registrar a resolução efetiva
de apresentação. Começar com 5 mil árvores distribuídas, grama contínua,
vento, chuva, 50 NPCs, 20 animais e quatro jogadores com humanoides detalhados.
São parâmetros iniciais de medição, sem impor esses limites aos jogos.
Comparar os quatro na mesma obra e em frentes separadas, com escavação
simultânea, ruptura de margem, abertura de um canal e formação de um lago.
Registrar quantos indivíduos estão visíveis, simulados e em alta resolução.
Incluir visão panorâmica, câmera junto ao gume e retorno a região alterada.

Medir tempo de quadro apresentado, p50/p95/p99, atrasos da simulação,
CPU e GPU por fase, memória, tráfego e tempo entre corte e atualização remota.
Uma primeira meta operacional seria mediana até 33,33 ms e p95 até 40 ms,
sem acumular passos físicos nem perder alterações. Repetir em jogo offline.
A comparação com PC e console exige o mesmo cenário, qualidade e resolução
em cada alvo. O resultado conjunto permanece em aberto.
