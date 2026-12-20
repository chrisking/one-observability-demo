# Evidence pack: petstatusupdater-node → Rust

Port branch `port/petstatusupdater-node` at `9a056803` (base `b7c52ba5`), generated 2026-12-20T21:06:54Z. Every number below is read from this branch's `.foundry/` records or measured for this pack.

## Summary

- **Oracle:** 28/28 contract tests pass against the port, fault suite 2/2 (2 skipped). 0 oracle tests weakened (manifest verified, no oracle file changed since the freeze commit `d643bede`).
- **Shadow:** latest run 642/642 comparisons match, 0 open mismatches, over 3 runs. The first run, already under the 2 documented rules, matched in full; 0 port fixes recorded in the ledger.
- **`unsafe`:** 0 blocks.
- **Reviews:** 6 findings; 3 open, all nit; 1 settled by Chris's decisions.
- **Before → after** (same session, one instance under the emulator): cold start (first call) 121.8 ms → 13.8 ms, warm duration p50 4.2 ms → 3.5 ms, peak memory 76.0 MB → 12.8 MB, list price per million calls $0.210 → $0.209.
- **Spend:** $4.32 in worker API calls over 3 port runs (10 tasks). Estimate $2.24.

## What changed

- New service `src/applications/lambda/petstatusupdater-rs` (781 non-blank lines of Rust), replacing 100 non-blank lines of JavaScript. 8 files changed, 3448 insertions(+).
- 19 commits on the branch: worker tasks, reviews, decisions, shadow runs, and the evidence, each with its own message.
- `.foundry/local/compose.yaml` gains a `petstatusupdater-rs` service beside the original (local only).

## Oracle

| Suite | Tests | Pass | Fail | Skipped |
|---|---|---|---|---|
| contract | 28 | 28 | 0 | 0 |
| faults | 4 | 2 | 0 | 2 |
| port unit tests (cargo, run `20261220T205844Z-c42e7c`) | 14 | 14 | 0 | 0 |

Manifest `22e829167b5c…` covers 7 files: all match. Oracle files changed since freeze: 0.

## Shadow

Latest run `20261220T210437Z-95160f` against port `464d853c`: 642 comparisons; traffic {'recorded': 0, 'generated': 312}; phases {'steady': 312, 'localstack-down': 6, 'localstack-recovered': 6}. Recorded traffic: none. Mismatch ledger: {}.

| Rule | Requests affected (latest run) | Reason |
|---|---|---|
| `function-error-type` | 62 | A failed invocation reports an error type named after the runtime's internals (Node's SyntaxError or the SDK's ValidationException vs Rust type names). The approved oracle checks errors by outcome, not text (oracle README), and API Gateway turns every function error into 502 {"message": "Internal server error"}, so no caller sees it. That it failed is still compared (status function-error), and so is the table. |
| `function-error-message` | 62 | Same as function-error-type: the message text comes from the JSON parser or the SDK of each language, the oracle does not fix it, and API Gateway replaces it with 502 Internal server error. |

## `unsafe`

0 `unsafe` blocks; nothing to justify.

## Reviewer findings

6 findings: {'fixed': 3, 'open': 3}.

Open concerns (none blocks the merge by the loop's rules; each needs a conscious yes):

- **r-0002** [nit] `src/applications/lambda/petstatusupdater-rs/src/request.rs`: serde_json rejects JSON that Node's JSON.parse accepts, so some bodies the original processes fail the port's invocation. Checked with serde_json from the seed lock and with Node: (1) number overflow, e.g. {"pettype":"a","petid":"b","petavailability":1e400} gives serde 'number out of range' while JSON.parse gives Infinity and the original writes "yes"; (2) a lone surrogate in an ignored field, e.g. "userid":"\ud83d", gives serde 'unexpected end of hex escape' while JSON.parse accepts it and the original writes; (3) nesting deeper than 128 levels in petavailability or another ignored field gives serde 'recursion limit exceeded' while JSON.parse accepts it and the original writes. The port answers 502 and writes nothing, so the item stays unchanged. payforadoption-go (Go encoding/json) cannot produce any of these, so today's traffic is unaffected. A fix: parse with serde_json::Deserializer and disable_recursion_limit (serde_json feature unbounded_depth, if present in the seed), or treat values of fields other than pettype and petid as opaque (e.g. IgnoredAny or RawValue for unknown fields) so only the key fields are validated.
- **r-0003** [nit] `src/applications/lambda/petstatusupdater-rs/src/main.rs`: The handler takes LambdaEvent<ApiGatewayProxyRequest>, and in aws_lambda_events 1.2.2 that type requires httpMethod and requestContext (which itself requires httpMethod). The original only reads event.body. Checked with the seed crate: {"body":"{\"pettype\":\"puppy\",\"petid\":\"001\"}"} fails with 'missing field `httpMethod`', and adding "requestContext":{} fails the same way. Failure scenario: a direct invoke (console test event or `aws lambda invoke --payload '{"body":...}'`) adopts the pet in the original, but in the port the runtime rejects the event before the handler runs. The invocation fails, nothing is written, and no SERVER span is created (relevant once r-0001 lands). Production API Gateway proxy traffic always carries these fields, so it is unaffected. Fix: decode the event into a minimal struct with only `body: Option<String>` (serde default), or into serde_json::Value, and read body from it.
- **r-0005** [nit] `src/applications/lambda/petstatusupdater-rs/src/request.rs`: to_attribute marshals every JSON number as N, but lib-dynamodb's default marshaller (allowImpreciseNumbers unset) throws locally for numbers beyond Number.MAX_SAFE_INTEGER / MIN_SAFE_INTEGER. Failure scenario: body {"pettype":"puppy","petid":12345678901234567890}. The original throws 'Number ... is greater than Number.MAX_SAFE_INTEGER. Use BigInt.' before any request, so there is only an ERROR SERVER span and no CLIENT span. The port sends UpdateItem with N "12345678901234567890", gets 400 ValidationException, and emits an ERROR DynamoDB.UpdateItem CLIENT span with http.status_code=400. Both fail and write nothing, so only telemetry and the error type differ. Fix: when a key value is a number outside +/-(2^53-1) (after JS-style parsing), fail locally like the marshaller does. The lib-dynamodb behaviour comes from its source; it is not installed here, so I could not run it.

## Decisions by Chris

- r-0001 (#61): Option 1 (Chris, #61): send the spans the ADOT Node layer sends. One UDP datagram per invocation to AWS_XRAY_DAEMON_ADDRESS in the layer's format ({"format":"json","version":1}, newline, T1S or T1U, base64 protobuf OTLP ExportTraceServiceRequest) with the SERVER span and the DynamoDB.UpdateItem CLIE…

## Before and after

Same machine, same LocalStack, one function instance under AWS's Runtime Interface Emulator (`foundry baseline-lambda`): 2,000 warm calls one after another after a warm-up, and cold starts timed by restarting the container. A Lambda instance serves one call at a time, so there is no concurrency sweep; Lambda adds instances under load. Price is the us-east-1 list price at 128 MB from the billed duration; at these durations the per-request charge ($0.20 per million) is most of it.

| Metric | Baseline (original) | Control, same session (original) | Port (Rust) |
|---|---|---|---|
| Init (cold start, ms) | 95.0 | 92.9 | 6.5 (93% less) |
| First call after a cold start, client (ms) | 124.0 | 121.8 | 13.8 (89% less) |
| Warm call, client p50 (ms) | 4.5 | 4.5 | 3.8 (16% less) |
| Warm call, client p99 (ms) | 6.1 | 7.4 | 5.1 (31% less) |
| Warm duration p50 (ms, RIE REPORT) | 4.1 | 4.2 | 3.5 (17% less) |
| Warm duration p99 (ms, RIE REPORT) | 5.8 | 6.8 | 4.8 (29% less) |
| Billed duration mean (ms) | 4.8 | 4.9 | 4.1 (16% less) |
| Peak memory of the function (MB) | 79.0 | 76.0 | 12.8 (83% less) |
| CPU avg while invoked back to back (millicores) | 282 | 305 | 234 (23% less) |
| Deployment package, zipped (KB) | 0.7 | 0.7 | 6,848.7 (9,784x) |
| Error rate | 0.0000 | 0.0000 | 0.0000 |
| List price per million calls (USD) | 0.210 | 0.210 | 0.209 (1% less) |

Package: original index.js; port bootstrap.

## Spend

Worker API spend for this port: **$4.32** across 3 runs and 10 tasks (5,341,058 input / 89,546 output tokens, from each headless run's report).

| Role (model) | USD |
|---|---|
| fixer (claude-sonnet-5-5) | 0.72 |
| implementer (claude-opus-5-5) | 1.34 |
| reviewer (claude-opus-5-5) | 2.26 |

Estimate $2.24 from `targets/ranking.json`; actual $4.32 (+2.08, 1.93x).

Not included: the interactive orchestration session (logged by milestone in claudefoundry's docs/BUDGET.md).

## Caveats and known gaps

- **Emulator and LocalStack, not Lambda and DynamoDB.** Both functions ran under AWS's Runtime Interface Emulator against LocalStack. Real Lambda cold starts add steps the emulator does not have (placing the sandbox, unpacking the zip), so absolute cold-start numbers will be higher in AWS for both; the gap between a Node runtime that loads the SDK and a native binary is the part that carries over.
- **Cost hardly moves at this scale.** At about 4 ms per call, AWS's $0.20 per million requests is about 95% of the bill, and billing rounds each call up to the next millisecond. The port's gains are cold start and memory, not the price per call.
- **The package grows from 0.7 KB to about 6.9 MB zipped.** The original ships only index.js because the Node runtime provides the AWS SDK; the port ships a 24.6 MB binary that is not stripped of symbols (15.8 MB stripped). It needs glibc 2.34 at most, which provided.al2023 has. Production builds it outside the sandbox.
- **Open nit r-0003: the port only accepts full API Gateway proxy events.** aws_lambda_events requires httpMethod and requestContext, while the original reads only event.body. Every production call comes through API Gateway (payforadoption-go calls UpdateAdoptionURL), and the shadow and oracle send full events. A hand-written test event in the console, or a direct invoke with just a body, fails on the port.
- **Open nits r-0002 and r-0005: JSON edge cases.** serde_json rejects a few forms Node's JSON.parse accepts (for example a number like 1e400), and numbers beyond 2^53 are written as DynamoDB numbers where the original's marshaller fails. No caller sends numbers in these fields.
- **Telemetry is checked against a recording, not CloudWatch.** Per #61, the port sends the ADOT Node layer's X-Ray UDP spans; the integration step compares them with spans recorded from the original running with the layer, and since #65 also rejects attribute keys sent twice (r-0006, fixed in port run 3). Lambda Insights and the real Application Signals console need a real Lambda.
- **Shadow traffic is generated.** Every seeded pet adopted and returned, the oracle's edge cases, and some it does not cover, three shuffled passes, and LocalStack down and back. After every event the whole table is compared, not just the answer. No production traffic was recorded.

