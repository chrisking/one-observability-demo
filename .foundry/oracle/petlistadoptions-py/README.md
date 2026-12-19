# Oracle: petlistadoptions-py

The behavioral contract any replacement for `src/applications/microservices/petlistadoptions-py`
must meet. It is black-box HTTP tests in TypeScript, so it is in a different language from the
Python service and from the Rust port. It runs on Node's built-in test runner with **no npm
dependencies**.

**Frozen once approved.** `MANIFEST.sha256` holds the hash of every file here.
`foundry/bin/gate` fails any branch where they differ, and any `port/` branch that touches
`.foundry/oracle/`. Changing the oracle needs a new `oracle/` branch and Chris's `/approve`.

## Run
Needs Node 24 or later and the local stack from `.foundry/local/` (deterministic seed data).
```sh
cd .foundry/oracle/petlistadoptions-py
ORACLE_BASE_URL=http://HOST:18080 npm test          # 17 contract tests
# Fault tests stop and restart dependencies (run from the repo root, through with-secrets):
foundry/bin/with-secrets .foundry/oracle/petlistadoptions-py/faults/faults.sh \
  .foundry/local/compose.yaml http://HOST:18080
```

## What the contract covers
| File | Behavior |
|---|---|
| `contract/health.test.ts` | `GET /health/status` returns 200 `{"status":"alive"}`, used by the load balancer's health check |
| `contract/adoptionlist.test.ts` | `GET /api/adoptionlist/`, which is what petsite reads: the exact recorded response for the seed data, plus independent checks that make the rules explicit. These cover 25 items, newest first, exactly 14 fields, field types, date format (`isoformat()` with `+00:00`), derived `name_length` and `email_lower`, UUID transaction ids, CDN pet URLs, query parameters ignored, and read-only stability |
| `contract/http.test.ts` | 404 `{"detail":"Not Found"}` for unknown paths; 405 with `Allow: GET` and `{"detail":"Method Not Allowed"}` for POST, PUT, PATCH, and DELETE; 307 redirects when the trailing slash is wrong |
| `contract/metrics.test.ts` | `/metrics` exposes `petlistadoptions_requests_total` (counter) and `petlistadoptions_requests_latency_seconds` (histogram), labelled `endpoint` and `error`, and counts each call |
| `faults/faults.test.ts` | With petsearch down: 200 `[]` (every failed lookup drops its adoption). With Postgres down: 500 `{"detail": <string>}`, counted as `error="true"`. Health stays 200 throughout |

`fixtures/adoptionlist.golden.json` was recorded from the original by `record.ts`, against
the seed in `.foundry/local/postgres/` and `src/cdk/scripts/seed.json`. The response is fully
determined: none of the top 26 rows tie on the sort keys. Fields are compared by value; the
order of keys within an object is not part of the contract.

## Deliberately not in the contract (for Chris to approve)
- **HEAD and OPTIONS.** FastAPI answers 405, while most servers answer HEAD with 200. Nothing calls them.
- **`/docs`, `/redoc`, `/openapi.json`.** FastAPI generates these; no caller uses them.
- **The text of 500 error details.** Only the shape `{"detail": string}` is fixed. The
  original puts raw exception text there, which a port can't and shouldn't reproduce.
- **Process and runtime metrics** (`python_*`, `process_*`), histogram bucket boundaries,
  and every metric value except "each call increments the counter".
- **Timing and concurrency.** These belong to the baseline and shadow steps, not the
  oracle. That includes the original's one-request-at-a-time behavior.
- **Calls to SSM and Secrets Manager.** These are configuration plumbing; a port may read
  its configuration differently, as long as the HTTP behavior is the same.

## How it was validated (2026-12-19)
- Against the original on the local stack: 17 of 17 contract tests and 4 of 4 fault checks pass.
- Against a mock that replays the original's responses: 17 of 17 pass with no mutation.
  Each of 10 single mutations fails at least one test: date `Z` suffix, reversed order,
  dropped field, integer sent as a string, 24 items, a null field, POST accepted, changed
  health body, changed 404 text, metrics not counted.
