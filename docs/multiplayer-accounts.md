# Multiplayer accounts and character ownership

For player-created identities see the [character directory](multiplayer-characters.md). This page describes the static roster.

Protocol 19 uses a server-managed roster. A public Ed25519 key identifies one
account. The server assigns existing Player IDs to that account before launch.
Use a separate roster per world and keep character IDs stable across releases.
Changing the roster is an administrative change of ownership. Back it up with
the world and restrict writes to trusted administrators.

## Provisioning

1. Each player runs `ignis account-key /private/location/player.key` on their
   own computer. The command creates a new file and prints only the public key
   in Base64. Keep the key file outside projects, repos and shared directories.
   Protect its directory with local OS permissions. Share only the printed key.
2. The host stores a JSON array in a private file outside the project.
   Substitute the public keys and authored character IDs in this example.

```json
[
  {"public_key":"FIRST_PUBLIC_KEY","characters":["mage","archer"]},
  {"public_key":"SECOND_PUBLIC_KEY","characters":["healer"]}
]
```

3. Set `IGNIS_ROSTER` to the absolute file path in the server environment.
   Run `ignis --project /path/to/game --server 127.0.0.1:4500` for local play,
   or use the same environment with MCP `start_multiplayer_host`. The server
   reads the roster at launch and rejects unknown Players and duplicate IDs.
   Stop and restart the host to apply roster or key changes.
4. Set `IGNIS_ACCOUNT_KEY` to the private file path and `IGNIS_CHARACTER` to
   one owned ID in the client process. Set `IGNIS_SERVER_CERTIFICATE` to the
   Base64 `certificate_der` printed by the trusted host. Run
   `ignis --connect 127.0.0.1:4500` for a native window. With MCP you can also
   call `connect_multiplayer` with the server address and pinned
   `certificate_der` from the trusted host. Confirm the actor through
   `inspect_multiplayer_client`. A fresh host generates a fresh certificate.
   Rust clients can use `Connector::with_identity` and `Identity::load`.

## Session lifecycle

The client signs a QUIC TLS exporter bound to the selected ID. The transport
verifies it before admission. The host checks the account against the roster,
requires a living Player and allows one active or resumable session per account
per host. A missing character or invalid credential never selects another actor.
The private key stays on the client. Keep the existing resume ticket private.

After disconnect the actor remains in the world. For ten seconds use
`reconnect_multiplayer` with the existing session. After expiry use
`disconnect_multiplayer` to clear the old client and `connect_multiplayer`
to authenticate again. Expiry removes the control lease only. Restarting with
the same roster preserves ownership. Progress depends on world saves. There
is no individual progress database, automatic recovery of lost keys, character
creation UI or cross-server session lock in this version.

For isolated local load experiments only, omit the roster and explicitly set
`IGNIS_LOCAL_LOADTEST=1` on a loopback host. Anonymous clients consume a
Player instance once per host lifetime. Use disposable worlds for this mode.
Offline play requires none of these settings.

## Replacing providers in an embedded game

The [architecture and roadmap](multiplayer-architecture.md) separates account
ownership from simulation and durable progress. The first integration point
is Rust. Configure the existing Service before launching the host or client.
The same commands then work through the game, editor and MCP.

```rust
use ignis::network::providers::{AuthProvider, CharacterProvider, ClientCredentials, Providers};
use ignis::service::Service;
use std::sync::Arc;

fn host_services(
    service: &mut Service,
    auth: Arc<dyn AuthProvider>,
    characters: Arc<dyn CharacterProvider>,
) -> ignis::model::Result<()> {
    service.configure_multiplayer(Some(Providers::new(auth, characters)), None)
}

fn client_services(
    service: &mut Service,
    credentials: Arc<dyn ClientCredentials>,
) -> ignis::model::Result<()> {
    service.configure_multiplayer(None, Some(credentials))
}
```

The two functions target separate processes. Each call replaces both settings.
An omitted side uses normal environment configuration when that side starts.
Changing providers while a host or client is active fails. Direct integrations
can use `Host::launch_with_providers` and `Connector::with_credentials`.
The stock executable loads the bundled adapters. Custom providers are linked
by the embedding game.

- `ClientCredentials` selects an ID and produces a proof for the connection
  binding. `Identity` is the supplied Ed25519 implementation.
- `AuthProvider` verifies the proof against that binding. It returns a stable
  `AccountId` of 1–256 bytes. Include the issuer in the identity if multiple
  identity systems share a world. `PublicKeyAuth` returns the verified key.
- `CharacterProvider` authorizes exactly that account and requested ID.
  Configure the world namespace in the provider. The optional synchronous
  startup check may inspect authored IDs in memory. Keep external calls in
  the async authorization method. `Roster` checks the bundled JSON assignments.
- To keep key authentication with a different ownership store, supply
  `Providers::new(Arc::new(ignis::network::accounts::PublicKeyAuth), store)`.
  To use both bundled adapters programmatically, call `Roster::load(path)?.providers()`.

Protocol 19 encodes `Proof.hint` as the existing 32-byte `key` field and
`Proof.credential` as the `signature` byte array. The hint is untrusted.
The complete encoded JSON hello must fit 4096 bytes. Use compact credentials
and keep long-lived secrets on the client. A provider must verify the binding
for this connection and character. A static bearer value alone is insufficient.

The server permits up to 32 concurrent provider admissions. The authentication
and ownership futures share a three-second deadline. Overload, timeout and
errors reject the request. Implementations must use nonblocking I/O and
handle cancellation. The host sees the verified subject and selection only.
Resume uses the existing session ticket, so revocation in an external store
does not automatically terminate a live or resumable session.
