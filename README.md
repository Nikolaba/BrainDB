# BrainDB_NEW

Engleska verzija: `README_EN.md`

BrainDB_NEW je lokalni Rust hybrid database engine (relational + graph + vector) sa CLI-jem, web UI + JSON API-jem, TCP application listener-om, generated user endpoint-ima, JWT/auth modelom po bazi, Agent API-jem za kognitivne agente i MVP distributed slojem (Raft / replicas / sharding).

## Trenutno stanje (šta je urađeno)

Rad je organizovan u faze. Ukratko:

| Faza | Status | Šta |
|------|--------|-----|
| **0+1** | urađeno | WAL correctness, startup/replay performance |
| **2** | urađeno | PK index, graph adjacency index, HNSW vector index, binary compressed snapshot (`.mdb`) |
| **B** | urađeno | query planner, `EXPLAIN`, ScanStrategy, hash join, predicate push-down |
| **C** | urađeno | Agent API (`session` / `query` / `experience`), emotional filter, OpenAPI |
| **D** | urađeno (MVP) | Raft, snapshot transfer, read replicas, hash sharding, `/api/health` |
| **SQL feat** | urađeno | `TOP`/`LIMIT`, `DATE`/`DATETIME`, `CAST`, SELECT expressions, date/string funkcije, aritmetika |
| **Memory** | osnova | working memory, retrieval scoring, confidence gate, schema+delta model |

Detalji po fazama ispod; stariji admin/UI/auth sloj i dalje važi.

## Glavne mogućnosti

- SQL-like parser i execution layer (expressions, `CAST`, funkcije, `TOP`/`LIMIT`)
- tabele sa PK index-om (O(1) lookup po primary key)
- graph edge kolekcije sa adjacency index-om
- vector kolekcije sa HNSW similarity index-om (`hnsw_rs`)
- query planner + `EXPLAIN` (CLI / HTTP `/api/explain` / Web Studio)
- hash join za veće tabele; index-aware `ScanStrategy`
- procedure i funkcije
- snapshot + WAL persistence (legacy `.mdf` JSON + novi komprimovani `.mdb`)
- JWT auth za HTTP API; TCP login/session za aplikacije
- web admin UX (`Object Explorer > Security > Users`, Endpoints, Terminal)
- generated read-only endpoint-i (`JSON` / `XML` / `Protobuf`)
- Agent API za session / recall / experience storage
- distributed MVP: Raft command replication, snapshot transfer, read replicas, sharding, health

## Tehnologije

- Rust 2021
- `actix-web`, `actix-files`, `actix-cors`, `utoipa` / Swagger UI
- `tokio`, `rustls`
- `serde`, `serde_json`, `bincode`, `zstd`
- `hnsw_rs`, `chrono`, `argon2`, `jsonwebtoken`
- `quick-xml`, `prost`
- plain `HTML/CSS/JS` frontend bez build step-a

## Brzi start

### 1. CLI mode

```bash
cargo run
```

### 2. Web mode

```bash
cargo run -- --web
```

Pokreće:
- web listener iz `brain_config.json`
- opcioni TCP application listener
- opcioni generated-endpoint listener

### 3. AGIBrain seed (opciono)

```text
run 'scripts/setup_agibrain.bql'
```

Kreira `AGIBrain` bazu sa agent tabelama, graph edge-om i vector kolekcijama.

## Konfiguracija

Glavni runtime config je `brain_config.json`. Za čist setup kopiraj `brain_config.example.json`.

Preporučena lokalna `server` sekcija:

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

Napomene:
- `14330` je praktičniji lokalni TCP port (`1433` često zauzima SQL Server).
- `https_enabled = false` → HTTP na istom host/port-u.
- generated endpoint-i imaju zaseban listener (`generated_user_endpoints`).

## Prvi login

### Web bootstrap

Ako nema login-a, prvi admin se kreira iz web UI-ja.

### CLI bootstrap

```sql
create login admin with password 'Secret123'
alter login admin enable api
alter login admin enable tcp
grant owner on database master to admin
```

`owner` na `master` daje server-admin nivo za remote `CREATE DATABASE` i web admin rute.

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

## Agent API (faza C)

Language-agnostic HTTP API za agente koji koriste BrainDB kao long-term memory.

| Method | Path | Svrha |
|--------|------|-------|
| `POST` | `/api/agent/session` | kreira session |
| `POST` | `/api/agent/query` | recall / explore (emotional filter + working memory) |
| `POST` | `/api/agent/experience` | store lived experience |

Neaktivne sesije se brišu posle **30 min**. Pun opis: [`docs/agent_api.md`](docs/agent_api.md).

## Distributed sloj (faza D)

Sedi iznad lokalnog WAL/snapshot-a; lokalna durability ostaje ista.

| Modul | Uloga |
|-------|-------|
| `distributed/raft.rs` | leader election, AppendEntries, quorum commit |
| `distributed/snapshot_transfer.rs` | InstallSnapshot chunk streaming |
| `distributed/read_replica.rs` | QueryRouter — writes→leader, reads→followers |
| `distributed/shard.rs` | hash sharding `hash(pk) % N` (single-shard SQL MVP) |
| `distributed/health.rs` | heartbeats + `GET /api/health` |

Detalji: [`docs/distributed.md`](docs/distributed.md).

## Query planner (faza B)

```sql
EXPLAIN SELECT * FROM users.accounts WHERE id = 1
```

Ili HTTP:

```http
POST /api/explain
```

Planner bira `ScanStrategy` (PK lookup vs full scan), join strategiju (hash join za veće tabele) i radi predicate push-down za nested vector/graph putanje. Web Studio prikazuje plan vizuelno.

## Indeksi i storage (faza 2)

- **tabele:** `pk_index` → O(1) `SELECT` po primary key
- **graph:** adjacency index za traversal
- **vector:** HNSW index za similarity search
- **snapshot:** binary + zstd kompresija u `.mdb` (legacy `.mdf` i dalje podržan za load)

## TCP application pristup

Tipično `127.0.0.1:14330`, JSON po liniji.

```json
{"action":"login","username":"admin","password":"Secret123"}
{"action":"list_databases"}
{"action":"use_database","database":"master"}
{"action":"execute","sql":"select * from users.accounts"}
{"action":"save","database":"master"}
```

## Osnovne SQL-like komande

### Baze

```sql
create database demo
create database demo at 'C:/data/demo.mdf'
drop database demo
use database demo
```

### Login i grantovi

```sql
create login nikola with password 'Secret123'
alter login nikola enable api
alter login nikola enable tcp
grant read on database master to nikola
grant write on database master to nikola
grant owner on database master to nikola
```

### Tabele + noviji SQL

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

Podržane SELECT funkcije (između ostalog): `YEAR`, `MONTH`, `DAY`, `HOUR`, `MINUTE`, `SECOND`, `NOW`, `LEN`/`LENGTH`, `UPPER`, `LOWER`, aritmetika `+ - * /`, `CAST(... AS ...)`.

### Graph

```sql
create graph edge social.relationships
insert into graph social.relationships (users.accounts, 1, 'knows', users.accounts, 2)
select * from graph social.relationships
```

- podržane su graph edge kolekcije; "node"-ovi su redovi tabela koje edge-ovi referenciraju
- broj node-ova u explorer-u / `sys.graphs` = unique `from`/`to` endpoint-i

### Vector

```sql
create vector embeddings.user_vectors
insert into vector embeddings.user_vectors (users.accounts, 1, [0.1, 0.2, 0.3])
select * from vector embeddings.user_vectors
find vector embeddings.user_vectors similar to 'C:/images/target.jpg'
```

Dimenzija kolekcije dolazi iz database vectorization konfiguracije; ručni insert mora da je poklapa.

### Procedure

```sql
create procedure utils.seed_user (id int, name nvarchar(50)) as begin
insert into users.accounts values (id, name)
end

call utils.seed_user (1, 'John')
```

### Sistemski katalog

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
- `Object Explorer > Endpoints > <baza> > <endpoint>`
- desni klik: Add user, Properties, Drop, Select Top 100, Edit Top 50
- query editor: `Convert to Endpoint`, `EXPLAIN` vizualizacija, `Save Query` (`.bql`, ili `Ctrl+S`)
- `Help` → BrainDB Help + API Docs; `Terminal` → multi-runtime terminal

### Generated user endpoint-i

- registracija iz query editora (`Convert to Endpoint`)
- v1: read-only `SELECT` / catalog query
- JWT Bearer auth; odvojen listener
- `?format=json|xml|protobuf` ili `Accept` header

```http
GET /endpoints/account-by-id?id=1&format=json
Authorization: Bearer <token>
```

### Web terminal runtimes

- `BrainDB` — SQL / `.bql` (`run 'C:\path\to\script.bql'`)
- `Python` / `PowerShell` — jedna stateless komanda po request-u (zahtevaju checkbox na login-u)

## Persistence

- `brain_config.json` — registry + server/auth
- `.mdf` — legacy JSON snapshot
- `.mdb` — binary + zstd compressed snapshot
- `.wal` — write-ahead log

`loadToStorage` i graceful shutdown čuvaju stanje na disk.

## Testovi i bench

Integration testovi koriste izolovane konfiguracije i ne prepisuju lokalni `brain_config.json`.

```bash
# SQL / execution
cargo test --test sql_features
cargo test --test parser_execution
cargo test --test faza_b_planner
cargo test --test faza_b_scan_strategy
cargo test --test faza_b_hash_join
cargo test --test faza_b_pushdown

# indeksi / snapshot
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

E2E smoke: `.\full_test.ps1` (opciono `-Username`, `-Password`, `-SaveToStorage`).

## Struktura repoa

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
.docs/             arhitektura, roadmap, memory spec
tests/             integration testovi po fazama
scripts/           npr. setup_agibrain.bql
benches/           startup, wal_replay
```

## GitHub priprema

Commit-uj: `src/`, `web/`, `tests/`, `docs/`, `.docs/`, `.cursor/rules/`, `README.md`, `README_EN.md`, `scripts/`, `benches/`, `brain_config.example.json`.

Ne commit-uj: lokalni `brain_config.json`, `.mdf` / `.mdb` / `.wal`, `target/`, `certs/`, privatne ključeve.

## Dodatna dokumentacija

- [`docs/agent_api.md`](docs/agent_api.md) — Agent API
- [`docs/distributed.md`](docs/distributed.md) — distributed sloj
- [`.docs/overview.md`](.docs/overview.md)
- [`.docs/architecture.md`](.docs/architecture.md)
- [`.docs/commands-and-syntax.md`](.docs/commands-and-syntax.md)
- [`.docs/persistence-and-runtime-files.md`](.docs/persistence-and-runtime-files.md)
- [`.docs/brain-memory-roadmap.md`](.docs/brain-memory-roadmap.md)
- [`.docs/brain-execution-plan-v1-v5.md`](.docs/brain-execution-plan-v1-v5.md)
- [`.docs/memory-model-spec.md`](.docs/memory-model-spec.md)
- [`.docs/development-workflow.md`](.docs/development-workflow.md)
- [`.docs/help.md`](.docs/help.md)
