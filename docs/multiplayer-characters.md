# Character directory

A game can offer character creation on a private server without a database.
The bundled file provider stores the identity, owner, display name, retirement
state and binding to an authored Player. Enable [world persistence](multiplayer-persistence.md) to save gameplay progress. Creating a character does not spawn a new body.

## Start a world

1. Follow [account provisioning](multiplayer-accounts.md) to create the client
   keys. Keep private keys on the clients.
2. Put a world-specific JSON file in a private, writable server directory.
   Assign each Player ID in the file to exactly one account. For example, if the
   world defines two Players called `north` and `south`, provision them like this.

```json
{
  "version": 1,
  "slots": [
    {"public_key": "FIRST_BASE64_PUBLIC_KEY", "player": "north"},
    {"public_key": "SECOND_BASE64_PUBLIC_KEY", "player": "south"}
  ]
}
```

3. Set `IGNIS_CHARACTER_STORE` to its absolute path. Leave `IGNIS_ROSTER` unset.
   Start the host with `ignis --project /path/to/game --server 127.0.0.1:4500`.
   Use a game with a multiplayer-compatible entry scene. The host refuses
   unknown Players, duplicate assignments and malformed or unsupported stores.
4. On the client set `IGNIS_ACCOUNT_KEY` to the private key path and
   `IGNIS_SERVER_CERTIFICATE` to the trusted host's Base64 DER certificate.
   A restarted host has a new certificate. With the server address above, run

```sh
ignis characters 127.0.0.1:4500 list
ignis characters 127.0.0.1:4500 create "Mira"
```

5. Copy the returned 32-character ID into `IGNIS_CHARACTER` and run
   `ignis --connect 127.0.0.1:4500`. Use the permanent ID, even if the name or
   Player ID looks unique. Only the server resolves the ID to a Player.

## Lifecycle and safety

- One account may have up to 64 preassigned slots. Creation consumes the first
  unused slot in file order. Names contain 1–40 letters, numbers, spaces,
  hyphens, underscores or apostrophes. Leading and trailing spaces are rejected.
  Exact duplicate active names on one account are refused.
- Listing returns only that account's IDs, names and retirement flags. Listing
  is allowed while playing. Changes return `busy` while the account has an
  admission, mutation, live session or resumable session. The resume interval
  is ten seconds from server detection of disconnect.
- **Retirement is permanent.** After logout and expiration, run
  `ignis characters 127.0.0.1:4500 retire "$IGNIS_CHARACTER"` only when intended.
  The record stays in the list with `retired: true`. The provider refuses future
  admission and never recycles the body or its items. Retirement does not
  erase a world entity. Provision a new unused Player for another creation.
- Stop the host before administering the file. Preserve existing assignments
  and character records. Back up the directory together with the world.
  Replacing a populated file with an empty template loses ownership history.
  A sibling `.lock` file coordinates local hosts. Leave it in place. Use one
  path per world on local storage. Distributed access needs a different provider.
- Changes use a temporary file in the same directory, sync and atomic
  replacement. A timeout can occur after a write has started. List characters
  before repeating an uncertain request. Errors do not reveal another
  account's records. There is no cross-server transaction or automatic backup.

## API and MCP

Use `Connector::characters(Operation)` with configured credentials. The
short-lived QUIC request binds its proof to the operation and connection
and never takes control of an actor. The default client uses the account key.
The optional `directory` hello extends protocol 19. Earlier servers do not
handle it. Existing connect and resume messages are unchanged.

For local MCP set `IGNIS_CHARACTER_SERVER` to the trusted numeric server
address before starting the client with `--mcp`. Set the same account key and
certificate variables as the CLI. The `multiplayer_characters` tool accepts
`{"action":"list"}`, `{"action":"create","name":"Mira"}` or
`{"action":"retire","id":"…"}`. It uses a short-lived client outside the
world lock. Endpoint and credentials are process configuration. Ordinary
gameplay commands use the selected character as before.

Embedded games can implement `CharacterProvider::manage` and `select`.
The latter must verify ownership before returning the authored Player ID.
Keep the durable mapping unique and mutations atomic even on cancellation.
The host enforces local reservations. Custom services must coordinate other
writers. The static `IGNIS_ROSTER` adapter retains its existing IDs and allows
listing only. A list must fit the 64 KiB control frame.
