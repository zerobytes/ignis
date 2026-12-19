# Multiplayer accounts and character ownership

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
