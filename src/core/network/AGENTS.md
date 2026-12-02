# AGENTS.md - Network Module

Client-server networking on renet. For architecture, server types, channels and setup walkthroughs, see `docs/architecture/network.md` and the `ryo-network` skill.

## The `network` Feature

Networking is the cargo feature `network`, off by default: a game turns it on with `ryo2d = { .., features = ["network"] }`, and `matchbox` (the WebRTC transport) turns it on too. `renet` and `renet_netcode` are built only with it, and the module is never built for the web. The module's declaration and its prelude lines are under `#[cfg(all(feature = "network", not(target_arch = "wasm32")))]`; the WebRTC names keep `#[cfg(all(feature = "matchbox", not(target_arch = "wasm32")))]`.

One `cfg` is enough because nothing in the engine outside this module, the module list (`src/core/mod.rs`) and the prelude (`src/lib.rs`) names networking or its crates. Keep it so: `networking_is_named_only_in_its_module_the_module_list_and_the_prelude` (`src/core/mod.rs`) fails on a line elsewhere in `src/` that does. The networking demo, `leap-king`, the skill examples and the `./dev` commands that test the engine alone turn the feature on; the integration and e2e networking tests are under `#[cfg(feature = "network")]`.

Submodule docs:
- `transport/AGENTS.md` - UDP/WebRTC transports, signaling
- `replication/AGENTS.md` - Entity/component synchronization
- `rpc/AGENTS.md` - Remote procedure calls

## Design Decisions

### User-Managed Networking

Unlike audio (engine-managed), networking is **user-managed**:
- The game owns the server/client and calls `update()` in its own update loop
- The game decides when to use replication vs RPCs vs raw messages

### ListenServer Design

`ListenServer` wraps `NetworkServer` for player-hosted games:
- Host has a virtual client ID (`LOCAL_HOST_ID = 0`)
- Host messages are NOT networked - handle them directly in game logic
- `all_clients()` iterates host + remotes; `is_host()` identifies the local player

## Replication vs RPC vs NetworkAction

| Use | For | Examples |
|-----|-----|----------|
| Replication | Continuous state | Position, health, ammo |
| RPC | Player input (client → server), one-shot events | Move/jump input, chat, score, round start |
| NetworkAction | Discrete state change needing instant local feedback | Respawn |

Both networked examples send move/jump input as an RPC (`LeapInputRpc`, `PlayerInputRpc`). Rule of thumb: happens once, no interpolation → RPC; continuous → replication.

## Client-Side Prediction

- On `UpdateResult::StoredForReconciliation`, replay unacked inputs (`InputProcessor::reconcile`)
- Server-driven respawn/teleport: call `PredictionHelper::force_correction()` so the local entity takes the server position
- Client-initiated respawn: do NOT force a correction, because the server position is stale until it catches up (see leap-king `scenes/game.rs`)

## NetworkInput Required Fields

| Mark `#[network_input(required)]` | Leave optional |
|-----------------------------------|----------------|
| Direction/facing | Button press states |
| Player slot/ID | Magnitudes that can be 0 |
| Target position | Optional actions |
| State that affects others | Local-only data |

## Testing

- `tests/integration/{network,network_action,network_input,input_handler,prediction}.rs` - `./dev test:integration` (`cargo test --test integration --features network`)
- WebRTC tests in `tests/integration/network.rs` need `--features matchbox`
- `tests/e2e/network.rs` - `cargo test --test e2e --features network`
- The module's unit tests - `cargo test --lib --features network -- core::network`

## Notes for AI Agents

1. **Collect clients before iterating** - `server.clients()` borrows the server
2. **Protocol IDs must match** - Mismatched IDs cause silent connection failures
3. **Use debug assertions** - `warn_if_not_dirty::<T>()` catches a missing `mark_dirty` (no-op in release)
4. **Use the NetworkInput builder** - Required fields prevent missing-data bugs
5. **Use NetworkAction for dual execution** - `execute_action_server` always applies on the server, ignoring `apply_locally()`
6. **Use `Predicted` for client-side prediction** - Handles spawn tracking and reconciliation
