# Evidence pack: petlistadoptions-py → Rust

Port branch `port/petlistadoptions-py` at `15a237b2` (base `07d01583`), generated 2026-12-20T14:21:16Z. Every number below is read from this branch's `.foundry/` records or measured for this pack.

## Summary

- **Oracle:** 17/17 contract tests pass against the port, fault suite 4/4 (2 skipped). 0 oracle tests weakened (manifest verified, no oracle file changed since the freeze commit `07d01583`).
- **Shadow:** latest run 208/208 requests match, 0 open mismatches, over 6 runs. The first run, with no rules, had 186/186 differing; 7 documented rules and 1 port fix recorded in the ledger closed the gap.
- **`unsafe`:** 0 blocks.
- **Reviews:** 13 findings; 3 open, all nit; 2 settled by Chris's decisions.
- **Before → after** (same session, concurrency 4, as callers see it): p50 481.7 ms → 332.1 ms, p99 537.6 ms → 380.3 ms, requests served 2,469 → 3,575, memory 81.6 MB → 11.9 MB, CPU 207m → 34m.
- **Spend:** $9.67 in worker API calls over 7 port runs (30 tasks). No estimate exists yet (see Spend).

## What changed

- New service `src/applications/microservices/petlistadoptions-rs` (2,153 non-blank lines of Rust), replacing 308 non-blank lines of Python (excluding the workshop scripts it also ships). 26 files changed, 7560 insertions(+).
- 49 commits on the branch: worker tasks, reviews, decisions, shadow runs, and the evidence, each with its own message.
- `.foundry/local/compose.yaml` gains a `petlistadoptions-rs` service beside the original (local only; `service.name=petlistadoptions-api-rs` so the collector separates them).

## Oracle

| Suite | Tests | Pass | Fail | Skipped |
|---|---|---|---|---|
| contract | 17 | 17 | 0 | 0 |
| faults | 6 | 4 | 0 | 2 |
| port unit tests (cargo, run `20261219T220426Z-deb2e0`) | 27 | 27 | 0 | 0 |

Manifest `f9aef855576e…` covers 11 files: all match. Oracle files changed since freeze: 0.

## Shadow

Latest run `20261219T222433Z-ff2691` against port `b600894e`: 208 requests; traffic {'recorded': 20, 'generated': 106}; phases {'steady': 126, 'concurrent': 56, 'petsearch-down': 6, 'petsearch-recovered': 7, 'postgres-down': 6, 'postgres-recovered': 7}. Recorded traffic: {'petsite-local': 20}. Mismatch ledger: {'normalized': 64}.

| Rule | Requests affected (latest run) | Reason |
|---|---|---|
| `server-banner` | 208 | uvicorn adds `server: uvicorn`; the port sends no banner. No caller reads it (petsite and the agents only parse the JSON body), and omitting a framework banner is the safer default. |
| `date-header` | 208 | The HTTP Date header comes from each server's clock at response time; the two responses can straddle a second boundary. |
| `metrics-own-families` | 10 | Runtime families differ by language (python_gc_*, python_info, process_* vs the Rust process collector). The oracle README already excludes them; only the service's own petlistadoptions_* families are compared. |
| `metrics-values` | 10 | Counter and histogram values depend on how much traffic each process has seen since it started (the original also takes container health checks), so names and label sets are compared, not values. The oracle checks the counting behavior itself. |
| `metrics-order` | 10 | Exposition order of series within the text format carries no meaning. |
| `error-detail-text` | 3 | On a dependency failure both return 500 {detail: <string>}; the text is the database driver's message (psycopg2 vs tokio-postgres). The approved oracle requires only that detail is a string (oracle README, faults). 404 and 405 details are still compared exactly. |
| `docs-endpoints-dropped` | 3 | Decided by Chris (chrisking/claudefoundry#33, /approve 2): the port drops FastAPI's default /docs, /redoc and /openapi.json. No caller uses them, and they expose the API's shape. The port must answer them like any unknown path: 404 {"detail":"Not Found"}. |

## `unsafe`

0 `unsafe` blocks; nothing to justify.

## Reviewer findings

13 findings: {'fixed': 8, 'open': 3, 'wontfix': 2}.

Open concerns (none blocks the merge by the loop's rules; each needs a conscious yes):

- **r-0003** [nit] `src/applications/microservices/petlistadoptions-rs/src/service.rs`: Postgres is always plaintext (NoTls), while psycopg2 defaults to sslmode=prefer and encrypts when the server supports it. Credentials and results cross the network unencrypted, and the port cannot connect at all if rds.force_ssl=1. No TLS connector for tokio-postgres is in the allowed crates; needs a decision.
- **r-0004** [nit] `src/applications/microservices/petlistadoptions-rs/src/service.rs`: adoption_date is always converted to UTC and printed with +00:00, while the original prints it in the DB session's time zone, so output differs if the DB time zone is not UTC. The port also returns a 500 on a TIMESTAMP WITHOUT TIME ZONE column, which Python formats without an offset. Current seeders use TIMESTAMPTZ, so the oracle does not catch either case.
- **r-0007** [nit] `src/applications/microservices/petlistadoptions-rs/src/service.rs`: No deadline on waiting for one of the 10 DB connection slots (db_permits.acquire()) or on client.query (connect_timeout covers only the connect). After a DB failover leaves 10 connections half-open, they hang until TCP keepalive drops them (~2h by default), and every later /api/adoptionlist/ request queues behind them while /health/status still returns 200, so the orchestrator never restarts the task. The original also hangs, but because it blocks its event loop, its health check fails and the container gets replaced. Wrap the slot wait and the query in tokio::time::timeout, or set statement_timeout.

## Decisions by Chris

- r-0009 (#20): Option 1: the Rust port emits Application Signals data the way ADOT does for the original. With OTEL_AWS_APPLICATION_SIGNALS_ENABLED=true, export Latency (ms), Error and Fault as delta exponential histograms (scope AwsSpanMetricsProcessor) over OTLP http/protobuf to OTEL_AWS_APPLICATION_SIGNALS_EXPO…
- r-0012 (#25): Option 1: keep parity. The Rust image ships the original's dbload-simulation-scripts/ (copy them from ../petlistadoptions-py/dbload-simulation-scripts into the port directory so the build context has them, made executable, at the same path relative to the working directory as in the original image) …
- shadow rule `docs-endpoints-dropped` (#33): Decided by Chris (chrisking/claudefoundry#33, /approve 2): the port drops FastAPI's default /docs, /redoc and /openapi.json. No caller uses them, and they expose the API's shape. The port must answer them like any unknown path: 404 {"detail":"Not Found"}.

## Before and after

Same machine, same local stack (LocalStack, Postgres 16, petsearch-java), same load (`foundry baseline`: closed loop, GET /api/adoptionlist/, 30 s warm-up, 300 s at concurrency 4). Client latency is what the load generator measured and is the number to compare. Server-span latency comes from the collector's span-metrics histogram and needs two cautions: it is interpolated within buckets (…, 300, 500, 750 ms), so a value inside a wide bucket is approximate; and a service that handles one request at a time, as the original does, queues requests before its server span starts, so its span shows the work but not the wait.

| Metric | M2 baseline (original) | Control, same session (original) | Port (Rust) |
|---|---|---|---|
| Client p50 at c=4 (ms) | 481.6 | 481.7 | 332.1 (31% less) |
| Client p99 at c=4 (ms) | 665.6 | 537.6 | 380.3 (29% less) |
| Server span p50 (ms, bucketed) | 125.5 | 125.1 | 400.2 |
| Server span p99 (ms, bucketed) | 174.9 | 149.6 | 499.3 |
| Requests in 300 s | 2,463 | 2,469 | 3,575 (1.45x) |
| Error rate | 0.0000 | 0.0000 | 0.0000 |
| CPU avg (millicores) | 209 | 207 | 34 (84% less) |
| Memory max (MB) | 86.7 | 81.6 | 11.9 (85% less) |
| Image (MB) | 538.9 | 538.9 | 501.4 (7% less) |

Throughput sweep (req/s, 15 s per level; p99 ms in brackets):

| Concurrency | M2 baseline (original) | Control, same session (original) | Port (Rust) |
|---|---|---|---|
| 1 | 8.3 [136] | 8.5 [133] | 10.1 [110] |
| 2 | 8.3 [266] | 8.5 [254] | 11.6 [184] |
| 4 | 8.4 [541] | 8.7 [564] | 12.3 [356] |
| 8 | 8.6 [1,054] | 8.9 [1,026] | 11.7 [1,181] |
| 16 | n/a | 9.3 [2,042] | 12.6 [1,485] |
| 32 | n/a | 10.3 [4,260] | 12.9 [3,402] |

## Spend

Worker API spend for this port: **$9.67** across 7 runs and 30 tasks (12,829,651 input / 164,982 output tokens, from each headless run's report).

| Role (model) | USD |
|---|---|
| fixer (claude-sonnet-5-5) | 1.22 |
| implementer (claude-opus-5-5) | 2.23 |
| reviewer (claude-opus-5-5) | 6.22 |

**No estimate to compare against.** The step-6 ranking that produces cost estimates is M7 in the build plan (riskiest-first order put the loop before the survey). M7 must estimate this service as if it had not been ported, and compare with this figure.

Not included: the interactive orchestration session (logged by milestone in claudefoundry's docs/BUDGET.md).

## Caveats and known gaps

- **Local stack, not AWS.** Every measurement and shadow run used the local stack (LocalStack for SSM, Postgres 16 in a container, the sample's petsearch-java). Chris carved out real-AWS observation for later refinement on #30; ECS/EKS task sizing will shift absolute numbers.
- **Application Signals checked against a sink, not the CloudWatch agent.** The port's spans were compared with a recorded reference of what the original emits (attributes, resource attributes, span kinds) through an OTLP file sink. No real Application Signals console view exists yet.
- **Latency is dominated by petsearch.** Each /api/adoptionlist/ request makes a petsearch lookup per adoption row (25 in the seeded data), so the service's own time is a small share of what callers see. Both the original and the port make those lookups one after another (the port keeps the original's serial loop, `service.rs`), so the comparison is like for like, but most of each request's time is spent waiting on petsearch, not in the service.
- **Recorded traffic came from the local petsite.** The 20 recorded requests were captured from petsite-net running locally against the shadow proxy, not from production users.
- **Open nit r-0003: Postgres connections use NoTls.** This matches the original's local configuration, but a deployment that requires TLS to RDS needs `sslmode` support before this ships to AWS.
- **Metrics `le` label fix is text post-processing.** The port rewrites histogram bucket labels (`le="1"` to `le="1.0"`) on the text exposition to match the Python client. It is covered by the oracle and the shadow, but it also matches any other label whose name ends in `le` and has an integer value (for example `handle="5"`). No such label exists today; a proper fix is a custom bucket encoder.
- **Image size includes the workshop tools.** Per Chris's decision on #25, the image ships the dbload simulation scripts with psql, jq and the AWS CLI (about 501 MB). The service binary on its own fits in about 159 MB.
- **petsite `/health` returns 404.** This is an upstream quirk of the sample, not something the port changed; the recorder uses `/` for readiness.
- **No cost estimate to compare against yet.** Target ranking with estimates is M7; M7 must estimate this service blind and compare with the spend above.
- **The fault suite skips 2 tests by design.** faults.sh runs faults.test.ts once per fault (petsearch down, then Postgres down) and each run skips the test for the other fault, so 4 of 6 is every runnable fault test passing.
- **Where the throughput gain comes from.** The original serves one request at a time: about 8.3 to 10 req/s at every concurrency from 1 to 32, with latency growing in step with the queue. The port serves requests concurrently and reaches about 12 to 13 req/s, where petsearch (about 25 lookups per request) becomes the limit; past concurrency 8 the port's p99 rises because petsearch is saturated, not the port.

