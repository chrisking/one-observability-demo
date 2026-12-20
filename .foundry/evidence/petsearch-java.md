# Evidence pack: petsearch-java → Rust

Port branch `port/petsearch-java` at `0c9a0c79` (base `d643bede`), generated 2026-12-20T20:49:55Z. Every number below is read from this branch's `.foundry/` records or measured for this pack.

## Summary

- **Oracle:** 16/16 contract tests pass against the port, fault suite 3/3. 0 oracle tests weakened (manifest verified, no oracle file changed since the freeze commit `09a022aa`).
- **Shadow:** latest run 291/291 requests match, 0 open mismatches, over 3 runs. The first run, with no rules, had 56/291 differing; 9 documented rules and 7 port fixes recorded in the ledger closed the gap.
- **`unsafe`:** 0 blocks.
- **Reviews:** 9 findings; 4 open, all nit; 2 settled by Chris's decisions.
- **Before → after** (same session, concurrency 4, as callers see it): p50 16.0 ms → 14.8 ms, p99 24.2 ms → 22.5 ms, requests served 73,095 → 78,578, memory 583.2 MB → 39.7 MB, CPU 307m → 130m.
- **Spend:** $7.71 in worker API calls over 4 port runs (18 tasks). Estimate $14.09.

## What changed

- New service `src/applications/microservices/petsearch-rs` (2,254 non-blank lines of Rust), replacing 1,541 non-blank lines of Java (not counting `test/`). 15 files changed, 5445 insertions(+).
- 29 commits on the branch: worker tasks, reviews, decisions, shadow runs, and the evidence, each with its own message.
- `.foundry/local/compose.yaml` gains a `petsearch-rs` service beside the original (local only; `service.name=petsearch-api-rs` so the collector separates them).

## Oracle

| Suite | Tests | Pass | Fail | Skipped |
|---|---|---|---|---|
| contract | 16 | 16 | 0 | 0 |
| faults | 3 | 3 | 0 | 0 |
| port unit tests (cargo, run `20261220T182914Z-b048db`) | 32 | 32 | 0 | 0 |

Manifest `a99bf6b0ee51…` covers 10 files: all match. Oracle files changed since freeze: 0.

## Shadow

Latest run `20261220T182629Z-592146` against port `7a2ab243`: 291 requests; traffic {'recorded': 0, 'generated': 163}; phases {'steady': 163, 'concurrent': 116, 'localstack-down': 6, 'localstack-recovered': 6}. Recorded traffic: none. Mismatch ledger: {'normalized': 25, 'fixed': 7}.

| Rule | Requests affected (latest run) | Reason |
|---|---|---|
| `date-header` | 288 | The HTTP Date header comes from each server's clock at response time; the two responses can straddle a second boundary. |
| `error-timestamp` | 81 | Error bodies carry the time of the response. The approved oracle checks each format (the service's own 404 with LocalDateTime, Spring's errors with milliseconds and +00:00) and that it is the current time; the value itself can never match. |
| `fragment-in-target-accepted` | 1 | Decided by Chris (#60, option 1): Tomcat answers 400 to a raw '#' in the request target; the port answers the request without the fragment, because the http crate drops it before any handler runs. HTTP clients never send a fragment (RFC 9110). The rest of A1 (#55) stays as implemented. The only such request in the traffic is /api/search?pettype=puppy#frag. |
| `malformed-encoded-slash-400` | 1 | Decided by Chris (chrisking/claudefoundry#55, A1): an encoded slash in the path is a 400, as Tomcat answers, with the port's JSON error shape. |
| `malformed-dot-segments-400` | 1 | Decided by Chris (chrisking/claudefoundry#55, A1): dot segments that climb above the root are a 400, as Tomcat answers, with the port's JSON error shape. |
| `tomcat-400-content-language` | 2 | Tomcat's HTML error page carries Content-Language: en. Under #55 A1 the port answers these with its JSON error instead, which has no language. |
| `xml-accept-not-ported` | 2 | Decided by Chris (#55, B2): with Accept: application/xml, Spring answers /api/search with 406 and labels /health/status as application/xml; the port answers JSON and text/plain. No caller sends this header (petsite and payforadoption-go send none, the agents and petlistadoptions send */*). |
| `vary-on-404` | 49 | Decided by Chris (chrisking/claudefoundry#55, C2): Spring's CORS handling adds Vary: Origin, Access-Control-Request-Method, Access-Control-Request-Headers to its 404s; the port does not. No cache sits between petsearch and its callers. |
| `options-accept-patch` | 2 | Decided by Chris (chrisking/claudefoundry#55, C2): Spring sends an empty Accept-Patch header on OPTIONS; the port does not. OPTIONS is outside the approved contract and nothing calls it. |

## `unsafe`

0 `unsafe` blocks; nothing to justify.

## Reviewer findings

9 findings: {'fixed': 5, 'open': 4}.

Open concerns (none blocks the merge by the loop's rules; each needs a conscious yes):

- **r-0004** [nit] `src/applications/microservices/petsearch-rs/src/aws.rs`: The access key used for aws.remote.resource.account.access_key is cached in a OnceCell on the first scan and never refreshed, including caching None if the first credentials lookup fails. With rotating credentials (e.g. an ECS task role), the span and metric attribute goes stale or stays missing until restart; the ADOT Java agent reads the key on every call.
- **r-0006** [nit] `src/applications/microservices/petsearch-rs/src/main.rs`: axum 0.7.9's serve builds the hyper Builder without a timer, so there is no header-read or idle timeout and no connection limit. Failure scenario: a client opens thousands of connections and sends partial headers (slowloris); each is held forever until the process hits its fd limit and stops accepting. Tomcat in the original closes such connections after its connectionTimeout and caps them at 8192. Mitigated in production by the ALB idle timeout; fix with a tower_http timeout layer, a hyper timer with header_read_timeout, or a connection limit.
- **r-0007** [nit] `src/applications/microservices/petsearch-rs/src/aws.rs`: DynamoDB retries differ from the original. The Rust SDK default is 3 attempts in total, but the original's v1 AmazonDynamoDBClientBuilder uses the DynamoDB default policy of 10 retries with backoff. Failure scenario: while the pets table is throttled (ProvisionedThroughputExceededException), the original keeps retrying and the search succeeds, but the port gives up after 2 retries and returns 500, which also counts as a Fault in Application Signals. Fix: give the DynamoDB client a RetryConfig::standard().with_max_attempts(11).
- **r-0009** [nit] `src/applications/microservices/petsearch-rs/README.md`: The README's 'Deliberate differences' says unrouted paths get the Application Signals operation 'METHOD /<first segment>', but http.rs:150 (route_pattern) uses 'METHOD /**', as Chris decided in r-0003. Failure scenario: an operator reading the README looks for per-path operations in Application Signals and finds only 'GET /**'. Update the README to match the code.

## Decisions by Chris

- r-0002 (#51): Option 1: keep the port's behavior. CONFIG_REFRESH_INTERVAL=-1 means fetch each SSM parameter once on first use and never refresh it. This is a deliberate difference from the original, whose -1 never fetches and returns 500 on every search (a latent bug; the CDK never sets -1). Keep the code as it i…
- r-0003 (#51): Option 1: for requests that match no route, use the fixed Application Signals operation name '<METHOD> /**' (for example 'GET /**'), as Spring reports under the ADOT Java agent. Never derive the operation name from the request path for unrouted requests. Use the same fixed name for the SERVER span's…
- shadow rule `malformed-encoded-slash-400` (#55): Decided by Chris (chrisking/claudefoundry#55, A1): an encoded slash in the path is a 400, as Tomcat answers, with the port's JSON error shape.
- shadow rule `malformed-dot-segments-400` (#55): Decided by Chris (chrisking/claudefoundry#55, A1): dot segments that climb above the root are a 400, as Tomcat answers, with the port's JSON error shape.
- shadow rule `vary-on-404` (#55): Decided by Chris (chrisking/claudefoundry#55, C2): Spring's CORS handling adds Vary: Origin, Access-Control-Request-Method, Access-Control-Request-Headers to its 404s; the port does not. No cache sits between petsearch and its callers.
- shadow rule `options-accept-patch` (#55): Decided by Chris (chrisking/claudefoundry#55, C2): Spring sends an empty Accept-Patch header on OPTIONS; the port does not. OPTIONS is outside the approved contract and nothing calls it.

## Before and after

Same machine, same local stack, same load (`foundry baseline`: closed loop, GET /api/search, 30 s warm-up, 300 s at concurrency 4). Client latency is what the load generator measured and is the number to compare. Server-span latency comes from the collector's span-metrics histogram and needs two cautions: it is interpolated within the histogram's buckets, so a value inside a wide bucket is approximate; and a service that queues requests before its server span starts (one that handles one request at a time, say) shows the work but not the wait.

| Metric | M2 baseline (original) | Control, same session (original) | Port (Rust) |
|---|---|---|---|
| Client p50 at c=4 (ms) | 16.4 | 16.0 | 14.8 (7% less) |
| Client p99 at c=4 (ms) | 24.7 | 24.2 | 22.5 (7% less) |
| Server span p50 (ms, bucketed) | 15.6 | 15.4 | 15.1 |
| Server span p99 (ms, bucketed) | 29.1 | 28.9 | 27.6 |
| Requests in 300 s | 71,293 | 73,095 | 78,578 (1.08x) |
| Error rate | 0.0000 | 0.0000 | 0.0000 |
| CPU avg (millicores) | 272 | 307 | 130 (58% less) |
| Memory max (MB) | 550.8 | 583.2 | 39.7 (93% less) |
| Image (MB) | 1,202.9 | 1,202.9 | 154.8 (87% less) |

Throughput sweep (req/s, 15 s per level; p99 ms in brackets):

| Concurrency | M2 baseline (original) | Control, same session (original) | Port (Rust) |
|---|---|---|---|
| 1 | 199.5 [7] | 204.9 [6] | 237.1 [6] |
| 2 | 223.6 [12] | 228.7 [12] | 252.6 [10] |
| 4 | 234.5 [25] | 246.7 [23] | 260.2 [22] |
| 8 | 245.7 [53] | 260.0 [50] | 272.3 [48] |
| 16 | 239.7 [108] | 253.2 [98] | 263.6 [97] |
| 32 | 234.3 [233] | 251.3 [222] | 264.7 [198] |

## Spend

Worker API spend for this port: **$7.71** across 4 runs and 18 tasks (9,752,923 input / 113,711 output tokens, from each headless run's report).

| Role (model) | USD |
|---|---|
| fixer (claude-sonnet-5-5) | 0.61 |
| implementer (claude-opus-5-5) | 2.42 |
| reviewer (claude-opus-5-5) | 4.68 |

Estimate $14.09 from `targets/ranking.json`; actual $7.71 (-6.38, 0.55x).

Not included: the interactive orchestration session (logged by milestone in claudefoundry's docs/BUDGET.md).

## Caveats and known gaps

- **Local stack, not AWS.** Every measurement and shadow run used the local stack: LocalStack for DynamoDB, SSM and S3, the original run unchanged with the ADOT Java agent as in ECS. ECS task sizing and real DynamoDB will shift absolute numbers.
- **LocalStack, not the service, sets latency and throughput here.** Each search scans the pets table in LocalStack. Under the c=4 load, LocalStack used about 1.3 cores while the port used 0.08 (docker stats, sampled mid-load), and both versions top out near 250-265 req/s at every concurrency. So the client latency rows mostly measure LocalStack and understate what the port changes; the service's own CPU (58% less) and memory (93% less) are the meaningful before-and-after numbers. Real DynamoDB is faster and scales, so a production comparison needs the real-AWS pass at M8.
- **Shadow traffic is generated only.** No caller recording exists for petsearch (petsite was recorded only for petlistadoptions). Traffic came from the approved oracle's paths, its golden queries and aliases, and generated variants, plus LocalStack down and recovered.
- **Accepted differences.** Chris accepted two on issues, each a shadow `accept` rule listed above: the raw '#' in a request target that axum's URI parser drops (#60), and XML responses on `Accept: application/xml`, which no caller asks for (#55).
- **Open nit r-0009 is a README sentence, not behavior.** The port's README still says unrouted paths get the operation `METHOD /<first segment>`; the code uses `METHOD /**`, as Chris decided on #51 (r-0003), and the Application Signals check confirms the code.
- **Open nits before a real-AWS deployment.** r-0004 (the access key for a span attribute is cached once), r-0006 (no header-read or idle timeout in axum 0.7's server), r-0007 (the Rust SDK retries 3 times in total; the original's v1 client retries 10).
- **Application Signals checked against a sink, not the CloudWatch agent.** The port image is checked against the 12 series and resource attributes recorded from the original under ADOT; no real Application Signals console view exists yet.

