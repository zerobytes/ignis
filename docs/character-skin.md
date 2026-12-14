# Pele procedural

`Material.skin` desenha pele sem textura pintada: tudo é calculado por pixel a
partir das coordenadas de repouso (em metros), então o padrão acompanha o corpo
animado. Vale para qualquer asset com pele; o MakeHuman publicado é o caso usado
na demo das raças.

```json
{"kind": "set_material", "asset": "man__body", "material": {"skin": {
  "melanin": 0.32, "pheomelanin": 0.35, "hemoglobin": 0.5, "seed": 1,
  "regions": [{"bones": ["oris01", "oris05", "oris03_L", "oris03_R"], "blood": 0.9}]
}}}
```

## Canais

| Campo | Faixa | Efeito |
| --- | --- | --- |
| `melanin` | 0..1 | pigmento marrom-preto: de muito clara a muito escura |
| `pheomelanin` | 0..1 | pigmento vermelho-amarelo: calor do tom |
| `hemoglobin` | 0..1 | sangue sob a superfície: de rosada a avermelhada |
| `tint` | 0..2 por canal | multiplicador para tons não humanos (orc verde) |
| `pores` | 0..1 | profundidade dos poros, visível de perto |
| `wrinkles` | 0..1 | sulcos finos cruzados da superfície |
| `freckles` | 0..1 | densidade de sardas, em grupos |
| `veins` | 0..1 | veias azuladas largas e suaves, só em pele clara |
| `mottling` | 0..1 | manchas de pigmento e sangue em escala de centímetros |
| `oiliness` | 0..1 | brilho da oleosidade |
| `scattering` | 0..1 | luz que atravessa a pele: o limite da sombra fica avermelhado e macio |
| `creases` | 0..1 | escurecimento das dobras, medido da curvatura da malha de repouso |
| `regions` | até 16 | cor local pela influência dos ossos: `blood` e `melanin` de -1 a 1 |
| `seed` | u16 | variação do padrão |

A cor vem de uma absorção simples por melanina, feomelanina e sangue; a cor da
entidade é ignorada. Poros, sulcos e saliências mudam só a normal e somem antes
de serrilhar, conforme o tamanho do pixel. O especular usa F0 0,028 com
rugosidade variando por oleosidade e poros. O vermelho enxerga uma normal mais
suave e passa do terminador (aproximação de espalhamento sob a superfície), e a
sombra na pele é amostrada fora da superfície com um núcleo largo, para não
pegar acne no limite.

As regiões e as dobras são calculadas uma vez por geometria, rig e pele, e vão
para o shader na cor do vértice. Os parâmetros da pele ocupam as primeiras
entradas de `segments` do material na GPU, que a pele não usa; o layout do
material não cresce.

## Regiões do MakeHuman

Ossos usados na demo: lábios `oris01`, `oris05`, `oris03_*`, `oris07_*`
(`blood` 0,9); nariz `levator06_*` (0,25); bochechas `risorius03_*` (0,35);
pálpebras e olheiras `oculi01_*`, `orbicularis03_*`, `orbicularis04_*`
(`blood` 0,15, `melanin` 0,08); pontas dos dedos e dos pés (0,2).

## Limites

- Sem cabelo, sobrancelha nem cílios: são as próximas peças.
- A malha do MakeHuman é suave; rugas de expressão e definição muscular fina
  pedem relevo por região ou malha mais densa.
- O primeiro desenho depois de mudar `scene.wgsl` compila o shader principal
  (cerca de 2,5 min no Mac de desenvolvimento); depois fica em cache.
