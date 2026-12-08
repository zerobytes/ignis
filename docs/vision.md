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

## Using this document

Every design decision and change is checked against these principles. Where
the current code contradicts them, the code is the thing to change. Known
contradictions today include closed enums for effects and deliveries
(`src/abilities.rs`, `src/projectiles.rs`), a fixed `Entity` structure with a
hard-coded set of optional components (`src/model.rs`) and the absence of a
plugin registry. The [extension model](extension-model.md) discusses how to
resolve them.
