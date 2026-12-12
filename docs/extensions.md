# Comandos e sistemas registráveis

Um jogo acrescenta operações próprias ao dispatcher compartilhado, e cada uma aparece no MCP como
uma ferramenta própria (item 2 da [fila da extensão](design/extension-work-queue.md)). Também
acrescenta sistemas que rodam a cada tick numa fase declarada da simulação (item 3).

Código: `src/extensions.rs` (registro e o comando nativo) e `src/engine_components.rs`
(execução e gravação no replay).

## Registrar

```rust
ignis::extensions::register(|r| {
    r.command("pesca.fisgar", std::sync::Arc::new(Fisgar))?;
    Ok(())
})?;
```

O tipo implementa `CommandKind`:

| Método | Para quê |
|---|---|
| `description()` | Uma linha para o cliente MCP |
| `schema()` | Esquema JSON dos parâmetros; `ignis::extensions::schema_of::<T>()` deriva de um tipo |
| `execute(&mut Engine, params)` | Valida os parâmetros antes de mudar algo e executa; `ignis::extensions::parse::<T>()` lê os parâmetros num tipo com `deny_unknown_fields` |
| `recorded()` | Gravado no replay como ele mesmo (padrão `false`) |

O nome é também o nome da ferramenta MCP: de 1 a 64 letras, dígitos, `_`, `-` e `.`, e nunca
`engine_command`. Registre antes de servir o MCP, para que o cliente veja a ferramenta.

## Chamar

- Pelo dispatcher (janela, MCP, código): `extension {name, params}`.
- Pelo MCP, direto: `tools/list` mostra `engine_command` e uma ferramenta por comando registrado,
  com a descrição e o esquema dele; em `tools/call`, os argumentos são os parâmetros.

## Replay

- **Comando que só emite outros comandos** (`recorded() == false`): os comandos que ele emite
  pelo `Engine::execute` se gravam sozinhos, como se o cliente os tivesse mandado.
- **Comando que muda o estado direto** (`recorded() == true`): fica gravado como ele mesmo, com os
  parâmetros, e o que ele emite por dentro não é gravado de novo. Ele precisa ser determinístico,
  porque o replay o executa outra vez no mesmo tick.

## Sistemas

```rust
ignis::extensions::register(|r| {
    r.system("pesca.mordida", std::sync::Arc::new(Mordida))?;
    Ok(())
})?;
```

`SystemKind` tem `phase()`, `description()` e `step(&mut Simulation)`. As fases são:

| Fase | Quando |
|---|---|
| `after_programs` | Depois da influência e dos programas, antes de os atores andarem |
| `before_physics` | Depois dos atores (NPCs, jogadores, navegação), antes dos corpos rígidos |
| `after_physics` | Depois dos corpos rígidos, da mecânica e das pedras granulares, antes dos gatilhos |
| `end_of_tick` | Por último, depois da apresentação |

Regras:

- Dentro de uma fase, os sistemas rodam em ordem de nome.
- Um sistema roda em todo tick de toda cena, inclusive no replay, por isso precisa ser
  determinístico.
- O estado dele fica em componentes de entidade, que são salvos e reproduzidos, e nunca nele mesmo.
- Ele lê e escreve pela simulação:
  - `component`, `components_of` e `apply_component`;
  - `positions` e `tick`;
  - `act(action)`: valida e enfileira uma ação da mecânica, como `mechanics act`.
- O tempo de todos os sistemas aparece na fase `extensions` do perfil por tick
  (`inspect_performance`).
- Sem sistema registrado, o tick não toca no registro.

## Nativo

`ignis.registries` lista tudo o que está registrado, da engine e do jogo:

- comandos;
- sistemas, com a fase de cada um;
- componentes;
- formas, portadores, efeitos e fontes de mira dos programas;
- peças da influência e das criaturas.

As peças nativas usam o mesmo registro que um jogo usa.
