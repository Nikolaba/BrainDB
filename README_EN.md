# BrainDB_NEW

Serbian version: `README.md`

BrainDB_NEW is a local Rust database engine with a CLI mode, web UI + JSON API access, a separate TCP application listener, a separate listener for generated user endpoints, a per-database auth/grant model, and optional TLS for both the web and generated-endpoint listeners.

## Main features

- SQL-like parser and execution layer
- tables, graph edge collections, and vector collections
- procedures and functions
- snapshot + WAL persistence
- JWT auth for the HTTP API
- TCP login/session access for applications
- web admin UX under `Object Explorer > Security > Users`
- generated read-only endpoints with `JSON` / `XML` / `Protobuf` output

## Technologies

- Rust 2021
- `actix-web`, `actix-files`, `actix-cors`
- `tokio`
- `rustls`
- `serde`, `serde_json`, `regex`
- plain `HTML/CSS/JS` frontend with no build step

## Quick start

### 1. CLI mode

```bash
cargo run
```

Starts the local CLI shell.

### 2. Web mode

```bash
cargo run -- --web
```

Starts:
- the web listener defined in `brain_config.json`
- the optional TCP application listener if enabled
- the optional generated-endpoint listener if enabled

## Configuration

The main runtime config is `brain_config.json`.

For a clean setup, use `brain_config.example.json` as a starting point and create your local `brain_config.json`.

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
- `14330` is a safer local TCP port because `1433` is often already used by SQL Server.
- when `https_enabled = false`, the web UI and API run over plain HTTP on the same host/port.
- when `https_enabled = true`, `full_test.ps1` and clients should use an HTTPS URL.
- generated endpoints use a separate listener/port under the `generated_user_endpoints` block.

## Local HTTPS/TLS

The server expects PEM files:
- `certs/localhost.crt`
- `certs/localhost.key`

If `https_enabled = true`, the web UI and API are served over:
- `https://127.0.0.1:8080`
- or `https://localhost:8080`

If `https_enabled = false`, the server uses HTTP fallback on the same host/port.

## First login

There are two ways to create the first admin:

### Web bootstrap

If no logins exist yet, the first admin account can be created from the web UI.

### CLI bootstrap

```sql
create login admin with password 'Secret123'
alter login admin enable api
alter login admin enable tcp
grant owner on database master to admin
```

`owner` on the `master` database effectively acts as the server-admin role for remote `CREATE DATABASE` and the web admin routes.

## HTTP login

```http
POST /api/auth/login
Content-Type: application/json

{"username":"admin","password":"Secret123"}
```

The response returns a JWT token, which is then used as:

```http
Authorization: Bearer <token>
```

## Swagger / API docs

Swagger UI is available at:

```text
/api/docs/
```

The OpenAPI JSON document is available at:

```text
/api/openapi.json
```

## TCP application access

The TCP listener typically runs on:

```text
127.0.0.1:14330
```

The protocol is JSON per line.

### Login example

```json
{"action":"login","username":"admin","password":"Secret123"}
```

### List databases

```json
{"action":"list_databases"}
```

### Change the session database

```json
{"action":"use_database","database":"master"}
```

### Execute SQL

```json
{"action":"execute","sql":"select * from users.accounts"}
```

### Save

```json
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
alter login nikola disable api
alter login nikola enable tcp
alter login nikola disable tcp
grant read on database master to nikola
grant write on database master to nikola
grant owner on database master to nikola
```

### Tables

```sql
create table users.accounts (id int, name nvarchar(50), age int)
insert into users.accounts values (1, 'John', 25)
select * from users.accounts
delete from users.accounts where id = 1
truncate table users.accounts
drop table users.accounts
```

### Graphs

```sql
create graph edge social.relationships
insert into graph social.relationships (users.accounts, 1, 'knows', users.accounts, 2)
select * from graph social.relationships
```

Important:
- BrainDB currently supports graph edge collections.
- "Nodes" are table rows referenced by graph edges.
- the node count shown in the explorer and `sys.graphs` is derived from the number of unique `from` / `to` endpoints across the graph's edges.

### Vectors

```sql
create vector embeddings.user_vectors
insert into vector embeddings.user_vectors (users.accounts, 1, [0.1, 0.2, 0.3])
select * from vector embeddings.user_vectors
find vector embeddings.user_vectors similar to 'C:/images/target.jpg'
```

Note: the vector collection dimension comes from the database vectorization configuration. Manual vector inserts must match that collection dimension.

### Procedures and functions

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

User management in the web UI now follows an SSMS-style explorer flow:

- `Object Explorer > Security > Users`
- `Object Explorer > Security > Settings` for generated-endpoint listener host/port/TLS settings
- `Object Explorer > Endpoints > <database> > <endpoint>` for listing, editing, deleting, and copying endpoint URLs
- right-click `Users` to `Add new user`
- click or right-click a user to edit password, API/TCP/Python/PowerShell/endpoint-authoring access, and database grants
- right-click a database for `Properties` and `Drop`
- right-click a table for `Properties`, `Select Top 100`, and `Edit Top 50`
- the query editor now has a `Convert to Endpoint` flow that detects `@param` placeholders and optional `DECLARE @x TYPE` lines

## Generated user endpoints

- endpoints are registered from the query editor through `Convert to Endpoint`
- v1 supports read-only `SELECT` and system catalog query variants only
- endpoint calls use the same JWT Bearer auth model as the main API
- the listener is transport-separated from the admin/web listener and only exposes the generated endpoint surface
- the output format can be `JSON` (default), `XML`, or `Protobuf`
- the format can be selected through `?format=json|xml|protobuf`, and `Accept` is also supported

Example query template:

```sql
declare @id int
select * from users.accounts where id = @id
```

Example public call after endpoint creation:

```http
GET /endpoints/account-by-id?id=1&format=json
Authorization: Bearer <token>
```

Roadmap note:
- `INSERT` / write endpoints are not part of v1
- procedures/functions are not part of v1, but are planned for the next phase
- full `DECLARE @var` parser support is not part of v1; the current flow uses metadata-driven parameters
- the `Help` button is now a dropdown that opens `BrainDB Help` and `API Docs` in a new browser tab
- the `Terminal` button in the header opens the multi-runtime web terminal in a new browser tab

The UI supports:
- first-admin bootstrap
- existing login review
- enabling/disabling `API`, `TCP`, `Python`, and `PowerShell`
- assigning `read` / `write` / `owner` roles per database

Inside the web terminal, you can choose a runtime:

- `BrainDB` for database commands and `.bql` scripts
- `Python` for one stateless Python command per request
- `PowerShell` for one stateless PowerShell command per request

`Python` and `PowerShell` require the matching login checkbox to be enabled for that user.

Inside the `BrainDB` runtime, you can also run:

```text
run 'C:\path\to\script.bql'
```

## Smoke test script

The repo includes `full_test.ps1` for end-to-end API smoke testing.

Example:

```powershell
.\full_test.ps1
```

Or with parameters:

```powershell
.\full_test.ps1 -Username admin -Password Secret123 -SaveToStorage
```

The script now:
- auto-detects `http` or `https` from `brain_config.json` when `-BaseUrl` is not provided
- validates that the login has server-admin access before `CREATE DATABASE`
- creates a database, tables, a graph edge collection, and a vector collection
- reads the vector collection dimension and generates compatible test vectors automatically
- runs system catalog checks and optional `loadToStorage`

## `.bql` query files

The web query editor can now save the current query as a `.bql` file (`Brain Query Language`):

- click `Save Query`
- or press `Ctrl+S` while the editor is focused

## Persistence

BrainDB uses:
- `brain_config.json` for the database registry and server/auth config
- `.mdf` snapshot files
- `.wal` write-ahead log files

`loadToStorage` and graceful shutdown persist state to disk.

## Tests

Integration tests use isolated configurations and should not overwrite your local `brain_config.json`.

## Repository structure

- `src/` backend code
- `web/` frontend
- `.docs/` detailed project documentation
- `.cursor/rules/` project AI rules
- `tests/` integration tests

## GitHub preparation

Recommended for the repository:
- commit `src/`, `web/`, `tests/`, `.docs/`, `.cursor/rules/`, `README.md`, `README_EN.md`
- do not commit local `brain_config.json`
- do not commit `.mdf`, `.wal`, `target/`, `certs/`, local images, or private keys

See `.gitignore` for the exact list.

## Additional documentation

More detailed documentation lives in `.docs/`:
- `.docs/overview.md`
- `.docs/architecture.md`
- `.docs/commands-and-syntax.md`
- `.docs/persistence-and-runtime-files.md`
- `.docs/development-workflow.md`
- `.docs/help.md`
