# Oracle: petstatusupdater-node

The behavioral contract any replacement for `src/applications/lambda/petstatusupdater-node`
must meet. The function is an AWS Lambda behind an API Gateway REST API with proxy integration
(`src/cdk/lib/serverless/functions/status-updater/status-updater.ts`). payforadoption-go calls
it with `PUT <UpdateAdoptionURL>` and a JSON body `{petid, pettype, userid?, petavailability?}`
to mark a pet adopted (no `petavailability`) or available again (`"yes"`). The function writes
`availability` on the `(pettype, petid)` item of the adoptions table.

The tests are black-box, in TypeScript, so they are in a different language from the Node
original and from a Rust port. They run on Node's built-in test runner with **no npm
dependencies**. They check both halves of the contract:

- **What the caller gets back.** The tests send API Gateway proxy events to the Lambda Invoke
  API served by AWS's Runtime Interface Emulator, and check the proxy result.
- **What ends up in the table.** They read DynamoDB directly over its JSON protocol.

**Frozen once approved.** `MANIFEST.sha256` holds the hash of every file here.
`foundry/bin/gate` fails any branch where they differ, and any `port/` branch that touches
`.foundry/oracle/`. Changing the oracle needs a new `oracle/` branch and Chris's `/approve`.

## Run
Needs Node 24 or later and the local stack from `.foundry/local/`:
- the function in `public.ecr.aws/lambda/nodejs:22` (the emulator), published on 18084;
- LocalStack published on 14566, with the `petadoptions` table (production's key schema)
  seeded from `src/cdk/scripts/seed.json`.

```sh
cd .foundry/oracle/petstatusupdater-node
ORACLE_BASE_URL=http://HOST:18084 ORACLE_DDB_URL=http://HOST:14566 npm test
# Fault tests stop and restart LocalStack (run from the repo root, through with-secrets):
foundry/bin/with-secrets .foundry/oracle/petstatusupdater-node/faults/faults.sh \
  .foundry/local/compose.yaml http://HOST:18084 http://HOST:14566
```

A port runs the same way: built as a Lambda for the `provided.al2023` runtime, under the same
emulator, with the same events.

## What the contract covers
| File | Behavior |
|---|---|
| `contract/update.test.ts` | The result is `{statusCode: 200, body: "success"}`. Without `petavailability`, `availability` becomes `"no"`; with the field present, it becomes `"yes"` whatever its value. Only `availability` changes. An unknown `(pettype, petid)` is created with just those three attributes (upsert). Any pet type is accepted. Other fields such as `userid` are not stored. Key values are stored exactly as sent. Updates are idempotent and the last one wins. The HTTP method and path are ignored |
| `contract/errors.test.ts` | A body that is not JSON, no body, a JSON body that is not an object, a missing, empty or non-string key, and an empty object each fail the invocation (API Gateway answers 502) and write nothing. The function keeps serving after failures |
| `faults/faults.test.ts` | With DynamoDB down, an update fails the invocation inside the 30 s timeout. Once DynamoDB is back, updates work again without restarting the function |

Each test writes its own pet ids (`oracle-<uuid>`) and deletes them afterwards. The one test
that updates a seed row (bunny `023`) puts the row back.

## Judgment calls (for Chris to approve)
- **`petavailability` is checked for presence, not value.** The original sets `"yes"` when the
  field is present at all, so `"no"`, `""`, `null` and `false` also mean available. The
  contract keeps this. payforadoption-go only ever sends `"yes"` or leaves the field out
  (`omitempty`), so a port that read the value would behave the same for today's caller. But
  that would be a behavior change, not a port.
- **Errors are checked by outcome, not text.** A failed invocation must report an error with a
  type and a message and return no proxy response. The type and message name Node and SDK
  v3 internals (`SyntaxError`, `ValidationException`, ...), so the contract does not fix them.
  Through API Gateway, every one of these is `502 {"message": "Internal server error"}`.
- **An empty `headers` map counts as no headers.** The original returns only `statusCode` and
  `body`. A Rust port using `aws_lambda_events` also serializes `headers: {}`,
  `multiValueHeaders: {}` and `isBase64Encoded: false`. API Gateway produces the same HTTP
  response for both, so the contract accepts either.
- **Locally, this table is separate from petsearch's.** In production both services use one
  table. The local `petsearch` table is keyed on `petid` alone, and petsearch's approved oracle
  depends on it, so this oracle uses its own `petadoptions` table with production's key
  schema. A later oracle change could merge the two. That would let shadow traffic show an
  adoption in search results.

## Deliberately not in the contract
- **Telemetry.** Production adds the Lambda Insights and ADOT Node layers, and the local
  original runs without them. The ADOT Node layer is also published on GitHub
  (aws-observability/aws-otel-js-instrumentation releases), so its spans were recorded from the
  original running with it, into `.foundry/telemetry/petstatusupdater-node/`. Parity is
  checked at port time against that reference (chrisking/claudefoundry#61). Lambda Insights
  needs a real Lambda and is not checked.
- **Timing, cold start and memory.** These belong to the baseline and the evidence pack.
- **Logs.** The original logs the update and the SDK response to stdout; nothing reads them.
- **Event shapes other than API Gateway REST proxy.** Nothing else invokes the function.
