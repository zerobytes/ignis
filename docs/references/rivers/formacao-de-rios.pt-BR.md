# Como o rio forma o leito e as margens

Guia de referência para a [hidrografia regional](../../hydrography.md).
Os [controles de geologia](../../hydrography.md#channel-geology) já permitem
variar a espessura do solo, formar depósitos e gerar pedras fixas no planeta.
As recomendações para dinâmica de sedimentos, corrente ao redor de obstáculos e
sucessão da vegetação continuam como propostas.

## O que modelar primeiro

Um riacho de montanha pode passar entre blocos enormes que a vazão atual jamais
conseguiria arrastar. A encosta fornece blocos, as cheias reorganizam os
depósitos e a água de hoje ocupa as passagens mais baixas. São três histórias
visíveis no mesmo lugar.

| Escala | Pergunta para o gerador | Efeito observável |
| --- | --- | --- |
| Bacia | Que terrenos fornecem água e fragmentos a este ponto? | Vazão acumulada, tipos de rocha disponíveis, entradas de sedimento pelos afluentes. |
| Trecho | Quanto espaço há no vale e que material as cheias costumam remover ou depositar? | Garganta, leito de blocos, barras de cascalho, bancos de areia ou planície inundável. |
| Seção transversal | Quais cotas são molhadas hoje, nas cheias comuns e só em eventos raros? | Fio de água, leito exposto, margem baixa, terraço e diferentes idades de vegetação. |
| Obstáculo | A água passa ao lado, por cima ou por uma abertura? | Desvio, jato, remanso, zona de respingos e possível espuma. |

O escoamento se concentra nas depressões do relevo. A água subterrânea pode
aflorar em uma nascente ou entrar de forma difusa ao longo do leito. O canal
pode ganhar ou perder água para o subsolo. Para representar uma cabeceira,
escolher entre uma surgência em fenda, uma zona encharcada com filetes que se
unem e uma drenagem temporária alimentada por chuva, conforme o terreno e a
disponibilidade de água. Ver [USGS sobre água subterrânea nos rios](https://www.usgs.gov/water-science-school/science/rivers-contain-groundwater)
e [Montgomery e Buffington sobre canais de montanha](https://gis.ess.washington.edu/grg/publications/pdfs/Montgomery_Buffington.pdf#page=2).

### Separar o canal formado pelas cheias da água presente

O canal costuma comportar vazão maior que a habitual. A seção cheia até o
início do extravasamento é uma referência geomorfológica útil, com variação
regional. Em cada seção, a relação de continuidade é **Q = A × v̄**, onde Q é
a vazão em m³/s, A a área molhada transversal em m² e v̄ a velocidade média
normal à seção em m/s. Uma velocidade pontual ou de superfície não basta.
Ver [USGS sobre canais e cheias](https://pubs.usgs.gov/sir/2005/5153/) e [medição de vazão](https://www.usgs.gov/water-science-school/science/how-streamflow-measured).

Exemplo de escala, com valores ilustrativos. Para 4 L/s e média de 0,2 m/s,
a área é 0,020 m². Uma passagem de 40 cm de largura e 5 cm de profundidade
média satisfaz essa conta. Há muitas combinações possíveis. O perfil do fundo
e a resistência ao escoamento ajudam a determinar qual ocorre.

**Proposta.** Manter a largura escavada, o perfil transversal do fundo e a
cota atual da água como grandezas distintas. Para uma cota candidata, integrar
as profundidades positivas nas passagens conectadas. Estimar a velocidade média
considerando declive de energia e rugosidade e ajustar a cota à vazão.
Tratar remansos de lagos, quedas e confluências como condições próprias.
Uma grade grossa pode guardar a conexão entre trechos e ainda permitir uma
seção molhada estreita abaixo da escala da célula.

## Onde aparecem pedras

A declividade é uma pista. A largura do vale, a entrada de detritos, o tipo
de rocha e a capacidade do fluxo de transportar sedimento decidem em conjunto.
Os cenários abaixo podem se repetir ao longo do mesmo rio, inclusive depois de
um trecho calmo. Síntese de [canais de montanha](https://gis.ess.washington.edu/grg/publications/pdfs/Montgomery_Buffington.pdf#page=2),
[transporte no rio Chetco](https://pubs.usgs.gov/sir/2010/5065/section5.html) e [erosão nas curvas](https://www.usgs.gov/educational-resources/find-feature-meander).

| Situação | Fundo e margens | Como distribuir |
| --- | --- | --- |
| Ravina sob encosta instável | Depósito de queda ou deslizamento, com blocos angulosos e fragmentos menores. | Concentrar o material junto à encosta de origem. Deixar caminhos baixos entre blocos e trechos quase secos. |
| Torrente confinada | Blocos grandes e matacões fazem degraus parciais. A jusante podem existir poços escavados. | Agrupar obstáculos em patamares irregulares, alternar passagens e conservar alguns corredores livres. |
| Rio de cascalho | Baixios pedregosos alternam com poços. Na vazante, barras inteiras aparecem acima da água. | Construir a barra como volume contínuo. Misturar granulometrias em manchas e enterrar parcialmente as peças maiores. |
| Curva aluvial livre | Tendência a depósito na margem interna e erosão na externa. | Fazer praia rasa de um lado e barranco, raízes expostas ou poço do outro. Inverter gradualmente na curva seguinte. |
| Planície com muita areia e lama | Depósitos finos podem cobrir o fundo de margem a margem. | Admitir trechos longos sem uma única pedra grande aparente. Reservar exceções para fontes locais, afluentes ou cortes no substrato. |
| Tronco caído ou novo afluente | Uma obstrução altera o fluxo e a retenção. Um afluente pode trazer material de outra origem. | Reavaliar o depósito local e interromper o padrão anterior. A distância entre poços varia com a madeira no canal, como mostram [levantamentos do US Forest Service](https://research.fs.usda.gov/treesearch/48469). |

### Tamanho, forma e composição são atributos independentes

Faixas de diâmetro da [classificação AGU usada pelo USACE, tabela 3-1](https://www.publications.usace.army.mil/Portals/76/Publications/EngineerManuals/EM%201110-2-4000_FINAL_14Feb2025.pdf#page=79),
com nomes descritivos em português. O limite superior pertence à faixa seguinte.

| Diâmetro | Classe | Representação sugerida |
| --- | --- | --- |
| Abaixo de 0,0625 mm | Silte e argila | Cobertura de finos e depósitos em locais abrigados. |
| 0,0625 a 2 mm | Areia | Material e relevo da barra. |
| 2 a 64 mm | Cascalho, incluindo seixos | Material à distância e instâncias próximas onde contribuam para a silhueta. |
| 64 a 256 mm | Calhaus | Grupos parcialmente encaixados no leito. |
| A partir de 256 mm | Blocos ou matacões | Geometria individual quando relevante para o fluxo, o contato ou a silhueta. |

Um fragmento pode perder quinas rapidamente e conservar quase o mesmo
comprimento. O transporte também seleciona tamanhos. Guardar separadamente
proveniência, tamanho, arredondamento e achatamento. Uma queda de encosta pode
introduzir fragmentos angulosos entre seixos já rolados. Ver [experimentos
sobre arredondamento](https://journals.plos.org/plosone/article?id=10.1371%2Fjournal.pone.0088657), [seleção e abrasão](https://agupubs.onlinelibrary.wiley.com/doi/10.1002/2014JF003156) e
[proveniência de cascalho](https://pubs.usgs.gov/publication/70031076).

### Quais pedras uma cheia pode mover

Para grãos soltos sem coesão, o [critério de Shields](https://www.hec.usace.army.mil/confluence/rasdocs/d2sd/ras2dsedtr/6.1/model-description/critical-thresholds-for-transport-and-erosion) compara a tensão
de cisalhamento aplicada aos grãos com um limiar de início de movimento.
Na forma dimensional, **τcr = θcr × (ρs − ρágua) × g × d**. O parâmetro
θcr é adimensional, as densidades do grão e da água estão em kg/m³, g em
m/s², o diâmetro d em metros e a tensão em pascals. Para o mesmo θcr e a
mesma densidade, multiplicar o diâmetro por dez multiplica o limiar por dez.

**Uso proposto.** Avaliar por classe de tamanho durante uma cheia de referência.
Grãos pequenos entre pedras maiores podem ficar [abrigados da corrente](https://www.hec.usace.army.mil/confluence/rasdocs/d2sd/ras2dsedtr/6.0/model-description/hiding-and-exposure-corrections).
Escolher a relação de θcr conforme o material. Evitar um único limite de
velocidade para todas as pedras. Superar o limiar indica mobilidade potencial.
Para prever depósito ainda é preciso estimar quanto sedimento entra e sai.
Lama coesiva, rocha contínua e blocos travados exigem tratamentos próprios.

## Quando a rocha da montanha aparece

Há duas condições para ver o substrato. A escavação precisa alcançar a rocha
local e a cobertura móvel precisa estar ausente ou descontínua. Uma cheia pode
limpar uma laje e deixar o poço vizinho cheio de cascalho. Outra pode soterrar
a laje novamente. Sedimentos em movimento desgastam a rocha por impacto,
enquanto uma camada espessa de sedimentos a protege. Fraturas favorecem o
arrancamento de blocos. Ver [Whipple e colaboradores sobre incisão](https://www.public.asu.edu/~kwhipple/papers/Whipple_etal_2000_GSAB.pdf#page=2),
[Turowski e colaboradores sobre cobertura](https://agupubs.onlinelibrary.wiley.com/doi/10.1029/2006JF000697) e
[transporte em canais de leito misto](https://agupubs.onlinelibrary.wiley.com/doi/full/10.1029/2011JF002032).

**Consequência para o desenho.** Um rio antigo pode continuar raso sobre
cascalho reposto pelos afluentes. Um rio jovem pode nascer diretamente numa
fratura. Usar a idade isoladamente para decidir profundidade ou rocha aparente
produziria resultados errados.

- **Rocha no lugar.** Fazer uma mesma estrutura geológica atravessar a margem,
  o fundo e partes da encosta. Orientar as fraturas por trecho. O relevo deve
  acompanhar degraus, saliências e cortes.
- **Cobertura parcial.** Expor cristas da laje, conservar cascalho em fendas
  e deixar areia nos abrigos. Variar a espessura do depósito no espaço.
- **Bloco destacado.** Herdar a composição da área de origem. Permitir rotação,
  tombamento e desgaste. Uma parede local pode ter composição diferente dos
  seixos trazidos de montante.

### Aparência conforme a geologia

Exemplos de famílias para receitas regionais. A escolha depende da geologia da
bacia. A presença de pinheiros ou a cor de uma fotografia não identifica a rocha.

| Família | Leitura visual | Decisão de modelagem |
| --- | --- | --- |
| [Granito](https://www.nps.gov/yose/learn/nature/granite.htm) | Cristais claros de quartzo e feldspatos com minerais escuros pontilhados. | Massas compactas, faces fraturadas e grão visível de perto. |
| [Basalto](https://www.nps.gov/band/learn/nature/basalt.htm) | Grão fino, frequentemente cinza escuro a preto. | Blocos compactos. Reservar [juntas colunares](https://www.nps.gov/subjects/geology/gri-glossary-of-geologic-terms.htm) para derrames que tenham essa estrutura. |
| [Gnaisse e xisto](https://opentextbc.ca/physicalgeologyh5p/chapter/classification-of-metamorphic-rocks/) | Bandas claras e escuras no gnaisse. Foliação e brilho de mica em muitos xistos. | Manter as bandas contínuas no afloramento e deixar as placas soltas girarem. |
| [Arenito](https://www.nps.gov/zion/learn/nature/navajo.htm) | Grãos de areia cimentados, estratos ou laminações por vezes inclinadas. | Criar ressaltos quando camadas vizinhas resistem de forma diferente. |
| [Calcário](https://www.nps.gov/subjects/caves/solution-caves.htm) | Em ambiente de dissolução, a água pode alargar descontinuidades. | Usar sulcos, cavidades e fendas conectadas onde houver carste. |

**Acabamento sugerido.** Separar a face recém-quebrada, o topo exposto ao ar,
a zona de respingos e a parte submersa. Fazer o molhado acompanhar o nível e
a orientação das faces, com reflexo dependente da luz. Uma mancha verde pode
ser musgo, algas ou outro revestimento. Há musgos aquáticos. Estabilidade,
umidade, exposição e abrasão ajudam a distribuir as manchas até dentro do
mesmo bloco. Ver [gradientes em blocos de riachos](https://besjournals.onlinelibrary.wiley.com/doi/full/10.1046/j.1365-2745.2001.00513.x) e
[observações em Hubbard Brook](https://www.caryinstitute.org/sites/default/files/public/reprints/vought_2019_reu.pdf#page=2).

## Vegetação de margem

O bioma define a flora disponível. A altura sobre a água, a frequência e duração
das cheias, o acesso ao lençol freático, a luz e a estabilidade do solo filtram
essa lista. A mesma distância horizontal do rio pode corresponder a uma praia
alagada quase todo ano ou ao topo seco de um barranco. Ver [gradientes no rio
Yampa](https://www.usgs.gov/publications/river-flow-and-riparian-vegetation-dynamics-implications-management-yampa-river) e [estabelecimento de choupos em barras recentes](https://pubs.usgs.gov/publication/70187010).

**Distribuição proposta, da água para a encosta**

1. No corredor móvel dos rápidos, deixar rocha e cascalho dominarem. Preservar
   bolsões protegidos para organismos aderidos e plantas aquáticas compatíveis.
2. Nas barras recentes, manter espaços nus. Na vazante, permitir grupos de
   pioneiras se houver sementes, umidade e tempo para enraizar.
3. Nas margens baixas estáveis, favorecer herbáceas e arbustos tolerantes ao
   alagamento. Separar água parada, corrente e solo apenas úmido.
4. Nos terraços e barrancos antigos, permitir árvores maiores. Na borda erodida,
   expor raízes de árvores estabelecidas e admitir quedas de troncos.
5. Na encosta, retornar gradualmente à vegetação regional. A faixa ciliar
   alarga nas baixadas e pode quase desaparecer junto a uma parede vertical.

### Paletas por bioma e região

Cada linha traz exemplos locais para orientar o porte, a distribuição e o
aspecto das plantas. Uma espécie citada para uma região não deve ser transferida
automaticamente para outra de clima parecido.

| Bioma ou ambiente | Referência regional e aplicação |
| --- | --- |
| Amazônia | Distinguir [várzea e igapó](https://www.mdpi.com/2073-4441/14/21/3360) por sedimentos, fertilidade e regime de inundação. Na várzea de águas brancas da Amazônia Central, [*Salix humboldtiana*, *Cecropia latiloba* e *Senna reticulata*](https://www.researchgate.net/publication/27259413_Pioneer_trees_in_Amazonian_floodplains_Three_key_species_form_monospecific_stands_in_different_habitats) podem formar manchas pioneiras distintas. |
| Mata Atlântica | Diferenciar [floresta ribeirinha úmida de encosta](https://www.scielo.br/scielo.php?pid=S0100-84041999000100006&script=sci_arttext) das baixadas aluviais. Em áreas compatíveis do Sul e Sudeste, o [branquilho](https://www.scielo.br/j/abb/a/gCYCFsGdXqyqK4gV5RFRNPK/?lang=pt) tolera inundação periódica. |
| Cerrado | [Mata de galeria](https://www.embrapa.br/web/cerrados/colecao-entomologica/bioma-cerrado/mata-de-galeria) pode fechar sobre córregos estreitos. Em solo com lençol alto, usar flora de [galeria inundável](https://www.embrapa.br/web/agencia-de-informacao-tecnologica/tematicas/bioma-cerrado/vegetacao/florestal/mata-de-galeria/mata-de-galeria-inundavel), como a pindaíba-preta. |
| Caatinga | Distinguir o leito sazonal aberto das manchas lenhosas. Há [juazeiro no riacho Bodocongó](https://periodicos.ufersa.edu.br/caatinga/pt_BR/article/view/1652) e [carnaubais ribeirinhos](https://www.scielo.br/j/rod/a/xjC9QMpG34qn4L6MQWTGwRH/) em partes do semiárido. |
| Pampa | Intercalar campo, [mata ripária](https://sema.rs.gov.br/upload/arquivos/202306/15164050-especies-de-plantas-prioritarias-2018.pdf#page=14) e arbustos resistentes junto à água, como [*Phyllanthus sellowianus* no Ibicuí](https://www.ufsm.br/app/uploads/sites/848/2020/12/TCC-VINI.pdf#page=14). |
| Pantanal | Distribuir [matas do rio Paraguai](https://www.sciencedirect.com/science/article/abs/pii/S0367253005000125) por cota e tempo de inundação. Reservar [camalotes e baceiros](https://www.embrapa.br/web/pantanal/flora-e-paisagens-do-pantanal) para ambientes aquáticos apropriados, como águas permanentes abrigadas. |
| Floresta temperada de coníferas | Em trechos montanos do oeste norte-americano, [choupos e salgueiros podem acompanhar coníferas](https://data.usgs.gov/usnvc-explorer/unitDetails/899811). Em florestas úmidas do sudeste do Alasca, há [amieiros, coníferas, samambaias e musgos](https://research.fs.usda.gov/treesearch/3034). Escolher uma flora regional coerente. |
| Floresta temperada de folhas largas | Na [planície do alto Delaware](https://irma.nps.gov/DataStore/FileSource/Get/661409?filename=UPDE_661409_VegetationMapping_Perles.et.al._NPS_NER_NRTR_2008_133.pdf#page=179), usar bordo-prateado, plátano-americano e bétula-de-rio em proporções locais. |
| Floresta boreal e tundra | No [vale do Kobuk](https://home.nps.gov/kova/learn/nature/plants.htm), píceas, bétulas e salgueiros acompanham cursos de água. Na [tundra](https://www.nps.gov/articles/000/fire-in-ecosystems-arctic-tundra.htm), reduzir o porte e incluir ciperáceas e salgueiros arbustivos. |
| Pradaria temperada | No [Nebraska](https://www.nps.gov/agfo/learn/nature/treesandshrubs.htm), choupos altos e salgueiros menores marcam a drenagem em meio ao campo aberto. |
| Savana tropical | No [rio Sabie, África do Sul](https://www.sanparks.org/parks/kruger/camps/main-rest-camps/lower-sabie?id=313&resort=18), grandes figueiras ribeirinhas se destacam perto do curso perene. |
| Mediterrâneo | Em [trechos do Mediterrâneo setentrional](https://medwet.org/wp-content/uploads/2016/06/N12_Mediterranean_Riparian_Woodlands.pdf#page=35), usar choupos brancos, choupos negros, salgueiros e arbustos. |
| Deserto | Em [Canyonlands](https://home.nps.gov/cany/learn/nature/rivers.htm), choupos-de-Fremont e salgueiros compõem corredores verdes inclusive ao longo de cursos intermitentes. |
| Estuário tropical ou subtropical | Só habilitar [manguezal](https://oceanservice.noaa.gov/facts/mangroves.html) onde a maré, a temperatura e o substrato permitirem. Considerar salinidade e alagamento antes de selecionar raízes aéreas. |

## Leitura das 13 referências visuais

As imagens orientam a composição. As interpretações abaixo são hipóteses de
geração. A foto isolada não determina a vazão, a idade do rio, a espécie ou a
composição mineral.

| Referências | O que preservar na geração |
| --- | --- |
| 1 e 2 | Córrego sombreado e possível surgência. Alternar pedras com musgo, trechos de areia limpa, raízes, samambaias e pequenas áreas de água lisa. |
| 3 | Ravina com material anguloso de várias escalas. Parte expressiva do leito fica a seco e o filete passa entre os blocos. |
| 4 | A própria laje forma a soleira. Uma queda curta concentra água branca, com superfície mais tranquila acima. |
| 5 e 6 | De longe, a mudança de porte e densidade da vegetação revela o corredor fluvial. Variar a largura desse corredor com o vale e preservar aberturas. |
| 7 e 9 | Margens assimétricas. Na 7, uma praia localizada interrompe a mata. Na 9, uma barra larga de seixos se prolonga sob a água. |
| 8 e 11 | Na garganta, a parede entra na água. Associar alguns blocos ao pé da parede e deixar a floresta ocupar patamares onde há solo. |
| 10 e 12 | No trecho aberto, alternar blocos isolados e soleiras baixas que atravessam parte da corrente. Conservar áreas verdes ou azuis entre faixas de água branca. |
| 13 | Grandes blocos em primeiro plano, passagens estreitas, respingos, manchas de musgo e vegetação baixa à frente das coníferas. O desenho da corrente deve corresponder às aberturas reais. |

### Como construir a corredeira da referência 13

1. Fixar no leito alguns obstáculos grandes, parcialmente enterrados, de
   alturas diferentes. Garantir uma passagem baixa e outra que só recebe
   água com nível maior.
2. Fazer a corrente contornar as faces expostas. Uma abertura pode concentrar
   um jato. Na expansão a jusante pode surgir uma zona de recirculação.
   Quando a água passa sobre o bloco, a região de quebra se desloca.
   Ver [Newbury e Bates, figura 4.3](https://nmwrri.nmsu.edu/footer_pages/nm-wrri-library-database-files/wrri-library-pdfs/wrrilibrary8/008754.pdf#page=99).
3. Para o efeito visual, emitir espuma onde há quebra com incorporação de ar.
   Transportar e dissipar a espuma a jusante. Deixar trechos rápidos e lisos
   entre as zonas brancas. Um halo uniforme em volta de cada pedra apagaria
   a direção da corrente.
4. Conservar as mesmas posições na estiagem e na cheia. Na vazante aparecem
   bases molhadas e depósitos entre blocos. Na cheia, alguns topos somem,
   passagens se unem e a distribuição de espuma muda. O musgo e as árvores
   respondem ao histórico de condições do local.

## Aplicação à Ignis

**O que já existe.** O [gerador regional](../../hydrography.md) fornece drenagem,
vazão, curvas, seção variável e uma estimativa de corrente. O limite de largura
entre margens no perfil variável é de 1,72 intervalos da grade. Com espaçamento
de 6,08 m, esse limite equivale a 10,46 m. É uma restrição de amostragem do
canal. A largura efetivamente molhada varia com a seção. A velocidade estimada
e a área molhada ainda não são resolvidas em conjunto.

Em [channel.rs](../../../src/terrain_workshop/hydrography/channel.rs),
`soil_depth_m` e `bedrock_erodibility` controlam o corte. Com `geology`,
`bedrock_samples` conta os pontos em que o corte atingiu a rocha e
`visible_rock_samples` estima onde ela continua aparente após o depósito.
Ambas as contagens usam a grade de drenagem. Aumentar `bank_detail` refina
a malha da margem e preserva essa grade.

**Objetivos de evolução do gerador**

1. Resolver a seção molhada e a conexão de filetes, mantendo a geometria
   formada pelas cheias. Expor no inspetor vazão, área molhada, largura
   entre margens, largura molhada e velocidade média.
2. Ampliar a receita estática com litologia por trecho e contribuições de
   montante e da encosta local. Simular transporte e erosão no tempo exigiria
   contabilizar o material removido, armazenado e exportado.
3. Incorporar os blocos de [rocha procedural](../../rocks.md) que já participam
   da colisão ao cálculo do escoamento. Diferenciar faces molhadas, musgo e
   fraturas com os [materiais existentes](../../rock-materials.md).
4. Fornecer ao [habitat de plantas](../../plant-habitat.md) altura relativa à
   água, regime de inundação, estabilidade e solo disponível. O habitat
   já usa luz, umidade e, quando disponíveis, dados de colunas do Earthwork.
   A [distribuição de musgo em casca](../../botany-moss-habitat.md) serve de
   referência para estender o cálculo a suporte mineral.
5. Gerar as decisões por trecho com semente e coordenadas de mundo. Manter
   obstáculos, áreas de depósito e faixas de vegetação estáveis ao mover a
   câmera. Oferecer orçamentos independentes para geometria, vegetação e
   espuma. Reduzir primeiro o detalhe dos grãos distantes. Medir custo e
   continuidade visual antes de definir os valores padrão.

**Primeira avaliação visual sugerida.** Seguir um mesmo curso da surgência até
o vale, alternando vista aérea e altura dos olhos. Comparar a mesma seção em
vazante e cheia. Conferir se a água encontra caminho pelos vãos, se a praia
continua sob a superfície, se as duas margens têm histórias diferentes e se
o corredor de vegetação acompanha as cotas inundáveis.
