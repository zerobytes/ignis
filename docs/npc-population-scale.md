# Escala explícita de NPCs — NPC v1

Preflight após apresentação95/105/protocolo3. Migração não pode presumir que
1.000Players provam1.000NPCs: percepção, reconhecimento, comunicação, planejamento
e geradores têm custos próprios. Primeiro teto128NPC e1024atores totais,4096entidades.
Capacidade autorada por cena com default8 mantém reserva e identidade antigas após
normalização; versões antigas recusam opt-in novo. Não ampliar só uma constante.

Dimensionar membros de gerador pela capacidade real, relatórios pela população,
perfis físicos por NPC+template. Preservar ordem InstanceId, lifecycle, quotas
por fonte, FIFO e limite de ação por fase; ordens de grupo continuam transações
limitadas, não dividir silenciosamente para caber. Perfil comum mantém esforço de
planejamento e decisões; não degradar cegamente sensores e fazer falso alvo perdido.

Visão/som usam broadphase do mesmo snapshot anterior à física e narrowphase exato.
Consulta visual tem operador any, áudio compõe transmissores em ordem autoral para
não mudar arredondamento/empates; candidatos da árvore não são autoridade de alvo.
Fallback linear em chamadas públicas sem índice; oráculo existente mantém contrato.
Sem navmesh universal ou planejamento pesado para128unidades simultâneas prometido.

## Checklist prévio

1. Inventário de arrays/máscaras/índices, não mexer limites8 de objetivos/efeitos.
2. Capacidade e scratch por mundo; reusar Vec e evitar cópia de todos membros por tick.
3. IDs u16/Reference/vidas; total<=1024, membros/budgets validados antes do nascimento.
4. BVH compartilhado e kernel exato; conhecimento somente após sensores autorizados.
5. Ruído/ações/rotina/origens/efeitos já têm tetos, manter diagnósticos de limitação.
6. Render separado; truncamento visual não altera simulação e não é prova de FPS.
7. Offline permanente, transporte opcional sem alterar protocolo por mera capacidade.
8. Cena/replay versionados, default8 para passado; falha não consome identidade.
9. Uma prova crítica de slots altos/reuso/gerador/replay e carga concreta, não teste por flag.
10. Registrar memória/custos/tempo de simulação do cenário medido e limites restantes.

## Implementação e revisão depois do código

Scene96/replay106/protocolo3; Scene.npc_capacity/SetNpcCapacity e operação de lote.
Default8 preserva cenas antigas; opt-in 1..2048 (era 1..128) com total de jogadores e NPCs <= 4096 (era 1024) e 4096 entidades. Ver [escala de entidades](#escala-de-entidades-14-de-dezembro-de-2026).
Gerador target_alive pode alcançar capacidade; attempts_per_cycle continua1..8,
32pontos/8geradores, não criar rajada128nascimentos numa fase. Membros Vec dimensionados
uma vez, movidos para estado local e devolvidos sem clonar lista por tick; read limitado128.
Relatórios Vec reutilizado por mundo, identidade e ordem existentes preservadas.
Perfis terrestres limitados a128NPC+16templates, deduplicados como antes.

1. Arrays8 de membros/relatórios removidos; limites8 de efeitos/objetivos/rotinas
   mantidos por domínio. Passagem autorada ainda até8participantes por piso/gargalo.
2. Buffer de relatórios reservado uma vez; membros movidos com mem::take, sem heap novo no tick.
3. Capacidade u16/slots u16/referência+vida; rejeição de redução preserva mundo/identidades.
4. BVH compartilha snapshot e flags agregados de bloqueio visual/sonoro. Narrowphase
   intacto, candidatos de som ordenados por máscara4096bits/512bytes local sem alocação.
5. Custo de percepção ainda NPC×atores para classificação/visibilidade, mais pistas
   próximas. Não amostrar cegamente e inventar perda de alvo; inteligência já limita
   planejamento/cadência/objetivos, traits não são alterados pelo número de atores.
6. Renderer continua separado, sem prova de FPS; não dimensionar avatar pelo limite autoral32.
7. Nenhuma conta/servidor obrigatório; continuous mantém zero históricos de input.
8. Vetores de gerador admitem JSON antigo8, novo formato/versão em Scene/replay.
9. Uma prova crítica nova compara linear×espacial para100NPC/500Players, slots>=500,
   rádio>8, gerador24membros, débito/reuso sem herança, erros de capacidade e replay.
10. Custos mantidos: reconhecimento/conhecimento por NPC×slots, KCC de todos os corpos,
    planejamento síncrono com budgets e tempos finitos;128 é teto do recorte, não promessa
    de128planejamentos pesados simultâneos a60Hz ou de1000NPCs.

## Evidência e carga

Buildd39d26100daa70f7:59Rust/7alvos (58integração+1oráculo BVH),9MCP/35grupos,
checkalltargets/Clippy lib/bin/exemplo/prova-Dwarnings/fmt/Python/diff. Logs
npc-scale-*.log, report MCP e exemplo npc-population-scale.scene.json salvoMCP.
Receita compartilhada examples/support/npc_scene.rs e executável de prova npc_load:
100NPC/500Players/628slots,600KCC grounded,500jogadores com input real e ataques,
50NPCs com visão/ampla+rádio/ataque e50com visão1m/audição/pistas anônimas, perfis0/.5/1.
120ticks:71450dano/custos exatos,5181passos e50NPCs ouvindo, históricos todos0.

P95simulação31,559→18,576ms; total18,706ms na repetição com flags da BVH, mesmos
resultados. Medidas locais não isolam toda atividade externa e não garantem60Hz,
FPS/render/WAN/combate arbitrário. Sem renderer/rede/avatares nessa carga, sem
inteligência artificialmente desligada nem sensores substituídos por resultados prontos.
Persistência e demonstração final do programa149 permanecem.

## Escala de entidades (14 de dezembro de 2026)

Os tetos subiram para que uma cena tenha mais de mil NPCs:

| Limite | Antes | Agora |
| --- | --- | --- |
| NPCs por cena (`npc_capacity`) | 128 | 2048 |
| Jogadores e NPCs juntos (`MAX_ACTORS`) | 1024 | 4096 |
| Portadores de influência | 1024 | 4096 |
| Pacotes de influência por tick | 256 | 2048 |
| Concessões, execuções e disparos de programas por tick | 1024 | 4096 |
| Execuções vivas de um programa (`budget.max_live`) | 256 | 2048 |
| Pedidos de programa por tick | 64 | 1024 |
| Documento JSON (cena, replay) | 8 MiB | 64 MiB |

O conjunto de atores (`ActorSet`) é um mapa de bits do tamanho de `MAX_ACTORS`. Ele é gravado
como lista de palavras, e uma lista menor, de saves com o teto antigo, é completada com zeros.

Com mil NPCs, apareceram custos que cresciam com N² ou com N vezes o número de concessões.
Todos foram trocados por índices, sem mudar o resultado:

- **Ofertas de programa por NPC.** Cada consulta de concessões e controles varria todas as
  concessões do documento, e havia uma por NPC. Agora existe um índice por entidade, montado com
  o documento.
- **Percepção.**
  - Cada NPC testava todos os atores. Uma grade de 16 m, montada uma vez por tick, entrega só os
    que a visão alcança, mais os marcados para ele.
  - Os candidatos passam pelo mesmo teste de sensor, na mesma ordem do catálogo, e a contagem de
    hostis elegíveis continua a da varredura completa.
  - Posições e oclusão são lidas pelo índice espacial, por índice de entidade, em vez do mapa por
    id.
- **Programas.**
  - Execuções terminadas saem numa só passada, em vez de uma remoção por vez.
  - As recusas do tick são lidas uma vez, e não uma varredura de eventos por pedido.
  - O ator de um pacote de influência é achado pela referência, não por busca linear.

A prova é [`examples/npc-stress-1300.scene.json`](../examples/npc-stress-1300.scene.json):

- 25 acampamentos, cada um com 26 inimigos e 26 aliados, somando 1300 NPCs;
- todos atacando com recarga de 0,5 s, bem acima de um combate real;
- nível de detalhe por distância ao jogador.

Tick médio em release, numa máquina com 14 núcleos dividida com outras compilações:

| | 1 thread | 14 threads |
| --- | --- | --- |
| Antes, sem LOD | — | 67 ms |
| Antes, com LOD | — | 23,7 ms |
| Agora, sem LOD | 14,9 ms | 8,4 ms |
| Agora, com LOD | 10,5 ms | 8,2 ms |

"Antes" já inclui os tetos subidos, porque a cena não carregava com o teto de 128. Os números de
"antes" vêm da primeira medição, com o golpe sem recarga.

Determinismo:

- Para conferir, compilei um build de referência só com os tetos subidos. Replays gravados nele
  com 1 thread rodaram no build otimizado com 14 threads.
- Bateram as 87 cenas de exemplo de NPCs, programas e combate.
- Bateu também a cena de 1300 com e sem LOD, nos dois sentidos.

### Chefe mundial

[`examples/world-boss-raid.scene.json`](../examples/world-boss-raid.scene.json) prova a escala
num combate denso, numa arena de 64 × 64 m:

- um chefe de 4 × 6 m que golpeia o hostil mais próximo;
- a cada 10 s, o chefe invoca quatro capitães, até oito, por um programa de invocação;
- 600 jogadores, 400 heróis aliados e 200 lacaios, somando 1209 atores;
- todos dentro da visão de todos.

Linhas de visão agora percorrem uma árvore só com os bloqueadores de visão, em vez da árvore de
combate inteira. A resposta não muda, porque a pergunta é se algum bloqueador corta a linha. O
tick médio em release:

- com 1 thread, caiu de 29,4 ms para 17,9 ms;
- com 14 threads, caiu de 8,0 ms para 7,1 ms.

`scripts/show_demo.py boss` confere as invocações e grava `artifacts/world-boss-raid.png`.

