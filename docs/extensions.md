# Comandos registráveis

Um jogo acrescenta operações próprias ao dispatcher compartilhado, e cada uma aparece no MCP como
uma ferramenta própria. É o item 2 da [fila da extensão](design/extension-work-queue.md).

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

## Nativo

`ignis.registries` lista tudo o que está registrado, da engine e do jogo:

- comandos;
- componentes;
- formas, portadores, efeitos e fontes de mira dos programas;
- peças da influência e das criaturas.

As peças nativas usam o mesmo registro que um jogo usa.
