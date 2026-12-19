# Componentes de entidade (cena 146)

Um jogo guarda dados seus numa entidade sem editar a engine: combustível, posse da bola, isca no
anzol, ouro de um baú. É o item 1 da [fila da extensão](design/extension-work-queue.md), pela
opção (a) do [modelo de extensão](extension-model.md).

Código: `src/components.rs` (registro, validação, estado e operações),
`src/physics/components_runtime.rs` (leitura e mudança pela simulação) e
`src/engine_components.rs` (o comando).

## Tipo e nome

Um **tipo** de componente é registrado por nome e valida o próprio valor:

```rust
ignis::components::register(|r| {
    r.kind("pesca.isca", std::sync::Arc::new(Isca));
});
```

O tipo implementa `ComponentKind`:

- `validate(value, entity, scene)`: obrigatório;
- `schema()`: esquema JSON do valor, que o MCP mostra;
- `description()`.

Registre antes de carregar cenas que usam o tipo. Os nativos usam o mesmo registro:

| Tipo | Valor |
|---|---|
| `tags` | Lista de até 32 rótulos |
| `number` | Um número finito |
| `contact_force` | Uma configuração por entidade, com `enabled`, intensidade `strength` de 0 a 4 e limite sólido opcional `collides`. Sem sufixo de instância. |

O **nome** de um componente é o tipo, ou `tipo:instância` para usar o mesmo tipo mais de uma vez
na entidade (`number:ouro`, `number:combustivel`). Nomes são rótulos (letras, dígitos e `_ - . :`).
Cada entidade tem no máximo 32 componentes, e cada valor tem no máximo 4096 bytes.

## Na cena

`Entity.components` é um mapa `nome -> valor`, validado ao carregar. Um tipo desconhecido ou um
valor inválido recusa a cena. Modelos de NPC também levam componentes, e quem nasce de um modelo
começa com eles.

```json
{"id": "bau", "components": {"number:ouro": 10, "tags": ["madeira"]}}
```

## Durante o jogo

A simulação guarda só o que mudou: valores postos e componentes removidos, por entidade. O resto
é lido da cena. Essas mudanças vão para o checkpoint nativo (versão 6), para o save portátil
(versão 3) e para o replay (comandos de runtime gravados, com o resumo do estado no fim).

`components {operation}`:

| `op` | Efeito |
|---|---|
| `kinds` | Tipos registrados, com esquema e descrição |
| `inspect {entity?}` | Componentes de uma entidade, ou de todas as que têm algum |
| `set {entity, component, value}` | Põe um valor, validado pelo tipo; gravado no replay |
| `remove {entity, component}` | Tira um componente; gravado no replay |

O cliente remoto não muda componentes: o host é a autoridade.

Um jogo em Rust lê pelo `Simulation`: `component(entity, name)` e `components_of(entity)`.

O componente [contact_force](plant-contact.md) permite a qualquer sistema consultar
a emissão atual com `Simulation::contact_force(id)`. A posição e a velocidade
estão no referencial local da física. Para consultar o limite sólido, use
`Simulation::contact_emitter(id).collides()`. Sem a opção `collides`, o
limite acompanha a emissão ativa. Na superfície planetária, o jogador
pode ajustar esse componente durante a sessão. A redefinição da cena
restaura o valor da entidade.

## Nos programas (versão 18)

- O filtro de consulta `component` seleciona só os candidatos que têm o componente.
- O efeito `component {component, value?}` põe o valor em cada alvo, ou tira o componente quando
  não há `value`. Um valor que o tipo recusa vira `rejected` com `reason: component:<motivo>`.

## Demo

[`examples/components.scene.json`](../examples/components.scene.json) traz um boneco com
`number:ouro` e `tags`, e uma estátua com `tags`.

- O programa `marcar` põe `tags:marca` no alvo pelo efeito.
- O MCP marca a estátua.
- `explosao_marcados` acerta só quem tem `tags:marca`.
- `desmarcar` tira a marca.

`python3 scripts/show_demo.py components` roda a demo.
