# Conceitos que as habilidades devem aos NPCs

Esta nota é só análise. Ela não muda código nem as habilidades antigas.

O sistema antigo de habilidades (`src/abilities.rs`, `src/ability_policy.rs`) e os NPCs (percepção,
audição, reconhecimento, memória, rádio, objetivos, mente, tática) cresceram juntos. Várias regras dos
NPCs dependem de dados que hoje moram na definição plana da habilidade ou no executor dela. Quando os
NPCs passarem a usar programas ([programs.md](../programs.md)), essas regras precisam continuar
valendo.

Aqui estão os **conceitos**, não a implementação. Para cada um:

- de onde vem hoje;
- o que ele exige de uma habilidade;
- qual peça nova o carrega (ou qual peça falta).

A ordem em que cada conceito entra está em [abilities-work-queue.md](abilities-work-queue.md).

## Princípio que atravessa tudo

O NPC só sabe o que um sensor entregou. Hoje isso significa:

- visão confirmada no tick atual;
- som anônimo com posição;
- relato de rádio;
- conhecimento próprio, ou onisciência autorada e rotulada.

Inspeção, recibos, eventos de programa e o registro privilegiado de efeitos **não** são percepção. O
sistema novo emite muito mais informação (eventos de programa, recibos de influência, eventos de
mecânica). Nenhuma dessas filas pode virar sensor por acidente. Cada estímulo que um NPC percebe
precisa sair por um canal sensorial explícito, com limite e proveniência.

## 1. Assinatura perceptiva

| Hoje | Conceito | No sistema novo |
|---|---|---|
| Efeito `noise {radius}` (0,1–100 m), só em entrega direta e canal; projéteis, áreas e agendas recusam ruído. Cota de 16 por ator e tick, teto slots × 16, fila `Domain::Ability` consumida pelos sensores no tick seguinte | Uma ação **emite estímulos** que os sensores leem: som com raio, posição e tick, anônimo (não identifica o emissor, só serve para ignorar o próprio som) | Falta a peça **Estímulo**: emissão declarada em estágio, portador, impacto e status. Som `{raio, intensidade?, anônimo}` e visual `{raio, duração, revela_emissor}`. Sai pela mesma fila limitada que os sensores já leem. Um efeito `stimulus` registrado mais campos de portador (`on_launch`, `on_impact`, `while_alive`) |
| Passos (`footsteps`) e ruído manual em filas próprias | Domínios de ruído com IDs que não colidem (`noise::Domain`) | Novo domínio ou subdomínio para programas, com a mesma cota por fonte. O eco de um impacto conta para o instigador, para a cota, e não para a posição oculta dele |
| Nenhum estímulo visual além da presença do ator | Clarões, fumaça e brilho de um portador não existem | **Estímulo visual** (clarão que chama atenção como o som, mas exige linha de visão do ouvinte até o ponto) e **portador visível**: um projétil luminoso pode ser visto e revela a direção de origem, não a identidade |

## 2. Evidência para escolher alvo

| Hoje | Conceito | No sistema novo |
|---|---|---|
| `TargetCandidate` só é entregue depois de observação visual confirmada no tick (FOV, pitch, alcance, oclusão por `blocks_vision`, reconhecimento gradual `acquire/decay`) | **Requisito de evidência**: que conhecimento autoriza agir sobre um alvo | Campo de decisão do programa ou da política do NPC: `evidence: vision_current \| memory \| sound_point \| report \| self \| omniscient`. O padrão para alvo ator é `vision_current`. Fica na **política de uso do NPC**, não no programa: o jogador mira o que quiser |
| `spatial_aim: observed_point` congela a posição vista no início do cast em `Aim::Point`, com `aim_observation` (ator, tick, fonte). Durante o cast exige visão contínua do mesmo candidato; não rastreia em voo | **Mira congelada** com proveniência; revalidação no fim do cast | `Execution` precisa guardar a proveniência (`aim_observation`) e permitir que o NPC exija **visão contínua até disparar** (condição de manutenção em `charge`/`channel`). A seleção `point` do programa recebe o ponto congelado, não o ID |
| Rádio, memória e som não fornecem vida nem posição atual para iniciar | O conhecimento indireto serve para investigar, não para disparar | O seletor `target` do programa, vindo de um NPC, recusa alvo sem evidência corrente (`rejected: no_evidence`). Seletores `point` e `direction` aceitam ponto de memória ou de som só quando a política permitir (por exemplo, granada no último ponto ouvido) |
| Interromper e dissipar só consultam a execução ou os efeitos do alvo depois da visão confirmada | **Leitura de estado alheio** só com evidência | Status e execuções de outro ator, lidos pela IA, passam pelo mesmo filtro. A política vê `statuses` do alvo só se ele está visível agora |

## 3. Metadados que a IA lê para decidir

| Hoje | Conceito | No sistema novo |
|---|---|---|
| `selection`, `range`, `relation`, `costs`, `affordable`, `cast_ticks`, `cooldown_ticks`, `requires_below` | **Ficha de decisão**: o que o NPC precisa saber antes de tentar, sem executar | Derivável do programa (`range`, `costs`, `cooldown`, `activation`, alcance do primeiro estágio, relação do filtro). Uma **ficha compilada** por programa e fonte (depois de parâmetros e patches), consultada sem efeitos colaterais |
| `vitality_below {source\|target, basis_points}`, `allies {ranking, include_self}`, `require_dispel_match`, `approach {margin}` | Condições da política, separadas da definição | Ficam na política do objetivo `use_program`. `require_dispel_match` vira "algum status do alvo tem tag que um `dispel` do programa remove". Ranking de aliados igual |
| A política decide se cura ou ataca pela escolha autoral do slot, não deduz | **Papel declarado**: o jogo diz para que serve | Campo opcional `role` (`offense`, `heal`, `control`, `mobility`, `defense`, `utility` e tags livres) e `expects` (por exemplo "dano ≈ X de fogo", "aplica `atordoado`"), estimado da ficha. A IA pode pontuar, mas nunca inferir efeito escondido |
| `mind` pontua fugir, responder, habilidade, rotina e esperar, com histerese | Utilidade usa só dados aceitos | A ficha alimenta a utilidade; o custo em barras de influência entra como "posso pagar" |
| `CastMovement::{Free, Interrupt{speed_tolerance}, Lock}`, `interruptible`, `channel` | Como o cast convive com movimento e interrupção | Programas têm `hold`, `channel` e `cancel`, mas não têm **política de movimento durante o cast** nem `interruptible`. Faltam: `cast_movement` no programa e o efeito `interrupt` respeitando `interruptible`. Atordoar já cancela |
| Reservas de apoio por grupo (`npc.cooperation`) coordenam curas | Coordenação sem sensor global | Reserva por recibo de evidência, para programas com `role: heal` |

## 4. Relações, oclusão e território

| Hoje | Conceito | No sistema novo |
|---|---|---|
| `relation: Option<Attitude>` na habilidade; relações direcionais de facção | Filtro de relação | Já existe nos filtros `query` e `chain` (`relation`). Falta validar o seletor `target` contra a relação declarada do programa para NPCs |
| `blocks_vision`, raios de oclusão na visão | Oclusão para ver e para atingir | Visão continua dos sensores. O programa ganha `line_of_sight` opcional no seletor (alvo precisa estar visível do lançador para entregar instantâneo) |
| `territory` filtra posições observadas | Limites autorados de onde agir | A política do NPC aplica território ao ponto ou ao alvo do programa |

## 5. Status e meios que mudam a percepção

| Conceito | No sistema novo |
|---|---|
| Invisibilidade e camuflagem | Status com **modificador de percepção**: multiplica o alcance a que o portador é visto, o ganho de reconhecimento (`acquire`) e talvez a oclusão. Lido pelos sensores como atributo do alvo, nunca como sua posição |
| Silêncio de passos, furtividade | Modificador do raio dos passos e dos estímulos sonoros que o portador emite |
| Cegueira e surdez | Status no **observador**: reduz alcance de visão ou de audição, ou zera |
| Fumaça | **Meio** (`media`) ou volume de portador com tag que bloqueia visão (ocluir raios de visão que atravessam) e não bloqueia som |
| Flashbang | Estímulo visual + sonoro no impacto e status `cego`/`surdo` em quem estava com linha de visão ou dentro do raio |
| Revelar (marca, sinalizador) | Status no alvo que dá visão confirmada a quem o aplicou ou ao grupo por N ticks, rotulada como fonte própria (`mark`) e não como onisciência |

## 6. Barras, vitalidade e recibos

| Hoje | Conceito | No sistema novo |
|---|---|---|
| Recursos por ator (`energy`, `focus`) e custos inteiros | O NPC sabe o próprio saldo | Barras de influência. A ficha diz "pode pagar" com a mesma regra do runtime, incluindo `fallback` |
| Vida própria sempre conhecida; vida alheia só sob visão | Leitura de vida | Igual, sobre a barra ligada à vitalidade |
| Recibos `damage_components` | Resultados auditáveis | Recibos de influência por componente (já existem). A IA não lê recibos de outros como percepção; reage a dano sofrido pelo próprio recibo (o alvo sabe que foi ferido, não por quem) |

## Peças que faltam (resumo)

1. Estímulo (som e visual) emitido por estágio, portador, impacto e status, com cota e domínio.
2. Ficha de decisão compilada por programa e fonte.
3. Política `use_program` no objetivo do NPC: evidência, aliados, limiar de vida, dispel, aproximação, território e mira congelada.
4. Proveniência da mira e manutenção de visão durante o cast.
5. `cast_movement`, `interruptible` e o efeito `interrupt` nos programas.
6. Modificadores de percepção em status (ver, ser visto, ouvir, ser ouvido) e meios que ocluem visão.
7. Marca ou revelação como fonte de evidência rotulada.
