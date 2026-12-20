# Multiplayer services in Ignis

Design and delivery plan · EAF-282 · December 2026

A game can run offline, host a private party or connect to dedicated servers
without changing how it defines abilities, movement or damage. The game owns
its rules and data. Ignis owns the simulation, networking contracts and safe
admission to the world. Operators choose where data lives.

## Boundaries

| Owner | Responsibilities |
| --- | --- |
| Engine | Authoritative ticks, input validation, actor lifetime, control leases, replication, prediction, relevance, reconnect, versioned state capture and restoration |
| Game | Rules for creation, classes, death, logout in combat, progression, economies, transfers and which optional services to enable |
| Providers | Identity verification, character ownership, durable storage and optional coordination across servers |
| Operator | Deployment, secrets, backups, monitoring, key rotation, migrations and recovery |

Offline play starts no network endpoint, loads no credentials and requires no
service. A private session can use the bundled adapters. A studio can embed
Ignis with its own adapters. No database driver, web framework, vendor SDK,
cloud account or mandatory Ignis service belongs in the gameplay layer.

## Admission and ownership

1. A trusted application configures one authentication provider and one
   character provider before hosting. The client chooses a character and
   presents a credential bound to the secure connection and selection.
2. Authentication produces an opaque stable account ID. A claimed ID from a
   client never establishes identity. Character authorization checks the exact
   requested ID for the verified account in this world.
3. Providers run outside the world lock. Timeouts, invalid credentials and
   unavailable services deny admission. There is no fallback to another actor.
4. The simulation rechecks capacity, active account, actor identity, life and
   exclusive control at binding time. Only the server applies gameplay changes.
5. A disconnected session can resume with its secret for ten seconds after
   detection. A fresh login after expiry must authenticate again. Expiry
   releases control and preserves ownership. Death and logout are separate.
6. The current host enforces one session per account locally. For multiple
   writers, require an external lease with an increasing generation checked
   on every durable write. Never assume separate hosts share in-memory locks.

A character ID is scoped to a world. A runtime actor instance, a connection
number and a save slot are all unsuitable as permanent account IDs. Games
that rotate credentials should map them to stable identities. The bundled
adapter uses the public key itself, so rotation requires administrative
reassignment. See [local accounts](multiplayer-accounts.md).

## Delivery and acceptance

| Phase | Deliverable | Evidence required before closing |
| --- | --- | --- |
| 1. Admission | Injectable authentication, character authorization and client credentials. Keep the key and JSON adapters and protocol 19. | Native client and host admit the owner, reject another key and anonymous access, preserve reconnect and offline use. An embedded game can replace adapters without editing engine code. |
| 2. Characters | List, create, select and retire characters. Separate persistent ID from an authored Player. Game defines limits and spawn rules. | Two accounts cannot read or change one another's roster. A retired ID cannot silently refer to a new character. |
| 3. Progress | Versioned character and world records with an optional local file provider. | Restart restores inventory, resources, skills and world changes. A stale writer or failed migration leaves the previous revision usable. |
| 4. Friends | Native host and join flow, invitations, direct connection and optional lobby. | Two physical machines can join, fight, disconnect and return. Record latency, packet loss, correction and observed failures separately from loopback. |
| 5. Operations | Optional distributed sessions, matchmaking, social and transactional economy contracts as games need them. | Demonstrate a server handoff without concurrent writes or duplicated rewards. Measure load with real provider latency. |

Phases 1–3 have native implementations. See the [character directory](multiplayer-characters.md) and [world persistence](multiplayer-persistence.md) for current limits and validation scope. Phase 4 adds [player-hosted rooms](multiplayer-rooms.md) alongside dedicated hosting. Two-machine acceptance remains open. Phase 5 is planned.
Planet runtime replication needs separate integration.
Do not infer a working two-player world from the single Player in Aurora.

## Persistence design for phases 2 and 3

Use a world ID, character ID, schema version, revision and idempotent operation
ID. The server captures a consistent state at a tick boundary and sends an
immutable record to a bounded I/O worker. Publish success only after the
provider confirms the expected revision. Handle conflicts by rejecting stale
writes. On an outage, bound pending work and pause durable actions before
losing acknowledged progress. Trades require one transaction covering both
parties or a recoverable ledger.

World saves contain NPCs and shared state. Character records contain the
player's progress. Each item has one authoritative location. Reconcile
references on load and reject incompatible versions before replacing live
state. Exclude connection secrets, control handles and provider credentials.
The existing portable world save remains a separate operation.

## Integration policy

Expose game actions through the same gameplay, editor and MCP commands.
Provider installation is trusted host configuration. Never accept executable
plugins, database URLs or private keys from a remote gameplay command.
Keep optional reference backends in separate packages with independent
deployment. Choose a database only for a particular adapter. Compare adapters
by the same admission, recovery, latency and failure criteria.
