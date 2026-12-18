# Clima da Ignis • chuva, neve e temperatura

**EAF-267 • Proposta de requisitos para discussão • 17/12/2026.** O objetivo é poder abrir o
Vale das Águas, fazer uma frente fria atravessar o vale e responder, tanto no
editor quanto pelo MCP, a duas perguntas. Onde caiu a água? O que mudou no
mundo por causa dela?

Imagine chuva no fundo do vale e neve na encosta alta. A rajada leva a chuva
para dentro de uma varanda. As folhas primeiro seguram água e depois pingam.
A pedra exposta fica brilhante, a terra escurece, uma marca de esteira vira poça.
O rio sobe com atraso. Ao amanhecer já parou de chover, mas a neve ao sol
derrete e o rio volta a receber água. Na sombra ainda há neve.

A experiência exige **uma fonte de precipitação e vários destinos físicos**.
Cada parte pode evoluir em seu próprio ritmo. Um jogo pode usar só a
temperatura, outro pode querer apenas efeitos visuais, e um terceiro pode
simular uma bacia inteira offline.

## 1. O que a engine já oferece

Leitura de código e contratos locais em `bucket-edge` (base consultada
`b0b9ae7c`). A tabela separa capacidades observadas das mudanças propostas.
Há trabalho paralelo no vento e uma linha distinta de gases. Confirmar as
interfaces efetivamente integradas antes de implementar.

| Área | Evidência atual | Consequência para o projeto |
| --- | --- | --- |
| Vento | [Campo do mundo](wind.md) amostrado por posição e tempo, com consumidores em partículas e vegetação. | Ler a velocidade efetiva, inclusive mudanças em jogo disponíveis na versão integrada. Um preset de tempestade pode comandar o sistema de vento. Evitar um segundo vetor de vento dentro da chuva. |
| Água | [Earthwork](earthwork.md#water) tem profundidade por coluna, fluxo entre vizinhas, fontes em discos, bordas, erosão opcional, medição e água decorativa. [Passo físico](../src/physics/earthwork.rs) aplica fontes antes do escoamento. | Depositar por área coberta no solver existente. Uma fonte em m³/s precisa de conversão e distribuição espacial para representar chuva. Água decorativa mantém nível fixo. |
| Solo e obra | [Umidade](../src/earthwork/loose.rs) é indicador. [Grãos e ferramentas](../src/physics/earthwork_loose.rs) podem carregar volumes de água. A [auditoria](earthwork-simulation-audit.pt-BR.md) já prevê infiltração por camada. | Um reservatório mensurável no solo deve ser compartilhado com a terraplenagem, inclusive quando a concha remove lama. |
| Relevo e rochas | A [oficina](../src/terrain_workshop.rs) calcula temperatura por altitude, área contribuinte, depressões e saídas na autoria. [Rochas](rocks.md) geram malhas e formas de colisão. | Aproveitar mapas como condição inicial ou guia de drenagem. Reavaliar após escavação. Uma malha inclinada ou uma caverna requer receptores próprios. |
| Ar e gases | [Mist](mist.md#natural-sources) usa temperatura e umidade autorais, água corrente, solo e copas como sinais visuais. Em `codex/vitrine-neblina` (`892cdfe3`), `src/mist/interaction.rs` mantém também gás denso com estado físico. | Dar ao Mist uma opção de ler o clima. Tratar a interação física com gases através de uma interface quando disponível. Opacidade e umidade relativa não representam litros disponíveis. |
| Plantas | [Estações](botany-seasons.md) têm calendário explícito. [Musgo](../src/botany/moss_habitat.rs) já possui parâmetros de chuva, retenção e sombra para habitat. Há [dinâmica botânica](botany-integration.md). | Reaproveitar calendário, identidade e forma da copa. Acrescentar água por planta ou grupo, com gotejamento e secagem no tempo. |
| Imagem | [Partículas](particles.md), [fogo visual](particle-fire.md) e [requisitos de VFX](particle-vfx-requirements.md) oferecem pontos de integração. | Derivar densidade, impactos e resposta visual dos campos físicos. A câmera controla o custo de desenho. O relógio de simulação controla os litros. |

**Risco principal.** O [campo de água](../src/earthwork/water.rs) usa profundidade
`f32`, reserva um filme de 1 mm para o escoamento e poupa regiões secas. A
10 mm/h e 60 passos/s, chegam apenas 0,0000463 mm por passo. Em água com 1 m
de profundidade, somas diretas desse tamanho podem sumir por arredondamento.
O limiar visual também esconderia a primeira garoa. Resolver precisão, ativação
das células secas e aparência de superfície úmida desde o primeiro incremento.

## 2. Contrato comum

| Responsável | Estado que mantém | Quem consome |
| --- | --- | --- |
| Clima regional | Perfis sazonais, probabilidades, faixas, duração e correlação de eventos por região e semente | Gerador opcional de tempo meteorológico |
| Tempo meteorológico | Eventos ativos, frentes, nuvens, intensidade, estado do ar e evolução horária | Temperatura, precipitação, Mist, vento, áudio e gameplay |
| Temperatura | Temperatura do ar por posição e da superfície por material, exposição e histórico | Fase em queda, fusão, secagem, gelo e organismos |
| Precipitação | Distribuição sobre a área, frações líquida e sólida, transporte e interceptação | Receptores de água e neve |
| Receptores | Estoques em superfícies, copas, solo, neve e água livre, mais transferências em trânsito | Earthwork, materiais, plantas, física, inspeção |
| Apresentação | Amostras visuais, rastros, respingos, som e interpolação | Janelas, capturas, Director e clientes |

A simulação consulta o mesmo estado por posição, instante e referencial.
A primeira entrega cobre uma região local com gravidade uniforme. No planeta,
usar altitude sobre o referencial local, vertical radial e áreas reais das
células. A troca de origem, o carregamento de regiões e as costuras entre faces
precisam preservar identidade e volume antes de habilitar cobertura planetária.

### C1 • Autoria e evolução do tempo

- Oferecer três modos explícitos. **Desligado** preserva as cenas antigas.
  **Visual** usa os campos para desenhar e sonorizar, sem alterar inventários.
  **Simulado** alimenta receptores com volume real. Declarar regiões atendidas e
  rejeitar uma conexão física com água apenas visual. Permitir temperatura sem chuva.
- Aceitar clima manual, sequência com curvas e geração regional com semente.
  Um evento tem ID, início, duração, área, borda suavizada, deslocamento, intensidade
  em mm/h de água equivalente, cobertura de nuvens e alterações do ar. Autor
  escolhe frente guiada por trajetória ou transportada pelo vento em altitude.
- Compor por canal. Perfil regional fornece a base, eventos sobrepõem pela
  prioridade e peso da borda, empate tem ordem estável por ID. Soma de
  precipitações precisa ser explícita. Inspecionar contribuição e valor final.
  Interpolar a transição, inclusive quando o evento termina ou é cancelado.
- Usar tempo simulado para os acumulados. Integrar curvas ao longo do intervalo,
  inclusive início e fim entre passos. Distinguir acelerar o mundo de apenas
  comprimir a duração de uma tempestade. Pausa, visualização de outra data e
  edição de câmera preservam o estado. Compartilhar a data com Botany mediante
  vínculo explícito, preservando a idade e o avanço manual das cenas existentes.
- O gerador regional deve permitir estação chuvosa, seca, frequência de frentes,
  sucessão de dias frios e variação espacial contínua. Expor previsão para
  autores e, se permitido pelo jogo, para NPCs. A primeira versão pode receber
  chuva do exterior e perder vapor para o exterior. Fechar o ciclo de vapor,
  condensação, nuvens e chuva gerada pela própria bacia exige outro estágio.

### C2 • Temperatura e fase

- Amostrar temperatura do ar em °C, umidade relativa em 0–1, altitude, vento,
  exposição ao sol e cobertura de nuvens. Partir de uma referência regional,
  gradiente de altitude configurável, curvas diária e sazonal e anomalias locais.
  Vincular a luz à cena para o sol considerado pela simulação coincidir com o visível.
- Manter temperatura de superfície com inércia por material. Integrar aquecimento
  solar, sombra, troca com ar e água, vento e resfriamento evaporativo. A superfície
  de uma rocha ao sol pode derreter neve sob o mesmo ar que conserva a neve à sombra.
  Expor fontes locais de calor e frio, com alcance, duração e atenuação.
- Determinar a fração sólida pela condição do ar durante a queda. Começar com
  faixa configurável dependente de temperatura e umidade, permitindo mistura.
  Abaixo da faixa, toda sólida. Acima, toda líquida. Dentro, interpolar suavemente.
  Permitir fase forçada para direção artística e informar a substituição.
  A variabilidade do limiar é documentada por [Jennings et al.](https://pmc.ncbi.nlm.nih.gov/articles/PMC5861046/).
- Ao tocar uma superfície, decidir retenção, fusão ou congelamento pelo estado
  local. Limitar a mudança ao volume disponível e à taxa térmica do intervalo.
  Introduzir histerese para evitar oscilação. Documentar se a taxa é empírica
  ou deriva de um balanço de energia. Granizo, chuva congelante em camadas de ar
  e gelo estrutural sobre lagos exigem modelos adicionais.

### C3 • Da nuvem ao primeiro contato

1. Integrar a intensidade sobre a projeção horizontal coberta no intervalo.
   Uma encosta inclinada não recebe água extra por ter mais área de malha.
   Em células de borda, usar fração de cobertura. Escolher um único domínio
   físico por área quando terrenos, sites ou níveis de detalhe se sobrepõem.
2. Transportar o fluxo pelo campo de vento com resposta e velocidade de queda
   por classe. Flocos, garoa e gotas grandes podem atingir pontos diferentes.
   Transferir pesos entre receptores conservando a soma. Contabilizar deriva
   lateral que entra ou sai da região. Manter água em voo no estoque se houver
   atraso entre geração e chegada.
3. Consultar o caminho inclinado em espaço do mundo. Telhados, pedras, pontes
   e cavernas bloqueiam. Copas deixam passar uma fração. Aplicar interceptação
   de cima para baixo sobre o restante. Uma coluna de altura simples atende
   chão aberto. Vãos e pavimentos sobrepostos precisam de camadas ou interseções
   com a geometria. Invalidar dados de abrigo ao mover, podar, escavar ou construir.
4. Registrar o destino. Cobertura impermeável conduz água à borda, calha ou
   saída indicada. Gotejo e queda de neve de um galho continuam como transferência
   interna. A água sob a ponte pode subir pela corrente mesmo sem chuva direta.
   Para domínios sem receptor, mostrar área descoberta e exigir uma saída
   declarada ou recusar o modo simulado.

## 3. Balanço hídrico e resposta das superfícies

### H1 • Converter intensidade em volume

Para intensidade uniforme durante um intervalo e projeção horizontal de área A,

```text
volume_m³ = intensidade_mm_h × A_m² × segundos / 3 600 000
neve_m³_equivalentes = volume_m³ × fração_sólida
chuva_m³ = volume_m³ − neve_m³_equivalentes
```

**Exemplo de projeto.** A 12 mm/h por 30 minutos, um hectare aberto recebe
6 mm, ou 60 m³. Se 2.000 m² forem lago e os outros 8.000 m² forem encosta,
12 m³ entram direto no lago e 48 m³ caem na encosta. Se desta chegarem 18 m³
ao lago até o instante observado, 30 m³ ainda estão na encosta ou saíram por
vias medidas. Supondo lago de área constante, sem saída nem evaporação, o ganho
de 30 m³ representa 15 mm de elevação. A chegada dos 18 m³ é uma hipótese do
exemplo. Na engine ela depende do caminho, do material e do tempo.

A proporcionalidade pedida vale para o **volume precipitado**. O nível depende
da geometria inundada e do deslocamento de sólidos. A vazão depende do tempo de
percurso e dos estoques a montante, como ilustra a [síntese do USGS sobre
escoamento](https://www.usgs.gov/water-science-school/science/surface-runoff-and-water-cycle).
Um rio pode continuar baixando durante chuva fraca se estiver perdendo mais
água do que recebe. Comparar a mesma bacia com e sem o evento.

### H2 • Um volume, um responsável

- Fechar por intervalo e por bacia em m³ equivalentes de água líquida. Estoque
  inclui água em voo, copas, telhados, filme retido, poros do solo, grãos,
  ferramentas, neve, gelo, água livre e transferências pendentes. Água sob um
  objeto conta pelo líquido real. Excluir o volume do sólido deslocador.
- Calcular `erro = estoque_final − estoque_inicial − entradas + saídas`.
  Entradas incluem precipitação externa, fontes, importações e intervenções.
  Saídas incluem evaporação, sublimação, drenagem profunda para fora do domínio,
  captações e exportações. Quando vapor fizer parte do estoque físico integrado,
  evaporação e condensação passam a ser transferências internas.
- Debitar e creditar juntos, com limite pelo saldo real. Na soma da bacia,
  gotejo, infiltração armazenada, degelo e escoamento entre células se cancelam.
  Nas medições locais, mostrar origem, destino, instante e quantidade. Uma poça
  conectada ao rio é parte da mesma superfície. Evitar somar a poça novamente.
- Preservar o medidor hidráulico atual, restrito ao passo de água, e acrescentar
  um balanço global que comece antes das ferramentas e feche após todas as trocas.
  Expor resíduo numérico separado da água pendente. Acumular em precisão
  suficiente, por exemplo `f64` com compensação da diferença efetivamente
  aplicada à grade. Persistir frações entre passos, inclusive ao salvar.
- Integrar em lote por célula após a atualização do terreno e abertura do
  balanço hidráulico, antes de deslocamento e fluxo. Definir ordem estável para
  fontes, drenos e perdas concorrentes. Ativar regiões antes secas inclusive
  abaixo de 1 mm. Evitar uma chamada a `pour` por gota, um disco por célula e
  o uso das 16 fontes autorais como limite espacial da chuva.

### H3 • Perfis de receptor

| Receptor | Resposta exigida | O que o autor consegue medir |
| --- | --- | --- |
| Rocha, laje, parede | Filme limitado, escorrimento segundo relevo, gotejo em arestas, retenção em cavidades. Perfil distingue pedra porosa e impermeável. | Água retida, saída, tempo de secagem e atrito, se habilitado |
| Solo | Infiltração limitada por água disponível, permeabilidade, tempo e espaço livre nos poros. Saturação gera excesso superficial. Drenagem posterior pode alimentar uma nascente ou sair pela fronteira. | Umidade volumétrica, saturação, infiltração e drenagem |
| Lama e escavação | Água acompanha a parcela removida. Ao compactar, reduzir capacidade e expulsar excesso. Ao depositar, distribuir entre poros e superfície. Integrar erosão e sedimentos opcionais. | Água no corte, na carga e no depósito, sedimento e mudança de cota |
| Poça, lago, rio | Chuva direta entra uma vez na célula. Fluxo real enche depressões, alcança o vertedouro e conecta áreas. A secagem pode isolar poças novamente. | Profundidade, superfície livre, volume, área molhada, velocidade e vazão por seção |
| Copa, gramado, tronco | Interceptação por cobertura, orientação e capacidade. Água atravessa clareiras, acumula, pinga, escorre pelo tronco ou evapora. Vento pode soltar gotas e neve. | Fração que atravessou, carga líquida e sólida, gotejo e água recebida na raiz |
| Objetos móveis e personagens | Receptor opcional acompanha o corpo. Transferir água ao sair de uma área. Se for apenas visual, conservar a deposição física no receptor definido pelo jogo. | Molhamento, exposição, carga e tempo até secar |

A primeira camada de solo pode usar capacidade expressa em mm sobre a coluna.
Na evolução por estrato, derivar a capacidade da espessura e porosidade.
O índice de umidade legado pode refletir a saturação, sem gerar um segundo
estoque. O parâmetro legado `evaporation_mm_h` combina perdas. Manter o caminho
anterior em cenas antigas e exigir migração explícita para perdas discriminadas
antes de ativar infiltração e evaporação climáticas sobre a mesma água.

A água retida em materiais deve ficar visível mesmo sem malha de poça. O filme
já pertencente à profundidade do Earthwork serve de entrada ao material e
continua contabilizado ali. Usar um reservatório de filme separado apenas
onde esse volume ainda não existe. Em rochas soltas, reservar detalhe por
objeto conforme relevância física e agrupar o restante por região conservando
massa. Malhas estáticas comuns precisam de vínculo com uma área de drenagem
para formar poças físicas fora da grade atual.

### H4 • Neve e degelo

- Guardar água equivalente, densidade aparente, temperatura e, quando necessário,
  fração líquida retida. Derivar espessura pela razão entre densidades, seguindo
  a definição de [equivalente de água da neve do NRCS](https://www.nrcs.usda.gov/sites/default/files/2023-03/iMap_Glossary.pdf).
  Com densidade de 100 kg/m³ e água a 1.000 kg/m³, 6 mm equivalentes dão
  60 mm de neve. Compactar para 200 kg/m³ reduz a espessura a 30 mm e conserva
  os mesmos 6 mm de água.
- Acumular em solo, rochas, galhos e coberturas com limites de inclinação,
  aderência e carga. Deslizamento, redistribuição por vento e queda de galhos
  descarregam no destino. Neve sobre água aberta pode fundir na taxa térmica
  local. A camada de gelo, se presente, pode sustentar uma cobertura separada.
- Chuva sobre neve pode ser retida, recongelar ou acelerar drenagem. Degelo
  passa pela mesma infiltração e rede de escoamento da chuva. O fim do evento
  só encerra a entrada. A água acumulada continua evoluindo.
- Distinguir cobertura visual fina de espessura que altera apoio, colisão,
  tração, marcas e navegação. O modo físico precisa publicar a mesma superfície
  para jogador, NPC e veículo. Pegadas podem compactar ou deslocar volume.
  Gelo com capacidade de sustentar um jogador e ruptura por carga fica para
  um incremento próprio.

## 4. Interações além do volume

- **Gases.** Mist pode ler as mesmas condições de umidade, temperatura, vento,
  água e copas. Preservar volumes e cores manuais. A secagem pode elevar um
  sinal local de umidade com atraso e dissipação. Para gases simulados, definir
  por espécie se há arraste ou remoção pela chuva e a respectiva taxa. Um gás
  inerte permanece. Se houver transporte de contaminantes, debitar a massa no
  ar e registrar deposição separada da água. Evitar realimentação instantânea
  entre opacidade, evaporação e precipitação.
- **Vegetação.** Molhar por instância ou grupo de copa, conservando as diferenças
  entre faces expostas e protegidas. Folha caduca ou podada descarrega a água
  antes de perder a identidade. Alterar brilho e movimento pela carga quando
  disponíveis. Depois, ligar consumo pelas raízes, transpiração, vigor, seca,
  geada e habitat do musgo aos perfis biológicos opcionais.
- **Fogo, personagens e IA.** Oferecer consulta e eventos para apagar uma
  fogueira exposta, alterar tração, percepção, ruído de passos, procura por
  abrigo e risco de frio. Separar as regras de gameplay da intensidade de uma
  chama cosmética. Expor limiar de entrada e saída e tempo mínimo para evitar
  disparos repetidos. Respeitar a informação disponível a cada NPC.
- **Imagem e som.** Garoa, pancada, neve seca e úmida com leitura distinta,
  precipitação distante, impactos por material, ondulações superficiais, gotas
  pendentes, rastros e acúmulo progressivo. Áudio local de telha, folhagem,
  pedra e água, atenuado sob abrigo. Evitar gotas dentro de construções e
  flocos atravessando o teto. Ondulações cosméticas não injetam volume.

## 5. Ferramentas de criação e diagnóstico

Entregar as operações MCP antes ou junto com a interface visual, pela mesma API
interna. Os nomes a seguir são propostas. Cada alteração de autoria admite
prévia, aplicação, cancelamento e desfazer. A prévia opera em estado isolado.
Alterações de gameplay têm comando datado e registro para replay.

| Ferramenta | O que o criador faz | Operações MCP sugeridas dentro de `weather` |
| --- | --- | --- |
| Painel Clima | Escolhe modo, semente, perfil regional, calendário, temperatura e umidade. Vê a origem de cada valor. | `inspect`, `set_profile`, `bind_calendar` |
| Mapa meteorológico 3D | Desenha área, pinta intensidade, define altitude e trajetória. Arrasta a frente sobre o relevo e vê a linha de neve. | `put_region`, `put_front`, `remove`, `preview` |
| Linha do tempo | Combina curvas, prevê acumulado por região, inicia ou interrompe evento. Sincroniza prévia com Director. | `put_schedule`, `forecast`, `start`, `stop` |
| Editor de materiais e receptores | Atribui absorção, capacidade, porosidade, inércia térmica, aderência de neve, resposta molhada, gotejo e saída de calha. | `put_response`, `bind_receiver`, `inspect_coverage` |
| Sonda ambiental | Seleciona folha, pedra ou ponto no chão e vê temperatura do ar e da superfície, abrigo, vento, umidade e destino da precipitação. | `sample`, `trace_precipitation` |
| Estação meteorológica | Instala pluviômetro, termômetro, medidor de neve e umidade do solo. Compara séries de pontos e trechos com a vazão do Earthwork. | `put_station`, `read_series`, `earthwork.discharge` existente |
| Inspetor da bacia | Seleciona um rio e vê área contribuinte, chuva direta, água que chegou pela encosta, entradas, estoques, saídas e resíduo por intervalo. | `inspect_catchment`, `balance`, `inspect_cost` |
| Diagnóstico visual | Alterna mapas de abrigo, vento, calor, chuva recebida, saturação, poças, acúmulo e degelo. Destaca receptores inválidos e regiões agregadas. | `set_overlay`, `inspect_coverage` |

**Fluxo de criação.** Selecionar uma bacia e aplicar o preset “Frente fria”.
Ajustar 12 mm/h por 30 min. A prévia mostra 6 mm potenciais nos pontos cobertos
durante todo o evento. Arrastar o limite da frente para cobrir metade do lago
e recalcular a área. Colocar sondas sob uma árvore, em campo aberto e junto
ao rio. Reproduzir, pausar e selecionar a poça. O inspetor deve explicar
de onde veio a água, o que impede a drenagem e a cota em que transborda.

**Consulta para jogos.** Retornar valores, unidades, instante, validade e
resolução efetiva. Distinguir indisponível, seco e apenas visual. Publicar
mudanças de fase, início/fim de precipitação, saturação, inundação e degelo.
Permitir que sistemas de jogo iniciem, desloquem ou dissipem um evento com
as mesmas regras do editor. Admitir chuva artificial, aspersores e emissores
de neve com origem explícita, externa ou debitada de um tanque.

## 6. Simulação, persistência e custo

1. **Passo comum.** Resolver relógio e comandos, condições do ar e vento, depois
   o campo térmico com o estado anterior das superfícies. Considerar a geometria
   já atualizada pelas obras para calcular abrigo e receptores. Distribuir água
   e neve, resolver trocas locais e avançar a hidráulica. Publicar estado
   consistente para os consumidores. Realimentar o ar no intervalo seguinte.
2. **Escala.** Usar campos regionais de baixa resolução para o tempo, setores
   ativos para deposição e grade hidráulica local onde há contato. Agrupar
   copas por cobertura e evitar um estado por folha. Em bacias distantes, manter
   estoques e trânsito por trecho com atraso de drenagem. Na troca de resolução,
   redistribuir o saldo uma vez, preservando a soma e indicando a aproximação.
   Antes desse recurso, limitar explicitamente o domínio simulado aos sites ativos.
3. **Custo.** Sem clima, sem novos passes, varreduras ou buffers de campo.
   Reutilizar mapas de abrigo por revisão de geometria e direção de queda.
   Separar orçamentos de partículas, transparência, mapas de superfície e
   atualização física. Sob pressão reduzir primeiro apresentação. Se a física
   não couber, informar o limite antes de aceitar uma configuração ou sinalizar
   atraso. Não descartar água por distância ou sobrecarga.
4. **Diagnóstico.** Reportar tempo por etapa, memória residente, células
   percorridas, copas agrupadas, interseções, regiões invalidadas, uploads,
   custo GPU, atraso, erro de balanço e qualidade efetiva. Comparar clima
   desligado, visual e simulado na mesma cena, câmera, vegetação e resolução.
   Medir o tick e a apresentação separadamente. A meta integrada de 25–30 FPS
   de EAF-262 no Mac é uma referência futura para o mundo completo.
5. **Continuidade.** Versionar receita de cena separada de estado de partida.
   Salvar relógios, gerador, eventos, campos térmicos, estoques, frações residuais,
   fluxos pendentes e vínculos estáveis. Reconstruir caches e partículas.
   Remover um receptor com água exige transferência explícita ou recusa atômica.
   Trocar para modo visual com água viva requer política de preservação explícita.
6. **Offline e rede.** Mesmas regras no jogo local e no host sem janela.
   O host decide transferências, superfícies físicas e eventos. Clientes recebem
   condições, tempo e alterações relevantes, com estado inicial para entrada
   tardia. Desenham as próprias gotas. Prever reconexão, restauração e replay
   antes de declarar suporte de rede. Uma câmera extra, captura ou mudança
   de qualidade nunca avança a física.

## 7. Ordem proposta e critérios de aceite

Cada etapa inclui autoria, consulta, custo observável e continuidade do estado
introduzido. Os cenários descrevem resultados a observar diretamente na engine.
Valores de tolerância são metas iniciais de projeto, ainda sem medição.

| Etapa | Escopo | Evidência para avançar |
| --- | --- | --- |
| 1 • Bacia local | Temperatura do ar e da superfície, evento manual, mistura chuva/neve, vento, chão aberto, acúmulo, degelo, entrada distribuída em Earthwork e medidores | Quantidade correta em solo impermeável, lago e rio. A opção visual deixa o inventário intacto. A neve libera a água após aquecimento. |
| 2 • Abrigo e materiais | Telhados, rochas, copas, solo com poros, secagem, poças, gotejo e resposta visual e sonora | Chuva inclinada muda o lado molhado. Abrigo seco recebe apenas transferências explicadas. Saturação altera o escoamento e uma escavação muda a drenagem. |
| 3 • Clima vivo | Regiões, calendário, perfis, frentes móveis, calor local, Mist, gases compatíveis, plantas, eventos de jogo e variação de neve | Vale e encosta têm fases simultâneas distintas. O ar reage à secagem, um gás configurado responde à chuva e uma planta continua pingando após o evento. |
| 4 • Mundo contínuo | Bacias conectadas, neve com interação mecânica, transferência entre escalas, persistência ampliada, host e clientes | Mesmas entradas com uma ou várias câmeras. Salvar, atravessar regiões, reabrir e reconectar preservam estoques e efeitos de gameplay. Medições publicadas por configuração. |

### Demonstração sugerida no Vale das Águas

Partir da [cena instrumentada](../examples/vale-dos-rios/README.md#vale-das-águas).
Usar as seções **Canal** e **Rio** junto com um inventário da bacia inteira.
As seções atuais não cobrem desvios escavados fora das faixas. Integrar o fluxo
de cada subpasso para obter m³, pois uma leitura instantânea em m³/s não mede
o volume total que passou.

- **Referência fechada.** Em 100 m² horizontais, sem outras fontes nem perdas,
  12 mm/h por 30 min acrescentam 0,6 m³. Repetir com 24 mm/h dá 1,2 m³.
  Fazer chover só sobre metade da área a 12 mm/h dá 0,3 m³. Meta inicial de erro absoluto
  em cada caso de até 0,1 litro, incluindo as frações pendentes.
- **Garoa.** A 0,2 mm/h por uma hora sobre os mesmos 100 m², manter os 20 litros
  tanto em chão inicialmente seco quanto em lâmina inicial de 1 m. A ausência
  de poça visível no primeiro caso é compatível com o filme de 1 mm. Aplicar
  a mesma meta de erro de 0,1 litro às medições de garoa e degelo.
- **Mistura e degelo.** Dos 600 litros, 40% sólidos dão 240 litros equivalentes
  em neve e 360 líquidos. Compactar mantém os 240. Derreter tudo, sem perdas,
  deixa 600 líquidos. Salvar na metade do degelo e retomar preserva o resultado.
- **Copa e abrigo.** Comparar campo, copa e beiral com vento nos dois sentidos.
  Medir passagem direta, retenção, saída pelas bordas, gotejo e evaporação.
  Com o evento encerrado, a soma da água ainda retida e das saídas acumuladas
  deve explicar a água interceptada. Inspecionar a imagem por baixo da copa.
- **Encosta e canal.** Repetir a frente com solo seco e depois saturado.
  Registrar precipitação, infiltração, pico e atraso da vazão, nível do lago e
  transbordamento da poça. Escavar uma saída e conferir o novo caminho.
  Comparar com o mesmo intervalo sem chuva, mantendo as nascentes existentes.
- **Independência visual.** Repetir o evento com partículas ocultas, câmera
  distante e captura adicional. Comparar os balanços no mesmo instante.
  Registrar separadamente aparência, desempenho e aceite de quem usa a cena.

**Primeira decisão recomendada.** Começar com precipitação prescrita e medida
em uma bacia local, já com as duas fases e derretimento. Isso permite demonstrar
a relação entre litros, temperatura e vazão antes de investir em formação
automática de nuvens, circulação atmosférica ou cobertura planetária.
