# O que acontece com cada pá de terra na Ignis

Revisão técnica de 16/12/2026 sobre `bucket-edge` em `2727abb7`. Os arquivos de
`earthwork`, extração em `engine_granular` e solver granular coincidem com a
referência local `origin/main` em `ecb561eb`. Em `massif.rs` a diferença é
um campo de LOD. Este relatório propõe mudanças futuras. A física ficou intacta.

**Conclusão.** Preservaria as colunas, a água rasa, a representação volumétrica
de rocha e os dois tipos de partículas. O primeiro objetivo é poder responder,
depois de qualquer movimento, onde estão cada quilo de sólido e cada litro
de água, e qual esforço permitiu deslocá-los. A dificuldade principal aparece
quando o material passa de uma representação para outra.

## Evidência direta

Usei o executável release já disponível no checkout, via MCP sem janela, em uma
sessão descartável. Identificador de build informado por `inspect` terminado em
`8d92e2d8b1fb3d89`. Não recompilei nem verifiquei a correspondência binária
com o commit. As ferramentas abaixo foram fixadas a um corpo da cena padrão
com deslocamento local, para isolar a transferência. Não medi o comportamento
de uma máquina articulada. Os volumes são os informados pelo motor.

| Situação | Observação | Consequência |
| --- | --- | --- |
| Duas bacias em uma grade 10 × 6, células de 0,5 m, bordas fechadas, sem evaporação | A segunda estava seca após 120 passos. Abri um canal de quatro células, retirando 0,5 m³. Após mais 600 passos a profundidade amostrada na segunda chegou a 9,43 cm. Total de 600 L na leitura, arredondada ao litro. | O canal altera o escoamento durante o jogo. Essa leitura não mede vazão real, equilíbrio final ou erro abaixo de um litro. |
| Célula de 10 cm com 2 L, profundidade de 20 cm, área fechada, sem evaporação. Cavidade de 16 cm de lado, raio de grão de 8 cm | Em um passo o total superficial caiu de 2 L para zero. Nenhum grão criado, zero água nos poros. Sem ferramenta os mesmos 2 L permaneceram. | A retirada parcial desaparece quando não completa um grão de 4,096 L. |
| Niveladora em terreno de 4 m³, sem depressão para preencher, `min_speed=0` | Após um passo restaram 3,5 m³, sem carga nem grãos. | O excedente de 0,5 m³ ficou sem destino. |
| Escavação simples por forma, sem grãos, capacidade de 0,1 m³ | Um único passo carregou 0,5 m³. Duas ações `unload` da mesma ferramenta para destinos distintos no mesmo lote depositaram 0,5 m³ cada. O terreno passou de 4 para 3,5 e terminou em 4,5 m³ com a ferramenta vazia. | Capacidade excedida e carga duplicada. São dois problemas independentes. |
| Fratura de 1 m³ de camada de rocha com densidade de 2.600 kg/m³, destino a 2.000 kg/m³ e expansão de 1,5 | A cena aceitou os parâmetros e gerou 1,5 m³ de fragmentos na coluna. | Pelas densidades declaradas, 2.600 kg viraram 3.000 kg. É uma inconsistência permitida pela configuração, não uma medição de força nem uma extração de maciço. |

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
