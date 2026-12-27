# Criar terrenos com as ferramentas da Ignis

Com o campo opcional [`hydrography`](hydrography.md), a receita escava leitos e calcula nascentes, vazões, lagos e pontos de transbordamento. Use `inspect` para consultar a rede e `sample_surface` para conferir um ponto. A operação `watershed` de Planet3 usa o mesmo gerador e ativa a água permanente no modo de superfície.

Para suavizar margens no planeta, ajuste `region.bank_detail` de 0 a 4. O valor
zero mantém a grade original. Cada nível adicional pode reduzir pela metade o
espaçamento entre pontos da margem. Com uma grade de 6,08 m, experimente 2
para chegar a 1,52 m ou 4 para chegar a 38 cm. Confira `terrain_vertices` e
`water_triangles` em `inspect_planet_runtime` e recalcule a posição inicial
com `query_planet_placement` depois de alterar o relevo.

Para que a corrente acelere nas descidas e perca velocidade aos poucos em
trechos planos, defina `region.settings.current_decay_m` no planeta ou
`hydrography.current_decay_m` no Terrain Workshop. Com o valor 9, após
9 metros de trecho plano com vazão constante, resta cerca de 37% da energia
extra que veio de montante. Um valor maior prolonga esse efeito. Omitir o
campo mantém o cálculo baseado apenas na vazão e na seção do leito.

Para curvar o curso, experimente `meander` em 0,85. O valor aceita de 0 a 2
larguras locais do canal. A inclinação e a proximidade das nascentes e dos
lagos limitam a curva. Para que todo curso permanente publicado chegue
a um lago, ative `lake_bound`. Esses dois campos ficam em `region.settings`
no planeta e em `hydrography` no Terrain Workshop.

Para variar o leito, adicione `channel_form` no mesmo local que `meander`.
Experimente `{"width_variation":0.4,"soil_depth_m":2.5,"bedrock_erodibility":0.1}`.
A largura muda ao longo do curso e a saída do lago se abre aos poucos. O
canal se aprofunda no lado externo das curvas. A escavação pode atingir
`incision_m` no solo. Neste exemplo, depois de 2,5 m de solo, cada metro
adicional de escavação potencial remove 10 cm de rocha. A receita representa
um perfil já formado. O painel **Rios e lagos da região** mostra estimativas
de largura e volume removido. No planeta, use `bank_detail` acima de zero
para amostrar a curva entre os pontos da grade. Consulte os
[parâmetros e limites](hydrography.md#variable-channel-sections).

Para variar a espessura do solo e formar depósitos, inclua em `channel_form`
o campo `"geology":{"rock":"granite","soil_variation":0.7,"deposit_m":0.6,"stone_spacing_m":3,"stone_detail":1}`.
No modo de superfície do planeta, isso também gera pedras fixas com colisão.
Use `boulder_diameter_m` para controlar o tamanho máximo nominal dos blocos.
Em `stone_detail`, os níveis 0, 1 e 2 fixam 20, 80 e 320 triângulos por
pedra. O nível 3 prioriza as maiores e chega a 1.280 triângulos por bloco.
Ele preserva as posições e usa a mesma geometria para imagem e colisão.
Os grãos pequenos do cascalho recebem cor e relevo no material da superfície.
Para reduzir o custo, use `stone_detail` zero ou aumente `stone_spacing_m`.
Omitir o espaçamento mantém o relevo e o material sem pedras individuais.
Consulte os [controles do leito](hydrography.md#channel-geology).

Para planejar o leito, os afloramentos e a vegetação de margem, consulte
[Como o rio forma o leito e as margens](references/rivers/formacao-de-rios.pt-BR.md).
O guia distingue os recursos atuais das propostas de geração.

Inclua a bacia receptora na região. Com `lake_bound` ativo, os trechos
que só desaguariam fora da região ficam sem leito permanente.
O relatório mostra a quantidade desses segmentos em `excluded_boundary_reaches`.
Sem lagos elegíveis, essa opção deixa a região sem rios permanentes.
Na barra, X e Z correspondem ao mapa da bacia e Y é a altitude do centro
do jogador. O MCP apresenta os mesmos valores em `chart_xyz_m`.

[Contrato completo e limites técnicos](terrain-creator-guide.md).

A receita `.ignis-landscape` guarda a autoria. A cena guarda o resultado gerado.
Podemos partir de alturas esculpidas/manuais ou das operações procedurais existentes.
Tudo abaixo está disponível pelo MCP; um painel visual específico ainda não existe.

## Ordem de trabalho

1. **Escala e composição:** defina a área em metros, alturas e a direção das cadeias.
   Em `Ridge`, `width_meters` é o comprimento ao longo do azimute;
   `depth_meters` é a largura transversal.
   Use cristas, depressões, canais e máscaras antes de acrescentar ruído fino.
2. **Deformação:** `warp` curva o desenho. Comece com amplitude pequena em relação
   ao período; muita deformação pode estreitar ou dobrar os acessos pretendidos.
3. **Drenagem e erosão:** inspecione bacias e escoamento. Comece com poucas passagens.
   Proteja os paredões se quiser preservar patamares; processe uma região com margem.
4. **Pedras:** escolha o tamanho das placas e a incidência. Só depois escolha a
   resolução necessária para representar a menor lasca desejada.
5. **Materiais:** misture camadas gradualmente pela inclinação, altura, umidade
   e temperatura. Consulte os pesos, em vez de tentar acertar tudo apenas pela cor.
6. **Publicação:** escolha plano ou esfera, posição, colisão e um prefixo exclusivo.
   Guarde a receita e inspecione também da altura do personagem.

## Controles principais

| Quero alterar | Controle |
|---|---|
| Quanto da parede tem o padrão | `pattern.coverage` (0..1; incidência, não porcentagem exata de área final) |
| Quantidade de fraturas secundárias | `pattern.density` |
| Tamanho das placas principais | `pattern.scale`, `layer_meters`, `block_meters` |
| Profundidade do relevo | `pattern.intensity`, `relief_meters` |
| Direção estrutural | `bedding_slope`, `joint_shear` |
| Onde o detalhe rochoso começa | `wall_start_degrees`, `wall_full_degrees` |
| Menor detalhe geométrico representável | `resolution_meters` |
| Curvas do terreno em grande escala | `warp.amplitude_meters`, `period_meters` |
| Desgaste das encostas | `thermal_iterations`, `thermal_rate`, `talus_degrees` |
| Incisão e deposição nos canais | `fluvial_iterations`, `erodibility`, `sediment_capacity`, `deposition_rate` |
| Preservar paredes dos patamares | `cliff_protection_degrees` |
| Transições de materiais | Janelas e `feather` de cada camada |

`coverage=0` mantém o sólido base. `intensity=0` suprime o relevo.
`density=0` desliga os cortes secundários.
Aumentar densidade não é a mesma coisa que aumentar a resolução: uma cria cortes;
a outra permite representá-los. Células pequenas demais aumentam bastante o custo.

Nas pedras planas isoladas, `extraction="planar_union"` preserva os planos por
união geométrica, eliminando os artefatos de grade daquele modelo. A alternativa
`dual_contouring` mantém o experimento anterior. Terrenos volumétricos gerais
continuam tendo limitações em junções complicadas e detalhes menores que a grade.

## Patamares e acessos

As alturas3–15m continuam relativas ao nível anterior. Para acessos independentes,
use Terrain5 e `settings.access_layout={"seed":991,"scatter_degrees":180}`.
Cada ligação pode aparecer em outro lado ou coincidir com a anterior. O terreno
não precisa formar uma única subida contínua. A opção ausente mantém a lógica antiga. Os caminhos consultados são da fonte,
antes de uma deformação/erosão externa do workflow.

A largura lateral da passagem não é a distância disponível para subir. Um desnível
alto precisa de uma encosta longa para ficar transitável. `inspect_accesses` mostra
cada ligação; `sample_surface` permite consultar inclinação e altura. Isso não
certifica automaticamente o caminho de um NPC com uma capacidade específica.

## Exemplos prontos para editar

```sh
python3 scripts/author_terrain_workshop.py --recipe examples/terrain-workshop/valley.ignis-landscape --output artifacts/terrain-workshop/valley
python3 scripts/author_terrain_workshop.py --recipe examples/terrain-workshop/terraces.ignis-landscape --output artifacts/terrain-workshop/terraces
python3 scripts/author_dual_rock.py --recipe examples/terrain-workshop/rock-controls.recipe.json --output artifacts/rock-controls
```

Posições usam células de1024m e offsets em `[0,1024)`. Por exemplo, x=-72m
é célula=-1 e offset=952, nunca offset negativo na célula0.

O primeiro exemplo cobre2×2km, com cadeias e drenagem. O segundo é um recorte
local de96×96m para inspecionar pedras e patamares; não é limite de tamanho do mundo.
`--inspect` calcula o relatório e salva a receita sem publicar a malha.
Os comandos geram capturas sem abrir nem trazer o jogo para o primeiro plano.

No MCP, comece por:

```json
{"op":"terrain_workshop","operation":{"kind":"describe"}}
```

Use `inspect` para o relatório; `sample_surface` para alturas, inclinações, bacias
e pesos; `process` para obter uma fonte Terrain compatível com as ferramentas
existentes. Os valores de `sample_surface` são do raster processado, antes do
detalhe volumétrico; não são normais finais de colisão. `query_ground_traversal`
inspeciona o trajeto do ator na geometria final. `save_recipe` e `load_recipe` mantêm a autoria editável.
`publish` aplica o resultado em uma transação com undo. Para refazer uma publicação,
`replace_existing=true` substitui as peças daquele prefixo, incluindo colisões.

## O que significa “realista” aqui

A drenagem respeita relações de escoamento da região e transporta sedimento; não é
uma simulação completa de água, tectônica ou de milhares de anos. As bordas da
região são saídas de drenagem: não processe chunks independentes fingindo que
seus rios se conectarão sozinhos. Use a mesma região de análise com margem.

Os materiais são misturados e assados em mapas de amostras PBR. Não é mistura
arbitrária de shaders em tempo real nem mistura de micro-normais. Resolução do
material e da geometria são controles distintos; ambas têm custo de memória.

Plano e esfera usam o mesmo fluxo de autoria e depois o mesmo adaptador radial
já existente. Isso ainda não liga o novo processamento ao streaming global do
planeta. Aparência final e performance de jogo continuam exigindo inspeção no
contexto do jogo; não decorrem apenas da ferramenta conseguir gerar a malha.

[Checklist estático de performance](terrain-workshop-performance.md).

## Quebrar os cantos das pedras

`rocks.edge_wear` é opcional. Ele remove material dos encontros convexos entre
planos das placas, criando faixas de corte e lascas. Não é apenas suavização de
normais e não arredonda toda a pedra. As áreas planas maiores continuam presentes.
A ferramenta isolada `publish_fractured_rock` aceita o mesmo objeto em
`settings.edge_wear`, usando `extraction="dual_contouring"`.

```json
"edge_wear": {
  "seed": 81477,
  "width_meters": 0.8,
  "irregularity": 0.65,
  "period_meters": 2.8,
  "incidence": 0.9,
  "chip_frequency": 0.65,
  "chip_size_meters": 1.2,
  "chip_depth_meters": 0.65
}
```

- `width_meters`: profundidade normal do plano que trunca a aresta; a largura
  aparente na face depende do ângulo entre as faces.
- `irregularity` (0..1): variação contínua desse corte; `period_meters` controla
  a extensão dessa variação ao longo da aresta.
- `incidence` (0..1): seleção determinística dos pares de faces que recebem corte.
  Não representa uma porcentagem exata da área visível.
- `chip_frequency` (0..1): chance de haver uma lasca por intervalo de comprimento
  `2*chip_size_meters`; não é quantidade por metro. Zero remove apenas as lascas.
- `chip_size_meters`: meia extensão máxima da lasca ao longo da aresta.
- `chip_depth_meters`: profundidade adicional máxima; a profundidade total pode chegar a
  `width_meters*(1+irregularity)+chip_depth_meters`. Cortes maiores podem apagar
  placas inteiras e revelar o núcleo de suporte; isso é uma escolha de autoria.
- `seed`: mantém a escolha de arestas, a variação e as lascas reproduzíveis.

Comece com corte largo e pouca irregularidade. Depois acrescente lascas. Use um
recorte pequeno com resolução de no máximo metade da largura do corte e do
raio das lascas. Abaixo disso, elas podem desaparecer ou ficar serrilhadas; a
ferramenta avisa, sem aumentar silenciosamente a resolução ou os orçamentos.

Ausência do objeto ou `incidence=0` conserva o campo anterior. Não use
`planar_union` com desgaste espacial ativo: essa modalidade é recusada, pois o
corte varia ao longo da aresta. O corte não corrige frestas entre peças nem
interseções côncavas, e não certifica a topologia da extração volumétrica.

Exemplos editáveis: `examples/terrain-workshop/edge-wear.ignis-landscape`
(recorte do maciço) e `examples/terrain-workshop/edge-wear-rock.recipe.json`
(pedra isolada). A quantidade das fraturas segue em `pattern.density`;
`edge_wear` controla o desgaste dos encontros delas, separadamente.

## Menos blocos, mas toda a parede coberta

Para a pedra isolada, use `settings.continuous_cover=true` e mantenha
`pattern.coverage=1`. Aumente `layer_meters` e `block_meters` para obter menos
blocos e maiores, sem usar uma máscara que deixa a base lisa exposta.

Esse modo limita a excursão dos planos inclinados conforme o relevo, de modo
que aumentar a largura/altura das placas não faça suas faces recuarem para trás
do núcleo. As camadas de suporte se sobrepõem. O desgaste é controlado por
`edge_wear`; as antigas faces de bevel constante não são acrescentadas nesse
modo. Ausência/false preserva o posicionamento anterior.

Exemplo: `examples/terrain-workshop/large-block-cover.recipe.json`.
O gerador de terreno também aceita `rocks.continuous_cover=true`, com
`rocks.pattern.coverage=1`, usando placas sobrepostas e excursão frontal limitada
pelo relevo. A parametrização é adaptada ao campo do terreno, não uma cópia
de malhas da pedra isolada. Cortes exagerados ainda podem apagar
placas e revelar o suporte; a extração continua com seus limites de resolução.
