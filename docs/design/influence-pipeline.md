# Pipeline de influência: dano, cura e qualquer alteração de barra

Estado: proposta conceitual, sem código. É uma continuação da [arquitetura](abilities-architecture.md).

## 0. O princípio

Na Ignis não deve existir um "sistema de dano". O que existe é um mecanismo genérico pelo qual **uma coisa influencia as barras de outra coisa**. Dano, cura, recarga de mana, desgaste de durabilidade, aquecimento e encharcamento são todos o mesmo fenômeno com parâmetros diferentes.

Esse mecanismo precisa funcionar de dois jeitos, com o mesmo código:

- **Explícito:** uma habilidade fechada monta a influência ("bola de fogo causa 40 de fogo").
- **Emergente:** a influência nasce das propriedades das coisas quando elas interagem fisicamente (um cubo de gelo atinge uma cabeça). Nenhuma habilidade é necessária.

No segundo caso, as "habilidades" do estilo GTA aparecem naturalmente: pegar uma cadeira e bater com ela em alguém funciona porque a cadeira tem massa, dureza e um perfil de emissão, e porque a pessoa tem barras e um perfil de recepção.

## 1. Vocabulário

| Termo | Definição |
|---|---|
| **Bar** (barra) | Um Resource de qualquer entidade: vida, mana, escudo, durabilidade, temperatura, combustível, moral. Qualquer entidade pode ter barras (jogador, NPC, animal, armário, cadeira, porta, árvore). **A engine não define nenhuma barra:** o jogo cria quantas quiser, com o nome que quiser ("vontade de tomar coca-cola"), com capacidade, valor inicial, variação por tempo (sobe ou desce sozinha), limiares que emitem eventos e roteamento. "Vida" é só uma convenção que pode vir num modelo pronto |
| **Nature** (natureza) | Tag que descreve *o que* é a influência: `concussão`, `corte`, `perfuração`, `gelo`, `fogo`, `veneno`, `elétrico`, `vital`, `arcano`. Hierárquica (`elemental.gelo`). O jogo registra as suas |
| **Polarity** (polaridade) | Sentido da influência sobre a barra: `subtrai` (dano, dreno, desgaste) ou `soma` (cura, recarga, reparo) |
| **Component** | Uma parcela: `{quantidade, natureza(s), polaridade, barra alvo opcional}` |
| **Packet** (pacote) | Conjunto de componentes que nasce de uma única causa e é resolvido como uma transação |
| **Emitter** | Regra intrínseca de uma entidade que gera componentes quando algo acontece com ela (contato, pulso, entrada num meio) |
| **Receptor** | Perfil intrínseco de uma entidade que transforma componentes recebidos: resistência, imunidade, conversão, roteamento para barras |
| **Layer** (camada) | Barra que intercepta componentes antes de outra (escudo antes da vida, armadura antes da carne) |
| **Causer / Instigator** | O causador físico (o cubo de gelo) e quem está por trás dele (quem jogou). São distintos e os dois ficam no pacote |

## 2. Atributos intrínsecos em qualquer coisa

Atributos não pertencem a "personagens". Qualquer entidade tem atributos, e o significado de cada um é dado pelas peças que o consultam.

Atributos ligados à influência se dividem em três grupos:

- **Físicos** (L2, já úteis para a física): massa, dureza, afiação, material, temperatura, elasticidade.
- **De emissão:** como a coisa causa influência. Exemplo: `emite.concussão = f(massa, velocidade relativa, dureza)`.
- **De recepção:** como a coisa sofre influência. Exemplo: `resiste.gelo.subtrai = 80%`.

Origem dos valores (todos somados pelo mesmo agregador de modificadores):

1. **Base da entidade:** a espada nasce afiada e o homem das neves nasce resistente a gelo.
2. **Coisas presas a ela,** pelo grafo de Anchors e Links da arquitetura. O anel no dedo contribui para quem o usa. A espada empunhada herda a força de quem a segura. Cada Link declara quais atributos propaga e em que direção.
3. **Status:** encharcado, em chamas, abençoado.
4. **Meio e ambiente:** dentro da água, `elétrico` ganha bônus e `fogo` perde.

A regra 2 é o que tira a necessidade de "sistema de itens" com lógica própria: um item é só uma entidade presa a outra, e o grafo de ligações decide o que se propaga.

## 3. Emissores: de onde vem o pacote

Um Emitter é um dado anexado a uma entidade:

```
emitter {
  quando: contato | pulso | entrada_em_meio | evento | explícito
  filtro: condições sobre o contexto (velocidade relativa > 3 m/s, ângulo, quem é o alvo)
  componentes: [ {natureza, polaridade, quantidade: Value} ]
}
```

A quantidade é um **Value** (literal, atributo, curva ou expressão do contexto). Ela lê o contexto da interação: massa, velocidade relativa, área de contato, carga da habilidade, atributos do instigador.

Exemplos:

| Entidade | Emitter |
|---|---|
| Cubo de gelo | contato: `concussão = massa × v_rel² × dureza × k`; contato: `gelo = 5 × temperatura_abaixo_de_zero` |
| Espada | contato com a lâmina: `corte = afiação × v_lâmina × força_do_portador`; contato com o cabo: `concussão` pequena |
| Cadeira | contato: `concussão = massa × v_rel²` (a mesma regra genérica de qualquer objeto rígido) |
| Fogueira | pulso a cada 0,5 s em quem estiver dentro: `fogo = 3`; e `temperatura +` em soma |
| Poção de mana | explícito, ao consumir: `vital.mana = 50`, polaridade soma |
| Bola de fogo (habilidade) | explícito, no impacto: `fogo = 40`; `concussão = 10` |

Habilidades fechadas são só emissores explícitos disparados por um programa (L4). Armas e objetos são emissores por contato disparados pela física (L2). **O pacote resultante é o mesmo nos dois casos** e passa pelo mesmo pipeline.

Uma regra genérica de impacto (`concussão` por energia cinética) pode ser registrada como emissor padrão de qualquer corpo rígido. Assim qualquer objeto atirado machuca sem nenhuma configuração, e a configuração serve só para ajustar ou desligar.

## 4. O pipeline

Cada etapa é uma peça registrável. A ordem é um dado do projeto (com um padrão da engine), não código.

```
 1 Emissão        → o causador monta o pacote (emissores + programa)
 2 Emissor        → modificadores do causador e do instigador (força, buffs, anel)
 3 Interface      → fatores do contato: zona do corpo, ângulo, penetração, material atingido
 4 Recepção       → perfil do receptor por (natureza × polaridade): resistência, imunidade, conversão
 5 Roteamento     → para qual barra vai cada componente
 6 Camadas        → barras que interceptam antes (escudo, armadura)
 7 Aplicação      → altera as barras com limites (0..capacidade), uma transação
 8 Resultado      → recibo por componente: pedido, aplicado, absorvido, convertido, excedente
 9 Reações        → eventos (quebrou, morreu, congelou, derreteu) que disparam outras coisas
```

Detalhes por etapa:

**2. Emissor.** Multiplicadores e somas filtrados por natureza e polaridade. Exemplo: "+25% em `fogo` que subtrai". O crítico entra aqui como um modificador com probabilidade, usando RNG com semente.

**3. Interface.** Só existe quando houve contato físico. Fatores registráveis: `zona` (cabeça ×2), `ângulo` (golpe de raspão reduz), `penetração` (o projétil perde quantidade por material atravessado), `material atingido` (corte em pedra vale quase nada).

**4. Recepção.** É uma tabela indexada por (natureza, polaridade). As operações possíveis são:
- `resistir x%`: reduz.
- `vulnerável x%`: aumenta.
- `imune`: zera.
- `converter`: troca natureza ou polaridade. Gelo cura o homem das neves; dano de fogo vira `temperatura +` numa pedra.
- `refletir`: cria um novo pacote de volta ao instigador, dentro do Budget.

Como a chave inclui a polaridade, "resiste a *dano* de gelo" não afeta "*cura* de gelo", exatamente como você descreveu.

**5. Roteamento.** Cada entidade declara para qual barra vai cada natureza. Um humano manda `corte`, `gelo` e `concussão` para `vida`, e `vital.mana` para `mana`. Uma cadeira manda quase tudo para `durabilidade`. Uma estátua manda `concussão` para `durabilidade` e ignora `veneno` (não tem barra roteada, então ele é descartado e registrado). Um componente pode também fixar a barra explicitamente (`dreno de mana`).

**6. Camadas.** Uma barra pode declarar que intercepta outra para certas naturezas. Exemplos: escudo mágico absorve tudo que vai para `vida` até zerar; colete absorve 70% de `perfuração`, perde durabilidade e repassa o resto. O escudo da lista de casos (R3, "Protection over Time") é só uma barra com camada mais uma agenda que a recarrega.

**7. Aplicação.** Todas as parcelas de um pacote, depois das transformações, são somadas por barra e aplicadas uma vez, com o arredondamento e os limites já usados hoje na Ignis.

**8. Resultado.** O recibo traz o que foi pedido, aplicado, absorvido por camada, convertido e excedente (overkill). Roubo de vida, geração de fúria, ultimates por dano causado e a interface leem o recibo, nunca o pedido.

**9. Reações.** Eventos como `barra_zerou { entidade, barra }`, `componente_aplicado { natureza }` e `limiar_cruzado`. A cadeira com `durabilidade = 0` emite `quebrou`, e uma regra do jogo ou da engine troca a cadeira por pedaços (uma Assembly). O cubo de gelo que recebe `fogo` acumula `temperatura +` e emite `derreteu`.

## 5. Caso completo: cubo de gelo

Contexto: alguém joga um cubo de gelo de 2 kg a 10 m/s.

| Etapa | Humano | Homem das neves |
|---|---|---|
| 1 Emissão | `concussão 40`, `gelo 10` (ambos subtraem) | Igual |
| 2 Emissor | Instigador com +10% em arremessos: `concussão 44`, `gelo 11` | Igual |
| 3 Interface | Acertou a cabeça ×1,5: `concussão 66`, `gelo 16` | Igual |
| 4 Recepção | Sem resistência | `gelo` subtrai: resiste 80% → `gelo 3`. `concussão` sem alteração |
| 5 Roteamento | Os dois vão para `vida` | Os dois vão para `vida` |
| 6 Camadas | Sem escudo | Sem escudo |
| 7 Aplicação | `vida −82` | `vida −69` |
| 8 Resultado | Recibo por componente | Recibo mostra 13 de gelo resistido |

Se fosse uma habilidade "cura glacial" (`gelo`, polaridade soma), a resistência de 80% do homem das neves não se aplicaria, porque ela é indexada por (gelo, subtrai).

## 6. Onde isso encaixa nas camadas

| Peça | Camada | Observação |
|---|---|---|
| Atributos físicos e Contact | L2 Mecanismos | A física calcula velocidade relativa, ponto, normal, material |
| Bar, Nature, Component, Packet, Receptor, Layer | L3 Núcleo | Independente de como o pacote chegou |
| Emitter por contato, pulso ou meio | L3 consumindo eventos de L2 | Não exige programa |
| Emitter explícito | L4 Programas | A habilidade só monta o pacote |
| Propagação por Anchor e Link | L2 + L3 | O grafo de ligações é o mesmo da física |
| Regras de reação (quebrar, derreter) | L3 ou L6 | A engine dá os eventos; o jogo decide o significado quando quiser |

## 7. Relação com o que já existe na Ignis

- `damage_components` com tags e os multiplicadores `damage_dealt` e `damage_received` são as etapas 1, 2 e 4, limitadas: só subtraem, só vão para a vida, só existem dentro de habilidades.
- `vitality` é uma barra especial. Na proposta, ela vira uma barra como qualquer outra, com um evento `barra_zerou` que o jogo (ou um padrão da engine) interpreta como morte.
- O `Effect::Resource` atual já é um componente com polaridade, mas sem natureza nem recepção.

## 8. Decisões em aberto

1. **Natureza com hierarquia.** `elemental.gelo` herda resistências de `elemental`? Recomendo que sim, com a regra mais específica vencendo.
2. **Várias naturezas por componente.** Um componente pode ser `gelo` e `perfuração` ao mesmo tempo (estilhaço de gelo), ou ele deve ser dividido em dois? Hoje a Ignis permite várias tags por componente.
3. **Ordem de recepção com várias tags.** Resistências se multiplicam, se somam, ou vale a maior?
4. **Emissor padrão de impacto.** Todo corpo rígido machuca por energia cinética por padrão, ou só os que declaram um emissor?
5. **Propagação pelos Links.** Quais atributos propagam por padrão (força do portador para a arma, anel para o portador) e quais exigem declaração?
