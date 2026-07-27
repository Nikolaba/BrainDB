# BrainDB_NEW

Serbian version: `README.md`

BrainDB_NEW is a local Rust hybrid database engine (relational + graph + vector) with a CLI, web UI + JSON API, a TCP application listener, generated user endpoints, per-database JWT/auth grants, an Agent API for cognitive agents, and an MVP distributed layer (Raft / replicas / sharding).

## Current status (what is done)

Work is organized in phases:

| Phase | Status | What |
|-------|--------|------|
| **0+1** | done | WAL correctness, startup/replay performance |
| **2** | done | PK index, graph adjacency index, HNSW vector index, binary compressed snapshots (`.mdb`) |
| **B** | done | query planner, `EXPLAIN`, ScanStrategy, hash join, predicate push-down |
| **C** | done | Agent API (`session` / `query` / `experience`), emotional filter, OpenAPI |
| **D** | done (MVP) | Raft, snapshot transfer, read replicas, hash sharding, `/api/health` |
| **SQL feat** | done | `TOP`/`LIMIT`, `DATE`/`DATETIME`, `CAST`, SELECT expressions, date/string functions, arithmetic |
| **Memory** | foundation | working memory, retrieval scoring, confidence gate, schema+delta model |

Phase details below; the earlier admin/UI/auth surface still applies.

## Main features

- SQL-like parser and execution layer (expressions, `CAST`, functions, `TOP`/`LIMIT`)
- tables with a PK index (O(1) primary-key lookup)
- graph edge collections with an adjacency index
- vector collections with an HNSW similarity index (`hnsw_rs`)
- query planner + `EXPLAIN` (CLI / HTTP `/api/explain` / Web Studio)
- hash join for larger tables; index-aware `ScanStrategy`
- procedures and functions
- snapshot + WAL persistence (legacy `.mdf` JSON + new compressed `.mdb`)
- JWT auth for the HTTP API; TCP login/session for applications
- web admin UX (`Object Explorer > Security > Users`, Endpoints, Terminal)
- generated read-only endpoints (`JSON` / `XML` / `Protobuf`)
- Agent API for session / recall / experience storage
- distributed MVP: Raft command replication, snapshot transfer, read replicas, sharding, health

## Technologies

- Rust 2021
- `actix-web`, `actix-files`, `actix-cors`, `utoipa` / Swagger UI
- `tokio`, `rustls`
- `serde`, `serde_json`, `bincode`, `zstd`
- `hnsw_rs`, `chrono`, `argon2`, `jsonwebtoken`
- `quick-xml`, `prost`
- plain `HTML/CSS/JS` frontend with no build step

## Quick start

### 1. CLI mode

```bash
cargo run
```

### 2. Web mode

```bash
cargo run -- --web
```

Starts:
- the web listener from `brain_config.json`
- the optional TCP application listener
- the optional generated-endpoint listener

### 3. AGIBrain seed (optional)

```text
run 'scripts/setup_agibrain.bql'
```

Creates the `AGIBrain` database with agent tables, a graph edge collection, and vector collections.

## Configuration

The main runtime config is `brain_config.json`. For a clean setup, copy `brain_config.example.json`.

Recommended local `server` section:

```json
"server": {
  "https_enabled": false,
  "https_host": "127.0.0.1",
  "https_port": 8080,
  "tls_cert_path": "./certs/localhost.crt",
  "tls_key_path": "./certs/localhost.key",
  "tcp_enabled": true,
  "tcp_host": "127.0.0.1",
  "tcp_port": 14330,
  "generated_user_endpoints": {
    "enabled": false,
    "https_enabled": false,
    "host": "127.0.0.1",
    "port": 9080,
    "tls_cert_path": "./certs/generated_endpoints.crt",
    "tls_key_path": "./certs/generated_endpoints.key"
  }
}
```

Notes:
- `14330` is a safer local TCP port (`1433` is often taken by SQL Server).
- `https_enabled = false` → plain HTTP on the same host/port.
- generated endpoints use a separate listener (`generated_user_endpoints`).

## First login

### Web bootstrap

If no logins exist yet, create the first admin from the web UI.

### CLI bootstrap

```sql
create login admin with password 'Secret123'
alter login admin enable api
alter login admin enable tcp
grant owner on database master to admin
```

`owner` on `master` acts as server-admin for remote `CREATE DATABASE` and web admin routes.

## HTTP auth

```http
POST /api/auth/login
Content-Type: application/json

{"username":"admin","password":"Secret123"}
```

Token:

```http
Authorization: Bearer <token>
```

Swagger UI: `/api/docs/` · OpenAPI JSON: `/api/openapi.json`

## Agent API (phase C)

Language-agnostic HTTP API for agents that use BrainDB as long-term memory.

| Method | Path | Purpose |
|--------|------|---------|
| `POST` | `/api/agent/session` | create a session |
| `POST` | `/api/agent/query` | recall / explore (emotional filter + working memory) |
| `POST` | `/api/agent/experience` | store a lived experience |

Inactive sessions are pruned after **30 minutes**. Full reference: [`docs/agent_api.md`](docs/agent_api.md).

## Distributed layer (phase D)

Sits above local WAL/snapshots; local durability is unchanged.

| Module | Role |
|--------|------|
| `distributed/raft.rs` | leader election, AppendEntries, quorum commit |
| `distributed/snapshot_transfer.rs` | InstallSnapshot chunk streaming |
| `distributed/read_replica.rs` | QueryRouter — writes→leader, reads→followers |
| `distributed/shard.rs` | hash sharding `hash(pk) % N` (single-shard SQL MVP) |
| `distributed/health.rs` | heartbeats + `GET /api/health` |

Details: [`docs/distributed.md`](docs/distributed.md).

## Query planner (phase B)

```sql
EXPLAIN SELECT * FROM users.accounts WHERE id = 1
```

Or HTTP:

```http
POST /api/explain
```

The planner chooses `ScanStrategy` (PK lookup vs full scan), join strategy (hash join for larger tables), and applies predicate push-down for nested vector/graph paths. Web Studio visualizes the plan.

## Indexes and storage (phase 2)

- **tables:** `pk_index` → O(1) `SELECT` by primary key
- **graph:** adjacency index for traversal
- **vector:** HNSW index for similarity search
- **snapshot:** binary + zstd compression in `.mdb` (legacy `.mdf` still loadable)

## TCP application access

Typically `127.0.0.1:14330`, JSON per line.

```json
{"action":"login","username":"admin","password":"Secret123"}
{"action":"list_databases"}
{"action":"use_database","database":"master"}
{"action":"execute","sql":"select * from users.accounts"}
{"action":"save","database":"master"}
```

## Core SQL-like commands

### Databases

```sql
create database demo
create database demo at 'C:/data/demo.mdf'
drop database demo
use database demo
```

### Logins and grants

```sql
create login nikola with password 'Secret123'
alter login nikola enable api
alter login nikola enable tcp
grant read on database master to nikola
grant write on database master to nikola
grant owner on database master to nikola
```

### Tables + newer SQL

```sql
create table users.accounts (id int, name nvarchar(50), age int, created_at datetime)
insert into users.accounts values (1, 'John', 25, '2024-06-15 14:30:00')

select top 10 * from users.accounts where age > 20
select * from users.accounts limit 5
select cast(age as float) from users.accounts
select age * 2 + 1 from users.accounts
select upper(name), year(created_at), now() from users.accounts
explain select * from users.accounts where id = 1

delete from users.accounts where id = 1
truncate table users.accounts
drop table users.accounts
```

Supported SELECT helpers include: `YEAR`, `MONTH`, `DAY`, `HOUR`, `MINUTE`, `SECOND`, `NOW`, `LEN`/`LENGTH`, `UPPER`, `LOWER`, arithmetic `+ - * /`, and `CAST(... AS ...)`.

### Graphs

```sql
create graph edge social.relationships
insert into graph social.relationships (users.accounts, 1, 'knows', users.accounts, 2)
select * from graph social.relationships
```

- graph edge collections are supported; "nodes" are table rows referenced by edges
- explorer / `sys.graphs` node count = unique `from`/`to` endpoints

### Vectors

```sql
create vector embeddings.user_vectors
insert into vector embeddings.user_vectors (users.accounts, 1, [0.1, 0.2, 0.3])
select * from vector embeddings.user_vectors
find vector embeddings.user_vectors similar to 'C:/images/target.jpg'
```

Collection dimension comes from the database vectorization config; manual inserts must match it.

### Procedures

```sql
create procedure utils.seed_user (id int, name nvarchar(50)) as begin
insert into users.accounts values (id, name)
end

call utils.seed_user (1, 'John')
```

### System catalog

```sql
select * from sys.databases
select * from sys.files
select * from sys.tables
select * from sys.columns
select * from sys.graphs
select * from sys.vectors
```

## Web admin UI

SSMS-style explorer:

- `Object Explorer > Security > Users` / `Settings`
- `Object Explorer > Endpoints > <database> > <endpoint>`
- right-click: Add user, Properties, Drop, Select Top 100, Edit Top 50
- query editor: `Convert to Endpoint`, `EXPLAIN` visualization, `Save Query` (`.bql`, or `Ctrl+S`)
- `Help` → BrainDB Help + API Docs; `Terminal` → multi-runtime terminal

### Generated user endpoints

- registered from the query editor (`Convert to Endpoint`)
- v1: read-only `SELECT` / catalog queries
- JWT Bearer auth; separate listener
- `?format=json|xml|protobuf` or `Accept` header

```http
GET /endpoints/account-by-id?id=1&format=json
Authorization: Bearer <token>
```

### Web terminal runtimes

- `BrainDB` — SQL / `.bql` (`run 'C:\path\to\script.bql'`)
- `Python` / `PowerShell` — one stateless command per request (requires the matching login checkbox)

## Persistence

- `brain_config.json` — registry + server/auth
- `.mdf` — legacy JSON snapshot
- `.mdb` — binary + zstd compressed snapshot
- `.wal` — write-ahead log

`loadToStorage` and graceful shutdown persist state to disk.

## Tests and benches

Integration tests use isolated configs and should not overwrite local `brain_config.json`.

```bash
# SQL / execution
cargo test --test sql_features
cargo test --test parser_execution
cargo test --test faza_b_planner
cargo test --test faza_b_scan_strategy
cargo test --test faza_b_hash_join
cargo test --test faza_b_pushdown

# indexes / snapshot
cargo test --test faza2_pk_index
cargo test --test faza2_graph_index
cargo test --test faza2_hnsw
cargo test --test faza2_snapshot
cargo test --test faza0_correctness

# agent + distributed
cargo test --test faza_c_session
cargo test --test faza_c_query
cargo test --test faza_c_experience
cargo test --test faza_d_raft
cargo test --test faza_d_snapshot
cargo test --test faza_d_read_replica
cargo test --test faza_d_shard
cargo test --test faza_d_health

# benches
cargo bench --bench startup
cargo bench --bench wal_replay
```

E2E smoke: `.\full_test.ps1` (optional `-Username`, `-Password`, `-SaveToStorage`).

## Repository structure

```text
src/
  access/          TCP application protocol
  agent/           Agent API (session, query, experience)
  api/             HTTP routes + handlers + OpenAPI
  auth/            login, JWT, grants
  distributed/     Raft, replicas, shard, health
  execution/       executor, planner, expr eval
  graph/           edge collections + adjacency
  memory/          working memory, scoring, schema+delta
  parser/          SQL-like AST + parse
  storage/         WAL + snapshots (.mdf / .mdb)
  table/           tables + PK index + ScanStrategy
  vector/          collections + HNSW
  user_endpoints/  generated endpoints
  terminal/        web terminal runtimes
web/               admin UI
docs/              agent_api.md, distributed.md
.docs/             architecture, roadmap, memory spec
tests/             phase integration tests
scripts/           e.g. setup_agibrain.bql
benches/           startup, wal_replay
```

## GitHub preparation

Commit: `src/`, `web/`, `tests/`, `docs/`, `.docs/`, `.cursor/rules/`, `README.md`, `README_EN.md`, `scripts/`, `benches/`, `brain_config.example.json`.

Do not commit: local `brain_config.json`, `.mdf` / `.mdb` / `.wal`, `target/`, `certs/`, private keys.

## Additional documentation

- [`docs/agent_api.md`](docs/agent_api.md) — Agent API
- [`docs/distributed.md`](docs/distributed.md) — distributed layer
- [`.docs/overview.md`](.docs/overview.md)
- [`.docs/architecture.md`](.docs/architecture.md)
- [`.docs/commands-and-syntax.md`](.docs/commands-and-syntax.md)
- [`.docs/persistence-and-runtime-files.md`](.docs/persistence-and-runtime-files.md)
- [`.docs/brain-memory-roadmap.md`](.docs/brain-memory-roadmap.md)
- [`.docs/brain-execution-plan-v1-v5.md`](.docs/brain-execution-plan-v1-v5.md)
- [`.docs/memory-model-spec.md`](.docs/memory-model-spec.md)
- [`.docs/development-workflow.md`](.docs/development-workflow.md)
- [`.docs/help.md`](.docs/help.md)
