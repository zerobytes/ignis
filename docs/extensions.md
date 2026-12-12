# Comandos, sistemas e versões das extensões

Um jogo acrescenta operações próprias ao dispatcher compartilhado, e cada uma aparece no MCP como
uma ferramenta própria (item 2 da [fila da extensão](design/extension-work-queue.md)). Também
acrescenta sistemas que rodam a cada tick numa fase declarada da simulação (item 3) e declara
a versão dos próprios dados, que a cena guarda (item 4).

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
  - `mechanics_events_after(seq)`: os eventos da mecânica (impactos, meios, cordas, elos) depois de
    uma sequência. O sistema guarda a última sequência lida num componente, e assim o replay lê os
    mesmos eventos.
  - `act(action)`: valida e enfileira uma ação da mecânica, como `mechanics act`.
- O tempo de todos os sistemas aparece na fase `extensions` do perfil por tick
  (`inspect_performance`).
- Sem sistema registrado, o tick não toca no registro.

## Versão dos dados de uma extensão

```rust
ignis::extensions::register(|r| {
    r.extension("pesca", std::sync::Arc::new(Pesca))?;
    Ok(())
})?;
```

`ExtensionKind` tem `version()` (1 ou mais) e `migrate(from, &mut Scene)`. Por padrão, `migrate`
recusa.

- Uma peça pertence a uma extensão quando o nome começa com `<extensão>.`: `pesca.isca` pertence a
  `pesca`. Isso vale para componentes e para formas, portadores, efeitos e fontes de mira
  `custom` dos programas.
- Ao entrar no motor (`normalize`), a cena registra em `extensions` (cena 147) a versão atual de
  cada extensão declarada cujos dados ela usa: `{"pesca": 2}`.
- Ao carregar uma cena, antes de validar:
  - extensão não registrada: a cena é recusada;
  - versão mais nova que a do build: a cena é recusada;
  - versão mais antiga: passa pelo `migrate` da extensão e fica com a versão atual.
- Checkpoint, save portátil e replay levam a cena com essas versões e exigem as mesmas, como já
  exigem o mesmo build.
- Nomes com ponto cujo prefixo não é uma extensão declarada continuam valendo, sem versão.

## Prova: um jogo de pesca por fora

O crate `../ignis-pesca` fica fora deste repositório e monta uma vara de pesca e um arpão só com
peças registradas e dados:

- versão `pesca` 1;
- componentes `pesca.isca`, `pesca.linha` e `pesca.arpoado`;
- portador `pesca.lance`;
- efeito `pesca.arpoar`;
- sistema `pesca.mordida`, que ouve os eventos da mecânica;
- comando `pesca.fisgar`.

O `scripts/prova.py` dele lança a vara, espera a mordida, fisga e dispara o arpão. Replay,
checkpoint e save portátil dão o mesmo estado, e a cena salva guarda `{"pesca": 1}`.

## Nativo

`ignis.registries` lista tudo o que está registrado, da engine e do jogo:

- comandos;
- sistemas, com a fase de cada um;
- extensões, com a versão de cada uma;
- componentes;
- formas, portadores, efeitos e fontes de mira dos programas;
- peças da influência e das criaturas.

As peças nativas usam o mesmo registro que um jogo usa.

`ignis.extensions` agrupa as mesmas peças pela extensão que as declara: o nome antes do primeiro
`.`, quando ele é uma extensão registrada.

- Cada extensão traz:
  - a versão;
  - a versão que a cena gravou (`scene_version`);
  - se a cena a usa;
  - as peças, sendo os comandos com descrição, esquema e se são gravados no replay, e os
    sistemas com a fase.
- `engine` traz as peças nativas e as que não têm extensão declarada.
- `scene` traz as versões gravadas na cena e as extensões que ela usa sem estarem registradas
  (`missing`).

No jogo de pesca, a leitura mostra `pesca` v1, gravada na cena e usada, com:

- o comando `pesca.fisgar`;
- os componentes `pesca.arpoado`, `pesca.isca` e `pesca.linha`;
- o portador `pesca.lance`;
- o efeito `pesca.arpoar`;
- o sistema `pesca.mordida`.

## Painel Extensões

O menu **Extensões…** do editor abre o painel com a mesma leitura de `ignis.extensions`:

- cada extensão, com a versão, a versão gravada na cena e se a cena a usa;
- as peças da extensão por tipo;
- as peças do motor;
- um aviso quando a cena usa uma extensão que não está registrada.

**Executar…** num comando abre um formulário gerado do esquema dele. **Executar** manda
`extension {name, params}`, o mesmo comando que o MCP usa.
