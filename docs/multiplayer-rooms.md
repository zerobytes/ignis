# Playing with friends

Open the gameplay panel with **F6 → Online**. Each participant needs the
same compatible Ignis build. The host needs a scene with one authored
`Player` per seat. The default room supports up to 64 seats. Planetary
runtime, inspection flight and granular scenes remain offline.

1. The host chooses a room name, capacity and optional password, then clicks
   **Hospedar**. The local game is suspended. A separate authoritative world
   starts from the scene or restores the saved room with that name.
2. Use **Copiar convite** and share the code privately. Give the password
   separately. Guests paste the code and click **Entrar**. The host also
   connects as a regular authenticated player.
3. Each person creates a character once, then selects it. A slot stays bound
   to that account even after leaving. The first slot belongs to the host.
   A full roster requires a new room for new players.
4. Everyone checks **Estou pronto**. The leader starts the simulation.
   The list identifies the authored Player each session controls. Leadership
   can move between sessions. It grants start and kick permissions only.
   Kicking a guest revokes their session and blocks their account for this
   run. The host cannot be kicked. No ownership of characters or saves moves.
5. Guests can leave independently. The host saves and ends the room for
   everyone. The suspended local game returns. Reopening the room issues a
   new certificate and invitation.

## Connectivity

The invitation carries a numeric IPv4 endpoint, the pinned QUIC certificate
and an access secret. Treat it as a credential. The account key and password
stay on the device. A new connection proves access and account ownership
against the connection binding. The host can set a fixed UDP port and the
IPv4 address to include in the invite. Port zero selects a free port.
A loopback address limits the listener to this machine. Other addresses
advertise a listener bound to all IPv4 interfaces.

Optional LAN visibility broadcasts the invitation every two seconds on UDP
48591. Use it only on trusted networks. Set a password when sharing the LAN
with others. **Buscar salas na rede local** listens for five seconds. A
listing is untrusted until you recognize the host. Discovery never connects
automatically. A firewall, VPN or Wi-Fi client isolation can block discovery.

For a direct Internet connection the host needs a reachable public address,
the corresponding UDP firewall rule and, behind a router, a forwarding rule
using the same port. Automatic NAT traversal and a public relay are not
included. A lost connection triggers one resume attempt with the current
session ticket. The server reserves disconnected sessions for ten seconds.
A fresh selection may have to wait for this reservation to expire. The panel
shows QUIC round-trip time and cumulative lost packets for the connection.

## Integration and storage

The UI and trusted MCP caller share the `multiplayer_room` command. Example
requests for the host and the guest follow. Each object is a separate command.

```json
{"op":"multiplayer_room","operation":{"action":"host","name":"Valley","capacity":2,"port":4500,"visible_lan":false}}
```

```json
{"op":"multiplayer_room","operation":{"action":"join","invite":"<private invitation>"}}
```

Inspect with `{"op":"multiplayer_room","operation":{"action":"inspect"}}`.
Check `busy`, `error`, `characters` and `lobby` after asynchronous requests.
The host response contains the invitation. Keep it out of logs. Other actions
include `discover`, `refresh`, `create` with a name, `select` with a character ID,
`lobby` with a nested command such as `{"action":"ready","ready":true}`,
`{"action":"start"}`, `{"action":"kick","session":2}` or
`{"action":"transfer","session":2}`, and `leave`.

The built-in room uses the local adapters. It stores a device identity in
`identity.pk8` and a character manifest and world save per room under
`Multiplayer` beside the project library. An absolute `IGNIS_PROFILE_DIR`
overrides that directory. Keep it private and back it up securely. Losing
the account key loses access to the associated characters. The room ID
depends on the project root, scene path, scene name and room name. Keep
these stable along with the ordered Player slots and capacity. Saves use
the [world persistence](multiplayer-persistence.md) contract with a
1,800-tick interval. Dedicated hosts and embedded games can still supply
their own [providers](multiplayer-architecture.md).
