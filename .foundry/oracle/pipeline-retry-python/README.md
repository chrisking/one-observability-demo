# Oracle: pipeline-retry-python

The behavioral contract any replacement for `src/applications/lambda/pipeline-retry-python` must
meet. The function is a Lambda that an EventBridge rule invoked when the `build` stage of the
containers pipeline failed. It retries that stage's failed actions, unless the pipeline's three
latest executions all failed.

**Nothing deploys this function.** Upstream removed its Lambda, IAM role and rule on 2025-09-16
(`dcdbf674`) in favour of CodePipeline's own `onFailure: RETRY`. Chris chose to port it anyway, as
an exercise. The runtime, handler, timeout and event used here come from that removed wiring.

The tests are black-box, in TypeScript, on Node's test runner with **no npm dependencies**. They
check both halves of the contract:
- **The result** of each invocation, through AWS's Runtime Interface Emulator.
- **The CodePipeline calls**: which, in what order, with what input. `fake/server.ts` is a scripted
  stand-in for the API that records them. It is part of the oracle and frozen with it. It speaks
  JSON, which boto3 uses, and CBOR, which AWS's Rust SDK uses, and records both the same way, so
  the contract does not depend on the protocol.

**Frozen once approved.** `MANIFEST.sha256` holds the hash of every file here. Changing the oracle
needs a new `oracle/` branch and Chris's `/approve`.

## Run
Needs Node 24 or later, and `pipelineretry` (18086) and `codepipeline-fake` (18087) from
`.foundry/local/`.
```sh
cd .foundry/oracle/pipeline-retry-python
ORACLE_BASE_URL=http://HOST:18086 ORACLE_CODEPIPELINE_URL=http://HOST:18087 npm test
# Fault tests stop and restart the fake (from the repo root, through with-secrets):
foundry/bin/with-secrets .foundry/oracle/pipeline-retry-python/faults/faults.sh \
  .foundry/local/compose.yaml http://HOST:18086 http://HOST:18087
```

## What the contract covers
| File | Behavior |
|---|---|
| `contract/decision.test.ts` | The four calls, their order and exact input. No retry if no stage failed or only other stages did. The failure limit: consecutive `Failed` executions from the newest, 3 or more stops. Only `detail.pipeline` and `detail.execution-id` are read. Exact results |
| `contract/errors.test.ts` | Malformed events and CodePipeline errors give a normal result with `statusCode: 500`. A refused call is tried once and ends the run. One throttle or 5xx on a read is retried by the SDK |
| `faults/faults.test.ts` | With the API down, a handled error inside the 60 s timeout; once it is back, the function works without a restart |

## Two known bugs, kept on purpose
A port keeps behavior; fixes are separate changes. Each is pinned by a test that says so.
1. **The stage name is case-sensitive.** The function looks for `build`. The CDK renamed the stage
   `Build` in October 2025 (`0b1bfb84`), so against today's pipeline it would never retry.
2. **The limit does not count retries.** It counts failed executions. AWS's documentation shows a
   retried stage keeping its execution id, so an execution that keeps failing would stay one entry
   and be retried every time. The test shows the function has no other limit; how the real history
   lists a retried execution was not checked on AWS.

## Judgment calls (for Chris to approve)
- **Errors are results, not failed invocations.** A failed invocation would make Lambda redeliver
  the event, so this is contract even though EventBridge ignores the result.
- **Error text is checked only up to `Failed to retry: `.** The rest names Python and boto3
  internals.
- **All four calls are required**, including `GetPipelineExecution`, whose answer is only logged:
  if it fails, the function stops, so it changes behavior.
- **SDK retries are pinned lightly:** one transient error on a read must be survived. The number of
  attempts and the backoff are not fixed.

## Deliberately not in the contract
- **Logs.** The original logs the event and each step; nothing in the repository reads them.
- **Telemetry.** The removed wiring had no layers and no tracing.
- **An empty pipeline name.** boto3 rejects it before calling; other SDKs may call and be refused.
- **Timing, cold start and memory.** These belong to the baseline and the evidence pack.
