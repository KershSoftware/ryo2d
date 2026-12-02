---
name: ryo-network
description: Multiplayer networking with Ryo2D - client-server, replication, RPCs.
metadata:
  version: 1.1.0
---

# Ryo2D Networking

You help users build multiplayer games using Ryo2D's networking system. You understand client-server architecture, state replication, and RPC patterns.

**For complete API signatures, see the `ryo-api` skill.**

## Turning Networking On

Networking is the cargo feature `network`, off by default. Without it none of the names below are in the prelude:

```toml
[dependencies]
ryo2d = { path = "../ryo2d", features = ["network"] }
```

The `matchbox` feature (the WebRTC transport) turns `network` on too. Networking is native only: it is not built for the web, with or without the feature.

## Architecture Overview

Ryo2D uses **renet** for reliable networking with a host-authoritative model. Supports both UDP (LAN) and WebRTC (internet with NAT traversal):

```
┌─────────────────────────────────────────────────────────────┐
│                        Game Code                            │
│  ┌───────────────────────────────────────────────────────┐  │
│  │        ReplicationManager + Rpc + NetworkAction       │  │
│  └─────────────────────────┬─────────────────────────────┘  │
│                            │                                │
│  ┌─────────────────┐  ┌────┴────┐  ┌─────────────────┐      │
│  │ NetworkServer   │  │ServerLike│  │ NetworkClient   │      │
│  │ ListenServer    │◄─┤  trait   │  │ (players)       │      │
│  └────────┬────────┘  └─────────┘  └────────┬────────┘      │
└───────────┼─────────────────────────────────┼───────────────┘
            │                                 │
            ▼                                 ▼
┌─────────────────────────────────────────────────────────────┐
│                    Transport Layer                          │
│  ┌───────────────────┐        ┌───────────────────────┐     │
│  │   UDP (default)   │        │  WebRTC (matchbox)    │     │
│  │   LAN / direct    │        │  NAT traversal        │     │
│  └───────────────────┘        └───────────────────────┘     │
└─────────────────────────────────────────────────────────────┘
```

## Server Types

| Type | Use Case | Description |
|------|----------|-------------|
| `NetworkServer` | Dedicated server | Pure server, no local player |
| `ListenServer` | Player-hosted | Host plays while serving others |
| `NetworkClient` | Remote players | Connects to either server type |

## Quick Start: ListenServer (Player-Hosted)

```rust
use ryo2d::prelude::*;

// Host creates server
let server = ListenServer::new(NetworkServerConfig {
    port: 7777,
    max_clients: 4,
    protocol_id: 0x12345678,
    ..Default::default()  // UDP transport
})?;

let host_id = server.host_id();  // Host's virtual client ID

// Client connects
let client = NetworkClient::connect(NetworkClientConfig::udp(
    "127.0.0.1:7777".parse()?,
    0x12345678,  // protocol_id - must match!
))?;
```

## Update Loop Pattern

**Critical:** Both server and client need `update()` called every frame.

<!-- self: server: Option<ListenServer>, client: Option<NetworkClient>, connected: bool -->
<!-- with: use std::time::Duration; impl Example { fn spawn_player(&mut self, ctx: &mut SceneContext, client_id: ClientId) {} fn remove_player(&mut self, ctx: &mut SceneContext, client_id: ClientId) {} } -->
```rust
fn update(&mut self, ctx: &mut SceneContext, dt: f32) -> SceneAction {
    // Update network
    if let Some(server) = &mut self.server {
        server.update(Duration::from_secs_f32(dt));

        // Process events (collect first: events() borrows the server mutably)
        let events: Vec<_> = server.events().collect();
        for event in events {
            match event {
                NetworkEvent::ClientConnected { client_id } => {
                    self.spawn_player(ctx, client_id);
                }
                NetworkEvent::ClientDisconnected { client_id, .. } => {
                    self.remove_player(ctx, client_id);
                }
                _ => {}
            }
        }
    }

    if let Some(client) = &mut self.client {
        client.update(Duration::from_secs_f32(dt));

        let events: Vec<_> = client.events().collect();
        for event in events {
            match event {
                NetworkEvent::Connected => {
                    self.connected = true;
                }
                NetworkEvent::Disconnected { .. } => {
                    self.connected = false;
                }
                _ => {}
            }
        }
    }

    SceneAction::Continue
}
```

## Channels

| Channel | Guarantee | Use For |
|---------|-----------|---------|
| `Unreliable` | Best-effort | Position updates, frequent state |
| `ReliableOrdered` | Delivery + FIFO order | Spawns, RPCs, chat |
| `ReliableUnordered` | Delivery, any order | Independent one-off events |
| `ReplicationReliable` | Delivery + FIFO order | Reserved for replication; don't send game messages on it |
| `ReplicationUnreliable` | Best-effort | Reserved for replication; don't send game messages on it |

<!-- given: mut server: ListenServer, mut client: NetworkClient, client_id: ClientId, position_bytes: Vec<u8>, rpc_bytes: Vec<u8>, state_bytes: Vec<u8> -->
```rust
// Send unreliable (position updates)
server.send(client_id, Channel::Unreliable, &position_bytes);

// Send reliable (important events)
client.send(Channel::ReliableOrdered, &rpc_bytes);

// Broadcast to all clients
server.broadcast(Channel::Unreliable, &state_bytes);
```

## Receiving Messages

<!-- given: mut server: ListenServer, mut client: NetworkClient, client_id: ClientId -->
```rust
// Server receives from specific client
while let Some(data) = server.receive(client_id, Channel::ReliableOrdered) {
    // Process data...
}

// Client receives from server
while let Some(data) = client.receive(Channel::Unreliable) {
    // Process data...
}
```

## Replication vs RPCs

| Use Replication | Use RPCs |
|-----------------|----------|
| Position, rotation | Player actions (jump, attack) |
| Health, ammo | One-shot events (score, chat) |
| Continuous state | Menu interactions |

## Component Replication

### 1. Implement Replicated Trait

```rust
use serde::{Serialize, Deserialize};

// A replicated type is a component: received values are inserted on the entity
#[derive(Component, Clone, Serialize, Deserialize)]
struct PlayerPosition {
    x: f32,
    y: f32,
}

impl Replicated for PlayerPosition {
    fn component_id() -> ComponentTypeId {
        ComponentTypeId::from_name("PlayerPosition")
    }
    fn component_name() -> &'static str {
        "PlayerPosition"
    }
}
```

### 2. Setup ReplicationManager

<!-- with: #[derive(Component, Clone, serde::Serialize, serde::Deserialize)] struct PlayerPosition { x: f32, y: f32 } impl Replicated for PlayerPosition { fn component_id() -> ComponentTypeId { ComponentTypeId::from_name("PlayerPosition") } fn component_name() -> &'static str { "PlayerPosition" } } -->
```rust
// Server
let mut replication = ReplicationManager::new_server();
replication.register::<Transform>();
replication.register::<PlayerPosition>();

// Client (must register same types!)
let mut replication = ReplicationManager::new_client();
replication.register::<Transform>();
replication.register::<PlayerPosition>();
```

### 3. Spawn Networked Entities

<!-- given: mut replication: ReplicationManager, mut world: World, mut server: NetworkServer, client_id: ClientId, x: f32, y: f32 -->
<!-- with: #[derive(Component, Clone, serde::Serialize, serde::Deserialize)] struct PlayerPosition { x: f32, y: f32 } impl Replicated for PlayerPosition { fn component_id() -> ComponentTypeId { ComponentTypeId::from_name("PlayerPosition") } fn component_name() -> &'static str { "PlayerPosition" } } -->
```rust
let entity = replication.spawn_networked(
    &mut world,
    NetworkEntityBuilder::new()
        .client_owned(client_id) // Client controls this entity
        .with_component(Transform::from_xy(x, y))
        .with_component(PlayerPosition { x, y }),
);

// Non-replicated components (sprites, colliders) are added as usual
// with world.entity_mut(entity).insert(..)

// When a client connects, bring it up to date
replication.register_client(client_id);
replication.send_full_state(&world, &mut server, client_id);
```

Spawn messages (and full-state syncs) carry the current value of every registered component the entity has when `broadcast_updates()` runs: `with_component` values are there from the start, and replicated components inserted later must be added before the next `broadcast_updates()`. Clients then never see an entity without its initial state. Later changes are sent as unreliable deltas, only for components you `mark_dirty`. Changes are re-sent to each client until it acknowledges them (`process_incoming()` acknowledges automatically), so a lost packet is recovered on the next broadcast. Changes go out in batches of at most 16 KiB of encoded changes, never-sent components first, so a large backlog arrives over several broadcasts (about 16 KB of changes per client per `broadcast_updates()`); a new client starts from its full-state sync (call `send_full_state` on connect, as shown above). As a safety net the server also re-sends every replicated component's current value every 300 `broadcast_updates()` calls by default (about 5 s; tune with `replication.set_refresh_interval(n)`, `0` turns it off), spread over several broadcasts in messages of at most 8 KiB of encoded values.

### 4. Broadcast Updates

<!-- given: mut replication: ReplicationManager, mut world: World, entity: Entity, mut server: NetworkServer, mut client: NetworkClient -->
<!-- with: #[derive(Component, Clone, serde::Serialize, serde::Deserialize)] struct PlayerPosition { x: f32, y: f32 } impl Replicated for PlayerPosition { fn component_id() -> ComponentTypeId { ComponentTypeId::from_name("PlayerPosition") } fn component_name() -> &'static str { "PlayerPosition" } } -->
```rust
// After modifying replicated components
replication.mark_dirty::<PlayerPosition>(entity);

// Broadcast to clients
replication.broadcast_updates(&world, &mut server);

// Client processes incoming
replication.process_incoming(&mut world, &mut client);
```

On disconnect, call `replication.remove_client(client_id)` to free that client's replication state at once; otherwise it is dropped on the next `broadcast_updates()`.

Limits: each component update must fit in one message, under renet's per-tick budget (about 60 KB per connection, shared with game traffic) and under WebRTC's 64 KB message limit, so keep replicated components small. The same applies to each entity's spawn (the full state is sent as one message per entity).

Call `broadcast_updates()` every frame. `process_incoming()` takes any `ClientLike` (e.g. `NetworkClient`) and reads only the reserved `ReplicationReliable` / `ReplicationUnreliable` channels, so the default channels stay yours for RPCs and game messages.

## Remote Procedure Calls (RPCs)

### 1. Define RPC

<!-- with: use serde::{Deserialize, Serialize}; -->
```rust
#[derive(Clone, Serialize, Deserialize)]
struct PlayerInputRpc {
    move_x: f32,
    jump: bool,
}

impl Rpc for PlayerInputRpc {
    fn rpc_id() -> RpcTypeId {
        RpcTypeId::from_name("PlayerInputRpc")
    }
    fn rpc_name() -> &'static str {
        "PlayerInputRpc"
    }
}
```

### 2. Send RPC

<!-- given: mut client: NetworkClient, mut server: NetworkServer, score_rpc: ScoreRpc -->
<!-- with: use serde::{Deserialize, Serialize}; #[derive(Clone, Serialize, Deserialize)] struct PlayerInputRpc { move_x: f32, jump: bool } impl Rpc for PlayerInputRpc { fn rpc_id() -> RpcTypeId { RpcTypeId::from_name("PlayerInputRpc") } fn rpc_name() -> &'static str { "PlayerInputRpc" } } #[derive(Clone, Serialize, Deserialize)] struct ScoreRpc { points: u32 } impl Rpc for ScoreRpc { fn rpc_id() -> RpcTypeId { RpcTypeId::from_name("ScoreRpc") } fn rpc_name() -> &'static str { "ScoreRpc" } } -->
```rust
// Client sends to server
let rpc = PlayerInputRpc { move_x: 1.0, jump: true };
let serialized = SerializedRpc::from_rpc(
    &rpc,
    client.client_id(),
    RpcTarget::Server
)?;
client.send(Channel::ReliableOrdered, &serialized.to_bytes()?);

// Server broadcasts to all
let serialized = SerializedRpc::from_rpc(
    &score_rpc,
    0,  // Server sender ID
    RpcTarget::Broadcast
)?;
server.broadcast(Channel::ReliableOrdered, &serialized.to_bytes()?);
```

### 3. Receive and Process RPC

<!-- given: mut server: NetworkServer -->
<!-- with: use serde::{Deserialize, Serialize}; #[derive(Clone, Serialize, Deserialize)] struct PlayerInputRpc { move_x: f32, jump: bool } impl Rpc for PlayerInputRpc { fn rpc_id() -> RpcTypeId { RpcTypeId::from_name("PlayerInputRpc") } fn rpc_name() -> &'static str { "PlayerInputRpc" } } fn apply_input(client: ClientId, input: &PlayerInputRpc) {} -->
```rust
// Server processes client RPCs
for client_id in server.clients().collect::<Vec<_>>() {
    while let Some(data) = server.receive(client_id, Channel::ReliableOrdered) {
        if let Ok(serialized) = SerializedRpc::from_bytes(&data) {
            if let Ok(rpc) = serialized.into_rpc::<PlayerInputRpc>() {
                // rpc.payload contains the data
                // rpc.sender is the client who sent it
                apply_input(rpc.sender, &rpc.payload);
            }
        }
    }
}
```

## ListenServer Specifics

<!-- given: config: NetworkServerConfig, client_id: ClientId -->
```rust
let server = ListenServer::new(config)?;

// Host's virtual client ID (always 0)
let host_id = server.host_id();

// Check if a client is the host
if server.is_host(client_id) {
    // This is the local player
}

// Iterate all clients (host + remotes)
for client_id in server.all_clients() {
    // Process each player
}

// Iterate only remote clients (excludes host)
for client_id in server.remote_clients() {
    // Send network messages (host doesn't need them)
}

// Player count
server.player_count()  // Includes host
```

## Common Patterns

### Avoiding Borrow Issues

```rust,ignore
// BAD: Borrows server twice
for client_id in server.clients() {  // Borrows server
    server.send(client_id, Channel::Unreliable, &bytes);  // Can't borrow again!
}
```

<!-- given: mut server: ListenServer, bytes: Vec<u8> -->
```rust
// GOOD: Collect first
let clients: Vec<_> = server.clients().collect();
for client_id in clients {
    server.send(client_id, Channel::Unreliable, &bytes);
}

// Also for events
let events: Vec<_> = server.events().collect();
for event in events {
    match event {
        NetworkEvent::ClientConnected { client_id } => {}
        _ => {}
    }
}
```

### Position Sync (Simple Approach)

<!-- self: players: std::collections::HashMap<ClientId, Entity>, world: World, server: ListenServer -->
<!-- with: use std::collections::HashMap; #[derive(Clone)] struct PositionUpdate { client_id: ClientId, x: f32, y: f32 } fn serialize(updates: &[PositionUpdate]) -> Result<Vec<u8>, Box<dyn std::error::Error>> { Ok(Vec::new()) } -->
```rust
// Server broadcasts positions every frame
fn broadcast_positions(&mut self) -> Result<(), Box<dyn std::error::Error>> {
    let mut updates = Vec::new();
    for (&client_id, &entity) in &self.players {
        if let Some(t) = self.world.get::<Transform>(entity) {
            updates.push(PositionUpdate { client_id, x: t.translation.x, y: t.translation.y });
        }
    }

    let bytes = serialize(&updates)?;
    for client_id in self.server.remote_clients().collect::<Vec<_>>() {
        self.server.send(client_id, Channel::Unreliable, &bytes);
    }
    Ok(())
}
```

<!-- self: players: std::collections::HashMap<ClientId, Entity> -->
<!-- given: client: &mut NetworkClient, world: &mut World -->
<!-- with: use std::collections::HashMap; struct PositionUpdate { client_id: ClientId, x: f32, y: f32 } fn deserialize(data: &[u8]) -> Result<Vec<PositionUpdate>, Box<dyn std::error::Error>> { Ok(Vec::new()) } -->
```rust
// Client applies received positions
while let Some(data) = client.receive(Channel::Unreliable) {
    let updates: Vec<PositionUpdate> = deserialize(&data)?;
    for update in updates {
        if let Some(entity) = self.players.get(&update.client_id) {
            if let Some(mut t) = world.get_mut::<Transform>(*entity) {
                t.translation = Vec2::new(update.x, update.y);
            }
        }
    }
}
```

## Error Handling

<!-- given: config: NetworkServerConfig -->
```rust
// Network operations return Result<_, NetworkError>
match ListenServer::new(config) {
    Ok(server) => { /* success */ }
    Err(NetworkError::InitError(msg)) => { /* port in use, etc */ }
    Err(NetworkError::ConnectionError(msg)) => { /* connection failed */ }
    Err(e) => { /* other errors */ }
}
```

## Protocol ID

The `protocol_id` acts as a version check:
- Server and client must have matching IDs
- Use different IDs for incompatible game versions
- Builds from engine versions with a different replication protocol can't talk to each other, so change `protocol_id` when you upgrade the engine
- Mismatched clients silently fail to connect

```rust
// Use a unique ID for your game
const PROTOCOL_ID: u64 = 0x4D594741_4D450001; // "MYGAME" + version
```

## Transport Selection

| Scenario | Transport | Config |
|----------|-----------|--------|
| LAN / development | UDP (default) | `NetworkServerConfig::default()` |
| Internet play | WebRTC | `TransportConfig::WebRtc(...)` |
| Strict NAT | WebRTC + TURN | `WebRtcConfig::new(...).with_turn(...)` |

### UDP (Default - LAN)

```rust
// Server
let config = NetworkServerConfig::default();  // Uses UDP
let server = NetworkServer::new(config)?;

// Client
let config = NetworkClientConfig::udp("192.168.1.100:7777".parse()?, 0x12345678);
let client = NetworkClient::connect(config)?;
```

### WebRTC (Internet - requires `matchbox` feature)

```rust,ignore
// Enable in Cargo.toml: ryo2d = { features = ["matchbox"] } (it turns on `network` too)

// Server
let config = NetworkServerConfig {
    transport: TransportConfig::WebRtc(WebRtcConfig::new(
        "wss://signaling.example.com",
        "my-game-room",
    )),
    ..Default::default()
};

// Client
let config = NetworkClientConfig::webrtc(WebRtcConfig::new(
    "wss://signaling.example.com",
    "my-game-room",
));
```

### Testing Netplay

Use the CLI for quick testing with friends:

```bash
ryo2d netplay start             # Start temp signaling server
ryo2d netplay ip                # Show LAN/WAN IPs
```

## Notes

1. **Call update() every frame** - Required for network processing
2. **Collect iterators before mutating** - Avoid borrow checker issues
3. **Register same components** - Server and client must match
4. **Protocol IDs must match** - Or connections silently fail
5. **Use Unreliable for frequent data** - Positions, non-critical state
6. **Use ReliableOrdered for events** - Spawns, RPCs, important state
7. **Host ID is always 0** - For ListenServer
8. **WebRTC needs signaling** - Use `ryo2d netplay start` for testing
