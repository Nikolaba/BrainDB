# BrainDB Agent API

Language-agnostic HTTP API for cognitive agents that use BrainDB as long-term memory.

- **Base URL:** `http://127.0.0.1:8080` (default)
- **Content-Type:** `application/json`
- **OpenAPI UI:** `/api/docs/`

## Authentication

When logins are configured, every agent endpoint requires a Bearer JWT.

1. Login:

```bash
curl -s -X POST http://127.0.0.1:8080/api/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"nikola","password":"nikola"}'
```

Response:

```json
{ "token": "<jwt>" }
```

2. Send the token on subsequent calls:

```http
Authorization: Bearer <jwt>
```

If no logins exist yet, the API runs in open mode (no token required).

---

## Endpoints

| Method | Path | Purpose |
|--------|------|---------|
| `POST` | `/api/agent/session` | Create an agent session |
| `POST` | `/api/agent/query` | Recall / explore memories |
| `POST` | `/api/agent/experience` | Store a lived experience |

Inactive sessions are pruned after **30 minutes**.

---

## 1. Create session

`POST /api/agent/session`

### Response `200`

```json
{
  "session_id": "sess-0123456789abcdef0123456789abcdef"
}
```

### Example

```bash
curl -s -X POST http://127.0.0.1:8080/api/agent/session \
  -H "Authorization: Bearer $TOKEN"
```

Keep `session_id` and pass it as `context` / `session_id` on later calls.

---

## 2. Query memories

`POST /api/agent/query`

### Request schema

```json
{
  "intent": "Recall",
  "emotional_state": {
    "valence": 0.3,
    "arousal": 0.5,
    "dominance": 0.4,
    "relevance": 0.8
  },
  "attention_focus": ["users", "companies"],
  "context": "sess-...",
  "database": "testN",
  "payload": { "Sql": "SELECT * FROM demo.users" }
}
```

| Field | Type | Required | Notes |
|-------|------|----------|-------|
| `intent` | string enum | yes | `Explore` \| `Recall` \| `Consolidate` \| `Store` |
| `emotional_state` | object | yes | See EmotionalState |
| `attention_focus` | string[] | yes | Soft focus hints (may be empty) |
| `context` | string | yes | Session id from `/api/agent/session` |
| `database` | string | no | Defaults to session DB / server current DB |
| `payload` | object | yes | One of the payload variants below |

### EmotionalState

| Field | Range | Meaning |
|-------|-------|---------|
| `valence` | -1.0 … +1.0 | Negative ↔ positive |
| `arousal` | 0.0 … 1.0 | Calm ↔ excited |
| `dominance` | 0.0 … 1.0 | Submissive ↔ dominant |
| `relevance` | 0.0 … 1.0 | Irrelevant ↔ critical |

Rows that expose `valence` / `arousal` (and optionally `dominance` / `relevance`) columns are scored by emotional similarity to the session state. Results are sorted by `relevance_score` descending. Working memory keeps up to **7** top row ids.

### QueryPayload variants

Externally tagged enum (serde default):

**SQL**

```json
{ "Sql": "SELECT * FROM demo.users WHERE id = 5" }
```

**Vector search**

```json
{
  "VectorSearch": {
    "collection": "demo.embeddings",
    "query_vector": [0.1, 0.2, 0.3],
    "k": 5
  }
}
```

**Graph traverse**

```json
{
  "GraphTraverse": {
    "graph": "demo.links",
    "from_id": { "Int": 1 },
    "relationship": "works_at",
    "depth": 2
  }
}
```

Note: BrainDB `Value` ids are tagged JSON (`{"Int":1}`, `{"Varchar":"x"}`).

**Nested (vector → graph → soft relational filter)**

```json
{
  "Nested": {
    "vector_query": {
      "VectorSearch": {
        "collection": "demo.company_embeddings",
        "query_vector": [0.01, 0.02],
        "k": 3
      }
    },
    "graph_query": {
      "GraphTraverse": {
        "graph": "demo.links",
        "from_id": { "Int": 0 },
        "relationship": "works_at",
        "depth": 1
      }
    },
    "relational_filter": "age"
  }
}
```

For nested queries, `graph_query.from_id` is replaced by each vector hit’s `row_id` during execution.

### Response `200`

```json
{
  "memories": [
    {
      "source_table": "demo.users",
      "row_id": { "Int": 1 },
      "data": { "id": 1, "name": "Alice" },
      "emotional_tag": null,
      "relevance_score": 0.82,
      "vector_distance": null
    }
  ],
  "emotional_coloring": {
    "valence": 0.1,
    "arousal": 0.2,
    "dominance": 0.5,
    "relevance": 0.6
  },
  "confidence": 0.82,
  "suggested_actions": [
    "Store a consolidating experience if confidence is high"
  ]
}
```

### Errors

| Status | When |
|--------|------|
| `400` | Bad payload / SQL / missing DB |
| `401` | Missing/invalid token |
| `404` | Unknown `context` session |

### Example

```bash
curl -s -X POST http://127.0.0.1:8080/api/agent/query \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d "{
    \"intent\": \"Recall\",
    \"emotional_state\": {
      \"valence\": 0.3,
      \"arousal\": 0.5,
      \"dominance\": 0.4,
      \"relevance\": 0.8
    },
    \"attention_focus\": [\"users\"],
    \"context\": \"$SESSION_ID\",
    \"database\": \"testN\",
    \"payload\": { \"Sql\": \"SELECT * FROM demo.users\" }
  }"
```

---

## 3. Store experience

`POST /api/agent/experience`

Persists a lived event into:

| Store | Name | Created if missing |
|-------|------|--------------------|
| Table | `agent.experiences` | yes |
| Vector collection | `agent.experiences` | yes (when embedding provided) |
| Graph | `agent.memory_links` | yes |

Edges use relationship `related_to` from the new experience row to each related entity. Invalid foreign keys are skipped (soft-fail) and counted only when successful.

### Request schema

```json
{
  "session_id": "sess-...",
  "event_type": "perception",
  "content": { "saw": "auto", "location": "street" },
  "emotional_tag": {
    "valence": 0.5,
    "arousal": 0.7,
    "dominance": 0.3,
    "relevance": 0.9
  },
  "vector_embedding": [0.1, 0.2, 0.3, 0.4],
  "related_entities": [["demo.users", 1]],
  "database": "testN"
}
```

| Field | Type | Required | Notes |
|-------|------|----------|-------|
| `session_id` | string | yes | Existing session |
| `event_type` | string | yes | e.g. `perception`, `action`, `emotion`, `thought` |
| `content` | any JSON | yes | Arbitrary event payload |
| `emotional_tag` | EmotionalState | yes | Blended into session emotion |
| `vector_embedding` | number[] \| null | no | Dimension fixed after first insert |
| `related_entities` | `[table, id][]` | yes | `id` may be plain number/string |
| `database` | string | no | Target database |

### Response `200`

```json
{
  "id": { "Int": 1 },
  "table": "agent.experiences",
  "vector_stored": true,
  "edges_created": 1
}
```

### Example

```bash
curl -s -X POST http://127.0.0.1:8080/api/agent/experience \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d "{
    \"session_id\": \"$SESSION_ID\",
    \"event_type\": \"perception\",
    \"content\": {\"saw\": \"auto\", \"location\": \"street\"},
    \"emotional_tag\": {
      \"valence\": 0.5,
      \"arousal\": 0.7,
      \"dominance\": 0.3,
      \"relevance\": 0.9
    },
    \"vector_embedding\": [0.1, 0.2, 0.3, 0.4],
    \"related_entities\": [[\"demo.users\", 1]],
    \"database\": \"testN\"
  }"
```

Verify via ordinary SQL:

```bash
curl -s -X POST http://127.0.0.1:8080/api/query \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"sql":"SELECT * FROM agent.experiences","database":"testN"}'
```

---

## Minimal agent loop (any language)

1. `POST /api/auth/login` → token  
2. `POST /api/agent/session` → `session_id`  
3. Loop:
   - Sense / decide locally
   - `POST /api/agent/query` with current emotion + payload
   - Act
   - `POST /api/agent/experience` to remember
4. Reuse the same `session_id` until TTL expires (30 min idle)

---

## Design notes for implementers

- Agent API is a **boundary**: BrainDB stores and retrieves; the agent owns cognition (homeostasis, will, attention policy).
- Emotional filtering currently uses column tags and session blend; it does not invent emotions for untagged rows.
- Vector collections are append-oriented; first embedding dimension wins for `agent.experiences`.
- Graph FK checks require related entity rows to exist before an edge is created.
- Prefer `database` on each call when driving multiple DBs from one process.
