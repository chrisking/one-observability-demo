# Local stack (Claude Foundry)

Runs petlistadoptions-py and what it depends on, on one machine, with LocalStack standing in
for AWS. Claude Foundry uses it to baseline the service, and later to run the Rust port
beside it. Format spec: `docs/FOUNDRY-FORMAT.md` in chrisking/claudefoundry.

| Service | What it is | Source |
|---|---|---|
| `localstack` | DynamoDB, S3, SSM, Secrets Manager | `localstack/ready.d/10-petstore.py` seeds them |
| `postgres` | Postgres 16 (production: Aurora PostgreSQL 16.8) | `postgres/10-schema.sql` + `20-seed.sql` |
| `petsearch` | petsearch-java, unchanged | its own Dockerfile |
| `adot-python-init` | The ADOT Python init container ECS uses | CDK `ecs-service.ts` |
| `petlistadoptions` | petlistadoptions-py, unchanged, auto-instrumented | its own Dockerfile |

## Run
From the claudefoundry checkout, with Foundry's stack already up (it owns `foundry-net` and
the OTel collector):
```sh
foundry/bin/with-secrets docker compose -f ../one-observability-demo/.foundry/local/compose.yaml up -d --build
```
The service is then on `${FOUNDRY_BIND}:18080`, for example `/api/adoptionlist/`.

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
- One instance of each service instead of two ECS tasks. CPU and memory are not limited
  (production: 1 vCPU and 2 GiB per task).
