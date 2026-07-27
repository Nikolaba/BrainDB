# BrainDB Distributed Layer (Phase D)

Raft / replication / sharding sit **above** local WAL & snapshots. Local durability is unchanged; the cluster replicates logical commands and binary state.

## Components

| Module | Role |
|--------|------|
| `distributed/raft.rs` | Raft leader election, AppendEntries, quorum commit |
| `distributed/snapshot_transfer.rs` | InstallSnapshot chunk streaming (in-memory + TCP) |
| `distributed/read_replica.rs` | QueryRouter — writes→leader, reads→followers |
| `distributed/shard.rs` | Hash sharding `hash(pk) % N` (single-shard SQL MVP) |
| `distributed/health.rs` | Heartbeats + `/api/health` cluster view |

## HTTP

- `GET /api/health` — cluster nodes, leader, majority
- Query/Agent: optional `preferred_node` / header `X-BrainDB-Preferred-Node`

## Tests

```bash
cargo test --test faza_d_raft
cargo test --test faza_d_snapshot
cargo test --test faza_d_read_replica
cargo test --test faza_d_shard
cargo test --test faza_d_health
```
