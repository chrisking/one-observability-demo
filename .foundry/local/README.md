# Local stack (Claude Foundry)

Runs the services Claude Foundry is porting (petlistadoptions-py, petsearch-java,
petstatusupdater-node, pipeline-retry-python) and what
they depend on, on one machine, with LocalStack standing in for AWS. Claude Foundry uses it to
baseline each service, run its oracle, and run the Rust port beside it. Format spec: `docs/FOUNDRY-FORMAT.md` in chrisking/claudefoundry.

| Service | What it is | Source |
|---|---|---|
| `localstack` | DynamoDB, S3, SSM, Secrets Manager | `localstack/ready.d/10-petstore.py` and `20-petadoptions.py` seed them |
| `postgres` | Postgres 16 (production: Aurora PostgreSQL 16.8) | `postgres/10-schema.sql` + `20-seed.sql` |
| `petsearch` | petsearch-java, unchanged, with the ADOT Java agent | its own Dockerfile |
| `adot-java-init` | The ADOT Java init container ECS uses | CDK `ecs-service.ts` |
| `adot-python-init` | The ADOT Python init container ECS uses | CDK `ecs-service.ts` |
| `petlistadoptions` | petlistadoptions-py, unchanged, auto-instrumented | its own Dockerfile |
| `petstatusupdater` | petstatusupdater-node (a Lambda), unchanged, under the Runtime Interface Emulator | `public.ecr.aws/lambda/nodejs:22` with `index.js` mounted |
| `pipelineretry` | pipeline-retry-python (a Lambda the CDK no longer deploys), unchanged, under the same emulator | `public.ecr.aws/lambda/python:3.13` with `index.py` mounted |
| `codepipeline-fake` | A scripted CodePipeline API that records every call | `.foundry/oracle/pipeline-retry-python/fake/` (frozen with that oracle) |

## Run
From the claudefoundry checkout, with Foundry's stack already up (it owns `foundry-net` and
the OTel collector):
```sh
foundry/bin/with-secrets docker compose -f ../one-observability-demo/.foundry/local/compose.yaml up -d --build
```
Published on `${FOUNDRY_BIND}`: petlistadoptions on 18080 (`/api/adoptionlist/`), its Rust
port on 18081, petsearch on 18082 (`/api/search?pettype=puppy`), its Rust port on 18083,
petstatusupdater's Lambda Invoke API on 18084 (`POST /2015-03-31/functions/function/invocations`),
its Rust port's on 18085, LocalStack on 14566, pipelineretry's Lambda Invoke API on 18086, and the fake CodePipeline API
on 18087.

## Differences from production
Each one is also commented in `compose.yaml`.
- Postgres trusts connections on the compose network, so the secret's password is unused.
  Postgres has no published port.
- Telemetry goes to Foundry's collector instead of the CloudWatch agent: Application
  Signals is off, the sampler is `always_on` instead of X-Ray rules, and traces go over
  OTLP/HTTP.
- Data is deterministic: 100 fake users and 600 adoptions (about 90% completed) over the 26
  pets in `src/cdk/scripts/seed.json`. Regenerate the data with
  `python3 .foundry/local/postgres/gen_seed.py` from the repository root.
- petstatusupdater runs without its Lambda Insights and ADOT Node layers. The ADOT layer's
  spans were recorded once, with the layer from GitHub, into
  `.foundry/telemetry/petstatusupdater-node/`; Lambda Insights needs a real Lambda. It is invoked directly with API Gateway proxy
  events, with no API Gateway in front. It writes the `petadoptions` table (production's
  key schema). petsearch reads its own `petsearch` table, where production shares one.
- pipelineretry calls a scripted fake instead of CodePipeline, and is invoked directly, with no
  EventBridge rule. Production has neither the function nor the rule since `dcdbf674`.
- One instance of each service instead of two ECS tasks. CPU and memory are not limited
  (production: 1 vCPU and 2 GiB per task).
