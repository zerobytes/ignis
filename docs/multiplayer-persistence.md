# Persistent multiplayer worlds

A dedicated host can keep an entire world and its character records in one
revision. The local file adapter is optional. No database, remote service or
network process is required for single-player games.

## Run a private world

Provision [accounts](multiplayer-accounts.md) or a [character directory](multiplayer-characters.md).
Choose a stable world ID and an absolute path in a private, writable server
directory. Use a distinct path and ID per world. Keep the identity store and
world file together when backing up or restoring the game.

```sh
export IGNIS_CHARACTER_STORE=/srv/game/characters.json
export IGNIS_WORLD_ID=valley
export IGNIS_WORLD_SAVE=/srv/game/valley.ignis-world
export IGNIS_SAVE_TICKS=1800
ignis --project /srv/game/project --server 127.0.0.1:4500 --mcp
```

A host without `IGNIS_WORLD_SAVE` keeps its original transient behavior.
The interval defaults to 1,800 simulation ticks (30 seconds at 60 Hz).
A new world starts on a paused scene at tick zero. An existing file is
restored before the network endpoint starts. The world ID, normalized scene,
schema, integrity checks and physical state must be compatible. Startup
refuses a mismatched or unreadable save. It never silently creates a blank
replacement. Authenticate again after a restart with the new server certificate.

### What gets saved

- The [portable simulation](portable-saves.md) owns player and NPC bodies,
  vitality, program state including inventory, equipment and effects, NPC
  memory, interactions, physical primaries and supported earthwork changes.
  These remain a single shared timeline so restoring a character cannot add a
  second copy of an item. Rebuilding physical caches can affect future motion.
- First admission records the stable character ID, the authored Player ID and
  a digest of the authenticated account ID. A different account or a different
  character cannot claim the saved Player. A retired character stays reserved.
  Changing account IDs or rotating identity keys requires a coordinated migration.
- Each character and the world have a separate versioned JSON object for
  game-defined fields. A game can store XP, class, quests, achievements,
  appearance recipes and reputation here. The game defines and applies those
  rules. Keep native items and resources in their native systems.
- Session secrets, tickets and inputs do not confer any control after restart.
  Directory creation and retirement remain separate operations on the
  configured character provider. There is no automatic cross-world transfer.

### Host commands

Use the shared Service API or MCP `engine_command`. The examples below are
command bodies. They run on the trusted host. Remote gameplay has no access
to these administrative commands.

```json
{"op":"inspect_multiplayer_progress","character":"CHARACTER_ID"}
```

A character must have entered the world at least once. The initial response
has revision 0, schema 0 and null data. Omit `character` for shared world
fields. To replace a record, supply its current revision and a positive
game-defined schema.

```json
{"op":"set_multiplayer_progress","character":"CHARACTER_ID","expected_revision":0,"schema":1,"data":{"level":3,"xp":275,"quests":{"bridge":"accepted"}}}
```

```json
{"op":"set_multiplayer_progress","expected_revision":0,"schema":1,"data":{"bridge":"repaired"}}
```

An accepted replacement returns its new record revision after the provider
has committed the complete world. Use that revision on the next write.
For a game schema migration, read the record, transform it in the game,
and replace it with the current revision and higher schema. A stale revision
or schema downgrade is refused. On an uncertain result read the revision
again before retrying. Record revisions are independent of the world commit
sequence. Each JSON object is limited to 64 KiB. All metadata together is
limited to 8 MiB, in addition to the 128 MiB portable save budget.

```json
{"op":"inspect_multiplayer_host"}
{"op":"flush_multiplayer_progress"}
{"op":"stop_multiplayer_host"}
```

Inspect the host's `persistence` object for the most recently acknowledged
revision and tick, character count, pending request, active writer and error.
Explicit flush waits for a durable commit. Stop the host explicitly before
closing the game. A normal headless command loop exit also requests shutdown.
A hard kill or loss of power may lose changes since the last completed commit.

## Provider contract

Embed a `network::persistence::Config` using `Providers::with_persistence`
before configuring the Service. Implement `PersistenceProvider` with a startup
load and a conditional commit. Return `None` only if the world does not exist.
Treat bytes as opaque. Compare the world ID and expected revision, then publish
the next revision and payload atomically. An identical retry may succeed.
Apply timeouts inside custom providers. Do not call back into the world lock.

The host captures an immutable snapshot at a tick boundary. One background
writer handles encoding and storage. Admission, disconnect and periodic saves
coalesce while the writer is active. Capturing large worlds still costs time
on the simulation thread. Explicit commits and shutdown wait for the writer.
Gameplay acknowledgements alone do not guarantee persistence.

The local adapter holds an exclusive companion lock, checks the previous
revision, writes a temporary file in the same directory, syncs it and replaces
the target atomically. On Unix it also syncs the directory. The version 1
envelope covers metadata and the portable payload with SHA-256. This detects
corruption, not malicious edits. Use trusted storage. The file is a single
current revision. Keep independent backups for disk loss or corruption.

After a writer failure, inspect the host, fix storage and restart from the
last verified revision. Do not bypass a conflict by deleting the save.
Engine schema or scene changes require an explicit compatible conversion
before starting that world. Multi-host leases, transactions across worlds,
planet runtime saves, arbitrary new scene geometry and game-specific
progression rules remain outside this adapter.

## Local acceptance evidence

Manual native QUIC sessions on macOS exercised the release build using a
single authored Player and a temporary account directory. The first world
committed periodically at tick 60 and on disconnect at tick 70. Interrupting
the host before shutdown and reopening restored revision 5 at tick 70 with
the same position, level, XP, quest and shared bridge state. A schema 1 to 2
game-field update succeeded. A stale revision and a downgrade were rejected.
A different ownership mapping could not bind the saved Player.

A second session used in-memory program edits. After a clean stop and fresh
process, the tick 32 HUD still showed one equipped staff, seven crystals,
597 cooldown ticks and 896 shield ticks. This checks one inventory and effect
path. It does not certify every ability, transfer or game economy.

The local host also refused a second writer, a wrong world ID, a truncated
file and a mismatched scene. The file lock helper currently reports a busy
character store for either lock. Check both paths when diagnosing contention.
No external provider, live planetary terrain, WAN or multi-machine recovery
was exercised.
