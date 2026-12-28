<div align="center">
  <img src="website/dist/assets/lockup.webp" alt="Ignis Engine" width="460">
  <h3>Uma engine 3D para humanos e agentes de IA construírem juntos.</h3>
  <p>Construir → executar → inspecionar → capturar → refinar. Uma API. Um mundo.</p>
  <p><a href="README.md">English</a> · <a href="docs/features.md">Recursos</a> · <a href="https://ignis.web.app/">Site</a> · <a href="docs/quickstart.md">Começar</a> · <a href="docs/status.md">Estado atual</a> · <a href="https://github.com/zerobytes/ignis/discussions">Comunidade</a></p>
</div>

![Neve entre os pinheiros da Aurora, com a grama emergindo da encosta](https://github.com/zerobytes/ignis/releases/download/v0.3.0/03-Snow.jpg)
**Aurora dos Pinheiros** · Uma encosta, três condições de tempo. A Ignis renderizou as três imagens com a câmera na mesma posição.

Ignis é uma **engine 3D com código disponível em Rust, com autoria via Model Context
Protocol (MCP) e editor visual nativo**. Humanos e agentes usam a mesma API de
comandos para editar, executar, inspecionar e pedir capturas reais da cena.

O núcleo funciona **offline**, sem conta, chave de API ou modelo de IA.
Você conecta seu próprio cliente MCP quando quiser trabalhar com um agente.

<table>
  <tr>
    <td width="50%"><img src="https://github.com/zerobytes/ignis/releases/download/v0.3.0/01-Sun.jpg" alt="Sol e brisa na encosta"></td>
    <td width="50%"><img src="https://github.com/zerobytes/ignis/releases/download/v0.3.0/02-Rain.jpg" alt="Chuva e vento forte entre os pinheiros"></td>
  </tr>
  <tr><td>Sol e brisa na encosta</td><td>Chuva e vento forte entre os pinheiros</td></tr>
</table>

## Ignis 0.3.0

A [neve](docs/weather.md#snow-on-planetary-surfaces) se acumula no solo e
nas copas. Os galhos ganham relevo e projetam sombras correspondentes.
Só a parte da grama acima da neve se curva com o vento e o contato.
Quando a superfície aquece, o degelo alimenta a água no solo.

No [painel ao vivo](docs/live-controls.md) (**F6**), ajuste o movimento dos
flocos, a densidade da camada e o degelo. O [Ignis Guide](docs/guide.md)
separa a aparência dos flocos em `weather.snow` do acúmulo em `surface.snow`.
Experimente `guide.discover` com `{"query":"neve acumulada na grama"}`.

A versão também melhora o [contato do jogador com galhos](docs/plant-contact.md)
e traz novos controles para [braços](docs/anatomy-muscles.md) e
[quadris](docs/anatomy-tissues.md) nos modelos anatômicos.

[Notas da versão](docs/releases/0.3.0.md) · [Origem das imagens](docs/media/README.md)

## O que um guarda sabe?

Um guarda ouve um passo atrás do muro. O som indica um lugar para
investigar. Se o jogador voltar pelo mesmo caminho, a pista continua
onde o passo aconteceu. Se o guarda avistar o jogador, pode
avisar um aliado pelo rádio e incluir o instante da observação.

No [modo perceptivo](docs/commands.md#audição-e-ruídos-pontuais), cada guarda
age com as pistas que tem. Dê aos dois as mesmas prioridades e varie os
[nove traços de personalidade](docs/npc-mind.md). Um pode avançar enquanto
o outro recua. Use `inspect_npc_mind` para comparar as pontuações, o motivo
de cada escolha e quando cada guarda voltará a decidir. Tudo roda offline.

## O que você pode construir

Crie paisagens e bibliotecas de plantas editáveis, modele personagens e objetos,
prototipe gameplay com NPCs ou automatize autoria e verificação por um agente.
O código público reúne os sistemas abaixo.

| Área | Capacidades disponíveis |
| --- | --- |
| **[Renderização Ignis Horizon](docs/features.md#ignis-horizon-rendering)** | Iluminação e sombras nativas, geometria compartilhada, visibilidade/oclusão GPU, residência e representações distantes orientadas pela atmosfera. |
| **[Materiais e detalhes de superfície](docs/features.md#materials-and-surface-detail)** | Cor, rugosidade, bump e detalhe triplanar procedurais; dielétricos/metais; recorte, translucidez, aditivo e vidro de lâmina fina. |
| **[Mundos, terrenos e planetas](docs/features.md#worlds-terrain-and-planets)** | Terrenos e cristas editáveis, formas e cavidades, colisão, coordenadas globais e runtime planetário experimental com caminhada e LOD da superfície ao globo. |
| **[Mundos contínuos](docs/procedural-overworld.md)** | Combine biomas por temperatura e umidade. Terreno e colisão usam o mesmo campo de alturas enquanto o jogador local atravessa os limites dos blocos. |
| **[Hidrografia regional](docs/hydrography.md)** | Delimite bacias, escave leitos de rios e determine em que altura os lagos transbordam antes de publicar os blocos da região. |
| **[Earthwork](docs/earthwork.md)** | Escave, deposite e nivele camadas de solo durante o jogo. Material solto desliza, a água rasa escoa e os blocos alterados atualizam seus colisores. |
| **[Clima e vegetação](docs/weather.md)** | A chuva molha as superfícies, a neve se acumula nos galhos e no solo e o degelo alimenta a água na superfície. A parte exposta de cada folha de grama reage ao vento e ao contato. |
| **[Botânica procedural](docs/botany-species.md)** | Gere plantas distintas de uma mesma espécie com regras de ramificação, disposição das folhas e raízes. Explore idade, poda e deformação nas [ferramentas de botânica](docs/features.md#procedural-botany). |
| **[Personagens paramétricos](docs/features.md#parametric-characters)** | Proporções do corpo, postura, controles locais de rosto/orelhas/lábios/nariz, manipuladores XYZ com simetria e regeneração preservando a fonte. |
| **[Modelagem e escultura](docs/features.md#modeling-and-sculpting)** | Edição de vértices/arestas/faces, extrusão/inset/bevel, pincéis e refinamento local, sweeps, junções orgânicas e objetos compostos. |
| **[Física e controle do jogador](docs/features.md#physics-and-player-control)** | Simulação fixa ou contínua, colisão, controladores, rampas/degraus, gatilhos e exploração em primeira/terceira pessoa. |
| **[Percepção e personalidade dos NPCs](docs/features.md#npc-perception-and-personality)** | Visão, audição, passos, memória, busca, relações, comunicação, inteligência, traços independentes e decisões inspecionáveis. |
| **[Navegação, tática e interação](docs/features.md#navigation-tactics-and-interaction)** | Rotas geradas, circulação terrestre/aérea, caminhada/salto/planagem/voo, cobertura/flanco, ordens/formações, agendas, necessidades, objetos e diálogo estruturado. |
| **[Habilidades e combate](docs/features.md#abilities-and-combat)** | Recursos/cooldowns, casts/canalização/interrupções, projéteis, dano/cura, buffs, dissipação, áreas, auras, morte e ressurreição. |
| **[Combate e suporte dos NPCs](docs/programs.md)** | Calcule ameaça por dano e cura, coordene curadores para atender aliados feridos, reaja a disfarces e investigue corpos visíveis. |
| **[Populações e nascimento](docs/features.md#populations-and-spawning)** | Gere indivíduos com identidade persistente em regiões e ondas com pesos por modelo. O [nível de detalhe da simulação](docs/simulation-lod.md) ajusta a frequência de decisões pela distância e suspende regiões distantes. |
| **[Neblina, vapor e fumaça](docs/mist.md)** | Bancos de neblina com luz e sombras, plumas ao vento, gás pesado junto ao solo, esteiras de corpos e eventos de contato. |
| **[Ignis Director](docs/director.md)** | Filme uma cena pausada com múltiplas câmeras, trajetórias, iluminação e cortes. Exporte quadros PNG ou vídeo H.264 sem áudio pelo editor ou MCP. |
| **[Animação e áudio](docs/features.md#animation-and-audio)** | Rigs/clipes, retarget, IK visual e root motion opcional; mixagem PCM espacial, eventos e saída opcional em dispositivo. |
| **[Multiplayer e runtime de atores](docs/features.md#multiplayer-and-actor-runtime)** | Hospede [salas](docs/multiplayer-rooms.md) ou rode um servidor autoritativo QUIC/TLS. Um servidor dedicado pode [salvar o mundo e os personagens juntos](docs/multiplayer-persistence.md). O modo individual funciona offline. Veja a [persistência dos personagens](docs/multiplayer-characters.md) e os [ensaios locais e em loopback com 1.000 jogadores](docs/features.md#multiplayer-and-actor-runtime). |
| **[Partículas e efeitos visuais](docs/features.md#particles-and-vfx)** | Efeitos reproduzíveis por seed, curvas de vida, sprites instanciados na GPU, fogo procedural e prévia no editor e via MCP. |
| **[Vento espacial e malhas livres](docs/wind.md)** | Correntes, rajadas e vórtices. Superfícies finas rígidas recebem forças aerodinâmicas e torque em cenas locais compatíveis. |
| **[Interface de jogo](docs/game-ui.md)** | Componentes, layouts e temas versionados, eventos e edição visual com persistência e desfazer via MCP e CLI. Ferramentas em estágio inicial. |
| **[Editor, MCP e persistência](docs/features.md#editor-mcp-and-persistence)** | Projetos, áreas de trabalho, navegador de arquivos, comandos tipados, undo/redo, capturas reais, comparação de imagens, replay, checkpoints e saves portáteis. |

O **[guia completo de recursos, em inglês](docs/features.md)** detalha as
capacidades e seus contratos. [Estado atual](docs/status.md) diferencia
integrações, experimentos, laboratórios e planos futuros.

**Desenvolvimento inicial:** a engine funciona, mas ainda tem mudanças
incompatíveis e trabalho substancial em aberto. A validação desktop está
concentrada em macOS Apple Silicon. Não há promessa de engine pronta para
produção, FPS universal ou suporte multiplataforma já aceito.
[Recortes e limites atuais](docs/status.md).

## Experimente

Instale Rust 1.88 ou mais recente e as ferramentas nativas de desenvolvimento.
Janelas e capturas exigem GPU compatível; inspeção e simulação podem rodar sem janela.

```sh
git clone https://github.com/zerobytes/ignis.git
cd ignis
cargo build --locked --release
./target/release/ignis --root "$PWD" --editor
```

Troque `--editor` por `--window` para jogar na sala nativa. **P** inicia/pausa,
**WASD** move e **R** reinicia. [Configuração e diagnóstico](docs/quickstart.md).

Para abrir seu próprio projeto com o painel ao vivo, use
`./target/release/ignis --project /caminho/absoluto/do/jogo --play --live-controls`.

## Conecte um agente

Configure o cliente MCP stdio com caminhos absolutos:

```json
{
  "mcpServers": {
    "ignis": {
      "command": "/caminho/absoluto/ignis/target/release/ignis",
      "args": ["--root", "/caminho/absoluto/ignis", "--mcp"]
    }
  }
}
```

Acrescente `--editor` aos argumentos para compartilhar a mesma sessão com o
editor visual. A ferramenta `engine_command` expõe o schema real dos comandos.
Peça ao agente para inspecionar a cena, construir um exemplo pequeno, executar
passos e capturar o resultado antes de propor a próxima alteração.

Os [exemplos e links por área estão no README principal](README.md#explore-the-engine).
Para consultar os requisitos de uma sessão, chame `guide.compatibility` com
`{"id":"weather.precipitation"}`. O estado `unknown` indica que o guia ainda
não verifica automaticamente aquele requisito.

## Participe e acompanhe

Experimente o início rápido e relate o primeiro ponto que falhou, com ambiente
e comando exato. Melhorias de build, exemplos, documentação e integração MCP
são bem-vindas. Leia [CONTRIBUTING](CONTRIBUTING.md), abra uma
[issue](https://github.com/zerobytes/ignis/issues/new/choose) ou compartilhe sua
experiência em [Discussions](https://github.com/zerobytes/ignis/discussions).
Uma estrela ajuda quem quer acompanhar o projeto.

## Licença e autoria

Criado por **Guilherme Oliveira ([zerobytes](https://github.com/zerobytes))**.
Esta distribuição usa a [Ignis Engine Commercial Source License 1.0](LICENSE):
código disponível sob licença comercial, **não open source nos termos da OSI**.

**Grátis para começar. Depois de US$ 1 milhão de faturamento acumulado por jogo,
a participação é de 1% do lucro elegível, após custos elegíveis e prejuízos não
recuperados.** O primeiro milhão é isento, sem cobrança retroativa sobre o lucro
isento. Sem lucro elegível, não há royalty. Jogos proprietários são permitidos.

Preserve [NOTICE](NOTICE), a licença e os avisos de autoria aplicáveis.
Leia a [política e os exemplos de cálculo](docs/licensing.md) e mantenha
[relatórios financeiros privados](docs/royalty-reporting.md). O texto inglês
controla. Terceiros mantêm [suas licenças](THIRD_PARTY_NOTICES.md). A substituição
do repositório não revoga direitos Apache-2.0 de cópias publicadas anteriormente.
