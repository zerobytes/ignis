# What works today

Ignis is a pre-1.0, source-available research engine under the
[commercial source license](licensing.md). This page describes the public source
baseline, not a support or performance guarantee. Technical documents record
individual milestones; their earlier version numbers and next steps are historical.

The **[feature guide](features.md)** is the detailed capability map. This page
summarizes integration and validation scope; it does not replace the feature list.

| Area | Implemented scope | Boundary |
| --- | --- | --- |
| Shared commands and MCP | Typed dispatcher, structured inspection, stdio MCP, rendered capture, scene edits and undo | The engine does not include a hosted language model or autonomous cloud service. |
| Native editor and modeling | Projects, workspaces, file browsing, component editing, extrusion/inset/bevel, sweeps, organic junctions, sculpt brushes and local refinement | Interface coverage and artistic usability continue to evolve; this is not a complete DCC/CAD toolchain. |
| Ignis Horizon rendering | Native lighting/shadows, shared geometry, visibility/occlusion, GPU residency and atmosphere-aware distant representations | The integrated stack is distinct from experimental virtualized geometry/LOD, which remains off by default. No universal FPS claim. |
| Game UI | Versioned node/layout/theme documents, transient bindings/events, native workbench and shared MCP/CLI transactional edits, persistence and independent undo | Initial egui integration. Rich layout/canvas tooling, authored transitions/modals, virtualized lists, controller/touch and native accessibility acceptance remain open. [UI contract](game-ui.md). |
| Materials | Reusable procedural recipes, 12 configurable marble families, four continuous mountain-rock families, opt-in per-pixel relief normals and lossless fixed baked maps up to 1024, seeded per-instance runtime variation, layered surface channels, bump/parallax with self shadow, explicit static displacement bake, dielectric/metal response, environment lighting, transparent surfaces and thin glass | Recipe1 uses explicit planar rest coordinates; parallax is opaque and does not change silhouette/collision. Transparent composition and thin-glass optics are approximations; complete refraction, GI and volumetric optics are separate work. See [material recipes](material-recipes.md), [marble](marble-materials.md) and [rock](rock-materials.md). |
| Particles/VFX | Native versioned sources/placements, deterministic analytic emission/motion, instanced sprites using shared materials, parametric fire families, MCP/editor preview and source files | Ordinary-scene cosmetic backend. Smoke uses sprites; collisions, GPU simulation, ribbons, fluids and planetary support remain separate. Human artistic/input acceptance pending. See [particles](particles.md). |
| Spatial wind and free meshes | Opt-in analytic spatial field, seeded turbulence, gusts, currents, compact vortices/updrafts and rigid thin-surface aerodynamics with torque/convex contacts | External field, no fluid feedback or obstacle-flow solver. Ordinary offline scenes; planetary/network adapters refuse it. [Wind contract](wind.md). |
| Terrain and landforms | Native sampled/procedural terrain, ridges, authored profiles/cavities and opt-in terrain collision | Supported source families do not imply general CSG, erosion or unrestricted world streaming. |
| Botany | Native trees/palms, branching, age/vigor, roots/buttresses/collars, groundcover, tall grass and shrub libraries | Profiles are authored, not biologically universal. XPBD growth/pruning/deformation is a separate session laboratory, not networked gameplay plant physics. |
| Character authoring | Parametric body/posture, local facial controls and symmetric 3D handles, source-preserving regeneration and rig data | Supplied base derives from MakeHuman CC0 data. Complete facial animation, tissue dynamics and artistic acceptance remain separate. |
| Physics and player control | Offline fixed-step/continuous simulation, collisions, character controllers, triggers and first-/third-person cameras | Scenario quotas and body/collision contracts remain explicit; fixed simulation ticks are not frame-rate guarantees. |
| NPC behavior | Vision/hearing, memory/search/communication, intelligence/personality, hybrid movement, navigation/circulation, tactics, routines and structured dialogue | Evidence, body capabilities and bounded planning constrain decisions; this is not unrestricted human cognition or a global navmesh. |
| Influence pipeline | Game-defined natures and bars on any entity, reception tables, layers, data emitters on mechanics impacts/media/pulses, explicit packets and per-component receipts through one registered pipeline; ability damage/heal/resource resolve through it | Bars, schedules and pending receipts are in native checkpoints, portable saves and replays (explicit packets recorded per tick); not replicated in multiplayer; no status or critical hits; attributes propagate through mechanics links. [Contract](influence.md). |
| Ability programs | Abilities as stage graphs: activation (press, hold/charge, channel, toggle, recast), costs per phase with fallback bars, cooldown/global/tag cooldowns and charges, triggers on impact/medium/fuse/expiry/rest/after/event/condition, query selectors over six registered shapes, registered carriers (instant, ray, mechanics body with optional rope, mechanics assembly with an optional tether, volume, aura, chain) and effects (influence with receipts, impulse, reel, signal, status, dispel, displace), value context (charge, magnitude, previous, source parameters), budgets; sources grant programs by character, slot, held object, status or form, with parameter sets and talent patches; statuses with tags, stacking, modifiers, blocks (stun, silence, root), slows, immunity and pulses; teleport, dash, push/pull and swap; forms swap drawing, attributes and loadout; player control slots (keys 1–6 when no flat ability holds the key); stimuli (anonymous sound, sight with optional emitter reveal) from stages, effects and statuses in a bounded per-source queue; decision fields and a side-effect-free decision sheet; cast movement (free, interrupt, lock), interruptible programs and the interrupt effect; perception multipliers on statuses (NPC sensors do not read stimuli or perception yet); sweep carriers along an arc, a caster socket or a mechanics body for a tick window, hitting each target once; multiple bodies in a spread and guided point bodies (homing with a turn limit, pierce, bounce, return to the thrower) with flight and impact stimuli; passive programs while granted, reactions to influence received or dealt, statuses and media with a deterministic chance (procs), a chain limit of two automatic links and a per-tick budget, mark statuses read as labelled evidence and as query filters, and data listeners from signals to programs; curve, random and chance values with a per-execution seeded random stream (critical hits, damage ranges, body scatter), distance falloff and hit-height zones as value contexts, and armour with penetration as an influence reception (influence document version 2); melee combos with input windows, block, parry and evasion as defensive statuses, posture as an influence bar whose break triggers a `bar_zeroed` reaction; shooting with fire rate from channels, magazine and reserve as influence bars, reloads through a `transfer` effect, and recoil and aiming as statuses that change an attribute-driven scatter value; summons that spawn NPC templates on the caster's side for a time (with influence holders per NPC template, influence document version 3), fixed bodies as walls and traps as volumes that arm and wait for someone to step in; a reactive world of tagged fields (fire, water, smoke, grass) that apply statuses to whoever stands in them and react to each other and to tagged media by rules, so fire spreads over grass, water puts it out and smoke blinds; flat abilities still run and adapt to one-stage programs | Executions, cooldowns, charges, statuses, slots, motions and patched variants are in native checkpoints, portable saves and replays (requests recorded per tick); not replicated in multiplayer; flat abilities keep their own receipts. [Contract](programs.md). |
| Links and assemblies | Mechanics version 2: sockets, parametric links solved as Rapier joints or XPBD chains by their parameters (distance, elasticity, bend, twist, hinge, slider, spring, reel, break), fixed and sliding anchors along a line, assemblies spawned as one object, grab and drop of mechanics bodies and dynamic scene entities (held impacts credit the holder), attribute propagation along links, data-driven collision filtering (holder exclusion, assembly self-collision, named groups), XPBD chain bending | Sockets are fixed offsets, not animated bones; chain bending limits the angle but keeps no curved rest shape; links are in checkpoints and replays bit-exact, in portable saves with reconstructed contacts (chaotic chains drift); not replicated in multiplayer. [Contract](links.md). |
| Combat and populations | Shared player/NPC ability executor, resources/attributes, buffs, casts/channeling, projectiles, areas/auras, resurrection, templates, seeded spawning and waves | Storage capacity is distinct from sustainable worst-case gameplay workload. Identity, life and slot reuse have separate contracts. |
| Animation and audio | Rigs/clips, explicit retarget mappings, visual IK, optional root motion, spatial PCM mixing/capture and optional device output | No universal automatic retarget, complete foot locking or final artistic mixing. Device output is disabled by default. |
| Persistence | Scenes, build-scoped replay, portable saves and explicit validation | Native physics checkpoints and portable saves have different portability contracts. Checkpoint format 4 and portable saves carry mechanics, influence and program state; replay 150 records their runtime commands. |
| Networking | Optional QUIC/TLS host/client, replication and loopback load experiments | WAN quality, production MMO scale and universal frame-rate targets are not established. |
| Planetary walking and viewing | Opt-in spherical source, resident tiles, transported player physics, surface-to-globe camera and budgeted conforming spatial tile LOD | One-player experimental integration. Terrain appearance is still under revision; cold preparation is synchronous. No general asynchronous multi-actor streaming or accepted planetary art. |

## Platform and visual acceptance

Native work is centered on **macOS Apple Silicon/Metal**. Linux CI checks and
Windows source compatibility do not establish interactive desktop acceptance.
GPU comparisons do not establish artistic quality, input handling or a universal
FPS result. No released installer or store distribution is implied by this source
publication.

The README's Horizon landscape images and the experimental planetary views
represent different presentation scopes. A selected landscape capture does not
establish acceptance of the planet's terrain appearance or every workload.
The website's abstract Three.js artwork is a brand illustration, separate from
the Rust engine. Engine screenshots are identified in their captions.

## Useful next contributions

- Reproducible first-run reports on additional platforms and GPUs.
- Concrete MCP client interoperability reports and smaller executable examples.
- Clearer onboarding and translations of the existing technical contracts.
- Focused fixes with a minimal reproduction and compatibility notes.

Research directions include richer continuous-world residency/LOD, planetary
terrain appearance, [advanced particles/VFX and fluids](particle-vfx-requirements.md),
and more mature authoring workflows. These are directions,
not announced release dates. Discuss a large contribution before implementing it.

See [the quickstart](quickstart.md), [architecture](architecture.md),
[NPC capability matrix](npc-v1-closure.md) and [contributing](../CONTRIBUTING.md).
