# Oracle: petsearch-java

The behavioral contract any replacement for `src/applications/microservices/petsearch-java`
must meet. It is black-box HTTP tests in TypeScript, so it is in a different language from the
Java service and from the Rust port. It runs on Node's built-in test runner with **no npm
dependencies**.

**Frozen once approved.** `MANIFEST.sha256` holds the hash of every file here.
`foundry/bin/gate` fails any branch where they differ, and any `port/` branch that touches
`.foundry/oracle/`. Changing the oracle needs a new `oracle/` branch and Chris's `/approve`.

## Run
Needs Node 24 or later and the local stack from `.foundry/local/` (LocalStack seeded from
`src/cdk/scripts/seed.json`; petsearch published on 18082).
```sh
cd .foundry/oracle/petsearch-java
ORACLE_BASE_URL=http://HOST:18082 npm test          # 16 contract tests
# Fault tests stop and restart LocalStack (run from the repo root, through with-secrets):
foundry/bin/with-secrets .foundry/oracle/petsearch-java/faults/faults.sh \
  .foundry/local/compose.yaml http://HOST:18082
```

## What the contract covers
| File | Behavior |
|---|---|
| `contract/search.test.ts` | `GET /api/search`, which petsite, petlistadoptions (25 calls per request) and payforadoption read. Exact recorded responses for 8 queries, including order. Plus explicit rules: exactly 7 string fields; `peturl` is `<CDN>/<puppies\|kittens\|bunnies>/<image>.jpg`; filters are combined with AND; `pettype` and `petcolor` are lowercased and trimmed, `petid` is trimmed only; the `pet_type`, `pet_color` and `pet_id` aliases, with the plain name winning; blank and unknown parameters are ignored; no match is `200 []`; an unknown pet type is a 404 with `{timestamp, status, error, message, path}`, where `error` equals `message` and repeated values are joined with commas; bunny searches take at least 3 s and nothing else is delayed; and the service is read-only |
| `contract/health.test.ts` | `GET /health/status` returns 200 `text/plain` `Alive`, with or without a trailing slash |
| `contract/http.test.ts` | Spring Boot's default error body `{timestamp, status, error, path}` for unknown paths (404, case-sensitive) and wrong methods (405, `Allow: GET`). A trailing slash is accepted on `/api/search`. HEAD answers 200 with no body |
| `faults/faults.test.ts` | With LocalStack (DynamoDB and SSM) down: `/api/search` is a 500 with Spring's error body, and health stays 200 |

`fixtures/search.golden.json` was recorded from the original by `record.ts`. Each query was
sent twice and gave identical responses. Fields are compared by value; the order of keys within
an object is not part of the contract, but the order of pets is: it is the order of
DynamoDB's scan, and a port that runs the same scan returns the same order.

Timestamps: the original writes its own 404 with Java's `LocalDateTime` (no offset, up to 9
fraction digits) and Spring's errors with milliseconds and `+00:00`. Both are UTC in every
deployment. The contract fixes those two formats and checks that each is the current time.

## Judgment calls (for Chris to approve)
- **The 3-second bunny delay is in the contract.** It is deliberate: the workshop uses it to
  show a slow operation in traces (the CDK also defines `PetSearchApiSearchSLO`, latency up to 8,000 ms on `GET /api/search`). Dropping it would be
  a feature change, not a port.
- **Only the first page of the scan.** The original reads one DynamoDB scan page (up to
  1 MB) and never paginates. With the seed data (26 pets) that is everything. The contract
  doesn't test beyond one page, so a port that paginates would also pass. The reviewer will
  flag either choice.
- **The image URL comes from SSM `/petstore/imagescdnurl`**, refreshed every 300 s
  (`CONFIG_REFRESH_INTERVAL`). The contract fixes only the URL shape; how and when a port
  reads its configuration is not part of the HTTP behavior.

## Deliberately not in the contract
- **OPTIONS, and Content-Type on HEAD.** Spring answers OPTIONS with `Allow: GET,HEAD,OPTIONS`; nothing calls it.
- **Metrics and traces.** The service exports metrics through OpenTelemetry, not over HTTP
  (there is no `/metrics`). Telemetry parity is checked at port time against a recorded
  reference, as it was for petlistadoptions.
- **Timing and concurrency**, apart from the bunny delay. These belong to the baseline and shadow steps.
- **The text of 500 errors beyond Spring's shape**, and anything under `/error` or `/actuator`.
