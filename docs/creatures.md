# Criaturas: esqueleto semântico e locomoção reativa

Etapa 1 do sistema de criaturas (desenho completo no documento de design do
projeto). Uma criatura é um **plano de corpo semântico** ligado a um rig: partes
de tipos registrados (`pelvis`, `spine`, `neck`, `head`, `limb`, `tail`, `wing`,
`ear`, `jaw`, `digits`, `appendage`), cada uma com os ossos que ocupa,
parâmetros e comportamentos. Nada no runtime conhece nomes de ossos humanos:
uma `tail` funciona num cão, num dragão ou num humanoide, e o que muda é o
parâmetro do comportamento.

## Formato

`Scene.creatures` (cena 145) guarda documentos `creature::Document` versão 1;
`Entity.creature` aponta um jogador ou NPC para um deles. Uma entidade com
criatura não usa `avatar`: a criatura substitui a caixa e a apresentação antiga.

```json
{"version":1,"id":"human","asset":"creation_body","reference_height":1.8,
 "parts":[
  {"id":"pelvis","kind":"pelvis","bones":["root"]},
  {"id":"spine","kind":"spine","parent":"pelvis","bones":["spine05","spine04","spine03","spine02","spine01"],
   "behaviors":[{"kind":"level","params":{"slope":0.3,"max_degrees":12}},{"kind":"breathe"}]},
  {"id":"head","kind":"head","parent":"spine","bones":["head"],"behaviors":[{"kind":"look"}]},
  {"id":"leg_l","kind":"limb","parent":"pelvis","side":"left",
   "bones":["upperleg01_L","lowerleg01_L","foot_L"],"params":{"role":"support","pole":[0,0,-1]}}
 ],
 "gaits":[
  {"name":"idle","clip":"los_idle","speed":0},
  {"name":"walk","clip":"los_walk","speed":1.6,"stride":1.44,
   "contacts":[{"part":"leg_l","stance":[0,0.6]},{"part":"leg_r","stance":[0.5,0.1]}]}
 ],
 "attachments":[{"asset":"eye_L","bone":"head"}]}
```

- `limb` tem três ossos (raiz, meio, ponta) e `role` `support`, `free` ou `wing`.
  O lado de dobra (`pole`), a altura da sola e o eixo normal saem da pose de
  repouso; `footprint`, `clearance`, `reach` e `step` são ajustáveis.
- `toes` (opcional) lista os ossos que dobram juntos na bola do pé (o primeiro
  segmento de cada dedo, ou um osso só). Com eles o membro pode se apoiar na
  ponta: o calcanhar sobe `ball_degrees` (padrão 40) em torno da linha da bola
  e os dedos dobram de volta, rentes ao chão. A sola é dividida em calcanhar e
  ponta, cada ponto no espaço do osso que o carrega.
- Um contato de marcha pode pedir `"support": "ball"` (andar ou ficar na ponta
  dos pés). Sem pedido, o pé usa a ponta sozinho quando a sola inteira não cabe
  num piso (beirada curta, ripa estreita); o calcanhar sobe o quanto precisar
  para não bater no que está atrás.
- `mode` (`walk`, `sneak`, `run`) restringe uma marcha ao modo em que o ator se
  move; as marchas do modo atual substituem as sem modo, e a troca é suave.
- Marchas (`gaits`) em velocidade crescente dentro de cada modo; a primeira com `speed: 0` é a
  postura parada. `stride` é a distância de um ciclo; `contacts` diz em que
  fração do ciclo cada membro de apoio está no chão.
- A validação recusa ossos que não descendem do pai, ossos repetidos entre
  partes, tipos e comportamentos não registrados e contatos em membros que não
  são de apoio.

## Comando `creature` (MCP e editor)

| Operação | Efeito |
| --- | --- |
| `inspect` | tipos de parte e comportamentos registrados, documentos, atores |
| `template` | plano base (`humanoid`, `quadruped`) para copiar e ligar |
| `rig_summary` | hierarquia, posições de repouso e lados do rig de um asset |
| `validate` | compila um documento sem mudar a cena |
| `put` / `remove` | edição de cena com desfazer |
| `import_gltf` | importa um `.glb`/`.gltf` com pele: malha, rig, pesos e animações (reamostradas no tick, chaves reduzidas por `tolerance_degrees`) |
| `derive` | raça por proporção: nova criatura escalando `length` e `girth` de cada parte, mais `scale` geral |
| `report` | estado atual de um ator: marchas, fase, pés plantados, folga de cada sola ao chão (`contacts`), eventos de passo |

Fluxo pensado para IA: `rig_summary` → `template` → preencher os ossos →
`validate` → `put` → `report` com a cena rodando.

## Pipeline por quadro (visual, fora da simulação)

1. Velocidade medida pelo deslocamento real do corpo; mistura de marchas por
   velocidade; fase única avançada pela distância percorrida (sem patinar).
2. Direção suave com limite de giro; NPC parado usa a direção da percepção.
3. Comportamentos de postura (`level`, `look`, `breathe`, `counterbalance`).
4. Apoios: pé em apoio fica preso ao chão do mundo, revalidado por sondagem; o
   pé em balanço prevê onde vai pousar e passa por cima de calcanhar e ponta
   (quinas de degrau, pedras). Parado, um pé longe de onde a pose quer
   reposiciona com um passo curto.
5. A pélvis desce só o que a perna precisa para alcançar; IK de dois ossos.
   Quando o controlador sobe ou desce o corpo de um degrau num tick, quadris e
   pés ficam onde estavam no mundo e a pélvis se acomoda.
6. Contato: o contorno real da sola (vértices mais baixos do pé e dedos na
   pose de repouso) é testado contra o mundo depois do IK. Nenhum ponto fica
   abaixo do chão sob ele; um pé apoiado que paira desce até o chão. A busca
   de apoio desloca o pouso ao longo da passada para a sola caber inteira num
   piso (fora da quina, longe do espelho do degrau).
7. Comportamentos secundários (`spring`, `wag`) e eventos de passo.

Comportamentos e tipos de parte são registros nomeados
(`creature::registry::register`), como os programas.

## Importar personagens (glTF)

`import_gltf {path, asset}` lê a primeira pele do arquivo. A pose de ligação
vira a pose de repouso; escala na hierarquia (armaduras em 0,01, comuns em
exportações) é retirada porque os ossos são rígidos, sem mudar o resultado da
pele. Animações são amostradas a 60 Hz e só ficam as chaves que a
interpolação linear não reproduz dentro da tolerância. O chão do modelo vai
para y = 0. Depois: `rig_summary` no asset, `template`, ligar os ossos,
`validate`, `put`. O glTF olha para +Z; ajuste `orientation` do documento se
o rig não olhar para −Z.

## Raças por proporção

`derive {creature, id, asset, proportions}` gera um corpo novo a partir de uma
criatura: cada parte semântica recebe `length` (ao longo dos ossos) e `girth`
(espessura), e `scale` aplica um fator geral. A malha é deformada osso a osso
pelos pesos, a pose de repouso e as translações dos clipes são esticadas no
espaço do pai, e os anexos (olhos) acompanham o osso. O resultado é um asset
comum com rig rígido e uma cópia do documento ligada a ele, com
`reference_height` recalculada. A caixa física do ator define a altura em que
a criatura é desenhada: use a `reference_height` derivada como altura do ator.

Exemplos usados na demo, a partir do humano: elfo (`scale` 1,06; pernas 1,1 de
comprimento e 0,85 de espessura), anão (`scale` 0,78; pernas 0,72 e 1,35;
tronco 1,4 de espessura; pescoço 0,6), orc (`scale` 1,1; braços 1,12 e 1,4;
tronco 1,35; pescoço 0,7 e 1,5). `girth` engorda carne e osso juntos; formas
finas (músculo, orelha pontuda, presas) pedem morfos ou partes próprias.

## Pele

Ver [pele procedural](character-skin.md) e [pelos](character-hair.md).

## Limites desta etapa

- Importação só de glTF (sem BVH/FBX); o quadrúpede é a próxima etapa.
- A apresentação antiga (`avatar`, IK de `avatar_support`) segue para quem não
  usa criatura; será removida quando os jogos migrarem.
- Escalada, transpor muro e equilíbrio ficam para a etapa de ações de
  travessia.
