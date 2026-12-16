# Sistema de habilidades da Ignis: casos de uso × estado atual

> Desatualizado: comparação de 9 de dezembro, anterior aos programas. A auditoria atual está em
> [auditoria-habilidades.md](auditoria-habilidades.md).

Base: requisitos da Zerobytes (08/12/2026) comparados com o código e os documentos da Ignis (`src/abilities.rs`, `src/projectiles.rs`, `docs/abilities.md` e extensões, `docs/design/rope-and-launched-bodies.md`).
Legenda: **Sim** = atende hoje por dados · **Parcial** = existe, mas limitado · **Não** = falta.

## Arquétipos

| Caso | Estado | O que existe | O que falta |
|---|---|---|---|
| Mago com bola de fogo lenta | Parcial | Projétil reto até 100 m/s, dano composto, área no impacto | Trajetória com gravidade/arrasto como entrega da habilidade (já existe como mecânica `point`, fora das habilidades) |
| Arqueiro (flechas) | Parcial | Projétil reto, mira livre | Balística, carregar e soltar (força proporcional ao tempo segurado), munição como item |
| Soldado com rifle 7,62 | Não | — | Projétil a 850 m/s (limite atual é 100 m/s e 100 m), queda/arrasto, cadência e rajada, recarga e pente, dispersão, hitscan |
| Granada | Não (nas habilidades) | Mecânica `thrown_body` rigid com fuse e explosão (só impulso) | Arremesso como entrega; explosão aplicando efeitos de área; quicar |
| Ninja com corda e lâmina na ponta (kusarigama / dardo de corda) | Não (nas habilidades) | Corda XPBD, corpo lançado preso, `stuck`, recolher | Entrega "corpo com corda"; efeitos no impacto da ponta; puxar alvo/puxar-se; balançar a corda |
| Guerreiro com espada | Não | — | Golpe corpo a corpo: forma de varredura (arco, cápsula da lâmina) sincronizada com a animação, janela de acerto, combo, bloqueio/aparar |
| Teletransporte | Não | — | Efeito de movimento: teleporte, dash, blink, knockback, puxar, com validação de destino |
| Metamorfo | Não | Atributos e buffs temporários | Trocar corpo/modelo/colisor/conjunto de habilidades por duração |
| Druida: área no chão com cura ao longo do tempo | Sim | Área persistente fixa com pulsos de cura, por ponto mirado | — |
| Pescador (vara) | Não (nas habilidades) | Mecânicas de corda, anzol, boia, água e eventos | Habilidade que lança, recolhe e solta usando a corda; origem na vara (item) |
| Prince of Persia (parkour, rebobinar tempo) | Não | — | Ações de movimento autorais; manipulação do tempo está fora do escopo atual |

## Mecânicas transversais

| Requisito | Estado | Observação |
|---|---|---|
| Instantânea, com ou sem cooldown | Sim | `cast_ticks` 0, `cooldown_ticks` 0..3600 |
| Preparação (cast) e canalização | Sim | Cobrança no início ou por pulso, interrupção |
| DoT / HoT | Sim | Agenda periódica, refresh ou independente, dissipável |
| "Protection over time" (escudo que absorve) | Não | Não existe escudo/absorção; um buff de `damage_received.multiplier` é só uma aproximação |
| Mistura (dano inicial + DoT + buff) | Parcial | Uma definição repete a mesma lista em todos os pulsos; não há fases distintas (impacto ≠ periódico) |
| Tipos de dano múltiplos com percentual | Parcial | Componentes com tags registradas pelo jogo e quantidades absolutas; não há "60% fogo / 40% gelo" de um total |
| Armas com tipos de dano | Não | Não existe item/arma; os componentes estão na habilidade |
| Área, projétil, aura | Sim / Parcial | Área instantânea e persistente, aura só no próprio autor, até 9 alvos |
| Buffs e debuffs | Sim | Atributos abertos por chave, contribuições temporárias, filtros por tags |
| Custo em energia principal, energia especial ou ambas | Sim | Até 8 custos em recursos do catálogo |
| Custo em vida ou proteção | Não | Vida não é recurso de custo; só dá para "causar dano em si mesmo" como efeito |
| Custo em vida dos outros (roubo) | Não | Não há efeito que use o resultado de outro (dano aplicado → cura) |
| Mesmo executor para jogador, NPC e MCP | Sim | — |
| Novos efeitos e entregas sem editar a engine | Não | Enums fechados; registro de plugins Rust escolhido mas não implementado |
| Limites (64 definições, 9 alvos, 8 efeitos) | Parcial | Limites de laboratório, não do produto |

## Lacunas estruturais (as que mudam o design)

1. **Composição fechada.** Efeitos (9) e entregas (2) são enums. Cada caso novo exige mudar a engine.
2. **Sem fases nem eventos dentro da habilidade.** Não dá para dizer "no impacto: dano; no fuse: área; ao entrar na água: evento".
3. **Sem itens/armas como fonte.** Uma habilidade não sabe de onde vem nem herda parâmetros da arma.
4. **Sem efeitos físicos e de movimento.** Teleporte, dash, empurrar, puxar, metamorfose.
5. **Sem corpo a corpo.** Golpes ligados à animação.
6. **Entrega física desconectada.** Corda, corpo lançado e água existem como mecânicas, mas as habilidades não os usam.
7. **Escudos, roubo de vida e custos em vida.** Faltam no modelo de vitalidade.
