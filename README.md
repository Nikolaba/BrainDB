# BrainDB_NEW

Engleska verzija: `README_EN.md`

BrainDB_NEW je lokalni Rust database engine sa CLI režimom rada, web UI + JSON API pristupom, zasebnim TCP application listener-om, zasebnim listener-om za generated user endpoint-e, auth/grant modelom po bazi i opcionalnim TLS-om za web i generated-endpoint listener-e.

## Glavne mogućnosti

- SQL-like parser i execution layer
- tabele, graph edge kolekcije i vector kolekcije
- procedure i funkcije
- snapshot + WAL persistence
- JWT auth za HTTP API
- TCP login/session pristup za aplikacije
- web admin UX iz `Object Explorer > Security > Users`
- generated read-only endpoint-i sa `JSON` / `XML` / `Protobuf` izlazom

## Tehnologije

- Rust 2021
- `actix-web`, `actix-files`, `actix-cors`
- `tokio`
- `rustls`
- `serde`, `serde_json`, `regex`
- plain `HTML/CSS/JS` frontend bez build step-a

## Brzi start

### 1. CLI mode

```bash
cargo run
```

Pokreće lokalni CLI shell.

### 2. Web mode

```bash
cargo run -- --web
```

Pokreće:
- web listener definisan u `brain_config.json`
- opcioni TCP application listener ako je uključen
- opcioni generated-endpoint listener ako je uključen

## Konfiguracija

Glavni runtime config je `brain_config.json`.

Za čist setup koristi `brain_config.example.json` kao polaznu osnovu i napravi lokalni `brain_config.json`.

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

Napomena:
- `14330` je praktičniji lokalni TCP port jer je `1433` često zauzet od SQL Server-a.
- kada je `https_enabled = false`, web/UI/API rade preko običnog HTTP-a na istom host/port-u.
- kada je `https_enabled = true`, `full_test.ps1` i klijenti treba da koriste HTTPS URL.
- generated endpoint-i koriste poseban listener/port i zaseban `generated_user_endpoints` blok.

## Lokalni HTTPS/TLS

Server očekuje PEM fajlove:
- `certs/localhost.crt`
- `certs/localhost.key`

Ako je `https_enabled = true`, web/UI/API rade preko:
- `https://127.0.0.1:8080`
- ili `https://localhost:8080`

Ako je `https_enabled = false`, koristi se HTTP fallback na istom host/port-u.

## Prvi login

Postoje dva načina:

### Web bootstrap

Ako nema nijednog login-a, prvi admin nalog može da se kreira iz web UI-ja.

### CLI bootstrap

```sql
create login admin with password 'Secret123'
alter login admin enable api
alter login admin enable tcp
grant owner on database master to admin
```

`owner` nad bazom `master` praktično predstavlja server-admin nivo za remote `CREATE DATABASE` i web admin rute.

## HTTP login

```http
POST /api/auth/login
Content-Type: application/json

{"username":"admin","password":"Secret123"}
```

Odgovor vraća JWT token koji se koristi kao:

```http
Authorization: Bearer <token>
```

## Swagger / API docs

Swagger UI je dostupan na:

```text
/api/docs/
```

OpenAPI JSON dokument je dostupan na:

```text
/api/openapi.json
```

## TCP application pristup

TCP listener je tipično na:

```text
127.0.0.1:14330
```

Protokol je JSON po liniji.

### Login primer

```json
{"action":"login","username":"admin","password":"Secret123"}
```

### Lista baza

```json
{"action":"list_databases"}
```

### Promena baze u sesiji

```json
{"action":"use_database","database":"master"}
```

### SQL execution

```json
{"action":"execute","sql":"select * from users.accounts"}
```

### Save

```json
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
alter login nikola disable api
alter login nikola enable tcp
alter login nikola disable tcp
grant read on database master to nikola
grant write on database master to nikola
grant owner on database master to nikola
```

### Tabele

```sql
create table users.accounts (id int, name nvarchar(50), age int)
insert into users.accounts values (1, 'John', 25)
select * from users.accounts
delete from users.accounts where id = 1
truncate table users.accounts
drop table users.accounts
```

### Graph

```sql
create graph edge social.relationships
insert into graph social.relationships (users.accounts, 1, 'knows', users.accounts, 2)
select * from graph social.relationships
```

Bitno:
- BrainDB trenutno podržava graph edge kolekcije.
- "Node"-ovi su redovi iz tabela koje edge-ovi referenciraju.
- broj node-ova u explorer-u i `sys.graphs` računa se kao broj jedinstvenih `from` / `to` endpoint-a iz edge-ova.

### Vector

```sql
create vector embeddings.user_vectors
insert into vector embeddings.user_vectors (users.accounts, 1, [0.1, 0.2, 0.3])
select * from vector embeddings.user_vectors
find vector embeddings.user_vectors similar to 'C:/images/target.jpg'
```

Napomena: dimenzija vector kolekcije dolazi iz database vectorization konfiguracije. U ručnim insertima broj elemenata mora da odgovara dimenziji kolekcije.

### Procedure i funkcije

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

User management u web UI-ju je organizovan kao SSMS-style explorer tok:

- `Object Explorer > Security > Users`
- `Object Explorer > Security > Settings` za generated-endpoint listener host/port/TLS
- `Object Explorer > Endpoints > <baza> > <endpoint>` za pregled, edit, delete i `Copy URL`
- desni klik na `Users` za `Add new user`
- klik ili desni klik na korisnika za edit password/API/TCP/Python/PowerShell/endpoint-authoring/grant prava
- desni klik na bazu za `Properties` i `Drop`
- desni klik na tabelu za `Properties`, `Select Top 100` i `Edit Top 50`
- query editor ima `Convert to Endpoint` tok koji detektuje `@param` placeholder-e i `DECLARE @x TYPE` linije

## Generated user endpoint-i

- endpoint-i se registruju iz query editora preko `Convert to Endpoint`
- v1 podržava samo read-only `SELECT` i system catalog query varijante
- endpoint poziv koristi isti JWT Bearer auth model kao glavni API
- listener je odvojen od admin/web listener-a i izlaže samo generated endpoint surface
- output format može da bude `JSON` (default), `XML` ili `Protobuf`
- format se bira preko `?format=json|xml|protobuf`, a podržan je i `Accept` header

Primer query template-a:

```sql
declare @id int
select * from users.accounts where id = @id
```

Primer public poziva nakon kreiranja endpoint-a:

```http
GET /endpoints/account-by-id?id=1&format=json
Authorization: Bearer <token>
```

Napomena za roadmap:
- `INSERT` / write endpoint-i nisu deo v1
- procedure/funkcije nisu deo v1, ali su planirane za narednu fazu
- puni `DECLARE @var` parser support nije deo v1; trenutni flow koristi metadata-driven parametre
- `Help` dugme je dropdown koji otvara `BrainDB Help` i `API Docs` u novom tabu
- `Terminal` dugme u header-u otvara multi-runtime web terminal u novom tabu

UI podržava:
- bootstrap prvog admin korisnika
- pregled postojećih login-a
- uključivanje `API`, `TCP`, `Python` i `PowerShell` pristupa
- dodelu `read` / `write` / `owner` rola po bazi

U web terminal-u možeš da biraš runtime:

- `BrainDB` za database komande i `.bql` skripte
- `Python` za jednu stateless Python komandu po request-u
- `PowerShell` za jednu stateless PowerShell komandu po request-u

`Python` i `PowerShell` zahtevaju da odgovarajući checkbox bude uključen na korisniku.

U `BrainDB` runtime-u možeš da izvršavaš i:

```text
run 'C:\path\to\script.bql'
```

## Smoke test skripta

Repo sadrži `full_test.ps1` za end-to-end proveru API toka.

Primer:

```powershell
.\full_test.ps1
```

Ili sa parametrima:

```powershell
.\full_test.ps1 -Username admin -Password Secret123 -SaveToStorage
```

Skripta sada:
- automatski određuje `http` ili `https` iz `brain_config.json` ako `-BaseUrl` nije prosleđen
- proverava da login ima server-admin pristup pre `CREATE DATABASE`
- kreira bazu, tabele, graph edge kolekciju i vector kolekciju
- automatski čita vector dimenziju kolekcije i generiše kompatibilne test vektore
- radi sistemske katalog provere i opciono `loadToStorage`

## `.bql` query fajlovi

Web query editor sada može da sačuva trenutni upit kao `.bql` fajl (`Brain Query Language`):

- klik na `Save Query`
- ili `Ctrl+S` dok je fokus u editoru

## Persistence

BrainDB koristi:
- `brain_config.json` za registry i server/auth config
- `.mdf` snapshot fajlove
- `.wal` write-ahead log fajlove

`loadToStorage` i graceful shutdown čuvaju stanje na disk.

## Testovi

Integration testovi koriste izolovane konfiguracije i ne bi trebalo da prepisuju lokalni `brain_config.json`.

## Struktura repoa

- `src/` backend kod
- `web/` frontend
- `.docs/` detaljna projektna dokumentacija
- `.cursor/rules/` projektna AI pravila
- `tests/` integration testovi

## GitHub priprema

Za repo je preporuka:
- commit `src/`, `web/`, `tests/`, `.docs/`, `.cursor/rules/`, `README.md`, `README_EN.md`
- ne commit-ovati lokalni `brain_config.json`
- ne commit-ovati `.mdf`, `.wal`, `target/`, `certs/`, lokalne slike i privatne ključeve

Pogledaj `.gitignore` za konkretan spisak.

## Dodatna dokumentacija

Detaljnija dokumentacija je u `.docs/`:
- `.docs/overview.md`
- `.docs/architecture.md`
- `.docs/commands-and-syntax.md`
- `.docs/persistence-and-runtime-files.md`
- `.docs/development-workflow.md`
- `.docs/help.md`
