# The Ignis vision

Today's engines make excellent games, but they are poor from an engineering
standpoint: their systems are not abstract, and little of what one game builds
can be reused by the next. Ignis takes the opposite position. It is the
foundation and the construction tools for any 3D game, with abstract, reusable
systems, designed AI first and human second.

## Principles

1. **Any 3D game.** FPS, RPG, racing, football/soccer, survival, single player
   or multiplayer. Ignis targets 3D; 2D is out of scope.

2. **Abstract systems defined by parameters.** One ability system creates a
   mage's slow fireball, a soldier's grenade, a 7.62 mm rifle round and a fishing
   rod's hook. Nothing is specific to one case: behavior comes from parameters
   and configuration, not from a dedicated code path per game concept.

3. **Everything is extensible.** Developers create new effects, components and
   systems, and modify existing ones, through Rust plugins, through data, or by
   combining both, without changing the engine itself.

4. **Models and entities belong to the game.** A game defines its own models and
   entities. Ignis generators (plants, humans, terrain and others) are optional
   tools; developers can use any model, from Ignis or not.

5. **The engine is the foundation; the game is the gameplay.** A game has, and
   should have, its own code. The engine provides the base and the construction
   tools, not any particular game's logic.

6. **AI first.** An AI agent is the primary user of the engine's APIs, and the
   human is the second. Because the human must see what they asked for, the AI
   must be able to open Ignis, open a scene, show a mesh and run the game in
   front of them.

## What the engine provides and what the game provides

A game is, as far as possible, a composition of data and configuration over
tools that Ignis provides. Game code is needed only for two things: the game's
own logic about the purpose of things, and whatever Ignis does not yet provide.

1. **Mechanisms — Ignis.** Physical and simulation building blocks, complete
   and fully parameterized: bodies with gravity, drag and bounce; ropes with
   elasticity, length, breaking and reeling; any number of objects attached
   anywhere along a rope; volumes such as water with buoyancy.
2. **Gameplay composition — Ignis, configured by data.** Systems such as
   abilities use the mechanisms ("throw a body tied to a rope from the hand",
   "reel in", "release") and emit generic events ("an attached body entered a
   volume tagged water", "rope tension exceeded a limit", "the rope broke").
3. **Purpose — the game.** Data assembles a fishing rod from the rope tool: a
   30 m line, its elasticity, a hook at the end, a float 1 m above it. Game code
   subscribes to events and connects them to its own logic ("the hook entered
   the water" starts waiting for a fish). Another game builds a grappling hook,
   a lasso, a harpoon or a tow line from the same tool.

The engine's job is therefore to provide rich, fully parameterized tools. Use
cases such as the fishing rod, the grenade or the rifle round are guides for
finding the parameters a tool needs, never reasons for a special case.

## Using this document

Every design decision and change is checked against these principles. Where
the current code contradicts them, the code is the thing to change. Known
contradictions today include closed enums for effects and deliveries
(`src/abilities.rs`, `src/projectiles.rs`), a fixed `Entity` structure with a
hard-coded set of optional components (`src/model.rs`) and the absence of a
plugin registry. The [extension model](extension-model.md) discusses how to
resolve them. The first registry is in place: the
[influence pipeline](influence.md) (`src/influence/registry.rs`) registers its
stages, reception operations, contact factors and emitter kinds by name, with
the engine's own pieces going through the same registry. Damage, healing and
resource effects now resolve through it, and bars are game data on any entity;
the `Effect` enum itself is still closed for flat abilities. [Ability programs](programs.md)
(`src/programs/registry.rs`) add the second registry: shapes, carriers and effects are
registered by name, and flat abilities run through an adapter until they migrate.
[Links](links.md) make rope, chain, rod, hinge, spring, slider and weld one parametric
family whose solver follows its parameters, so the same pieces build a nunchaku, a
kusarigama and a fishing rod.
