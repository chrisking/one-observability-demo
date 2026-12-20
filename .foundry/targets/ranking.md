# Target ranking

Commit `1fb1c57a`, generated 2026-12-20T22:42:53Z. Scores run 0 to 1, higher is better (`risk` 0.9 means low risk). Total = 0.3 x risk + 0.3 x payoff + 0.4 x verifiability.

| Rank | Service | Kind | Risk | Payoff | Verifiability | Total | Estimate | Why |
|---|---|---|---|---|---|---|---|---|
| 1 | petsearch-java | http-service | 0.65 | 0.9 | 0.9 | **0.83** | $14.09 | 781 lines of java; read-only; 2 HTTP endpoints; depends on dynamodb, s3, ssm. |
| 2 | petlistadoptions-py | http-service | 0.72 | 0.7 | 0.9 | **0.79** | $9.67 | 308 lines of python; read-only; 3 HTTP endpoints; depends on postgres, secretsmanager, ssm, petsearch-java. |
| 3 | petstatusupdater-node | lambda | 0.69 | 0.36 | 0.55 | **0.54** | $2.24 | 42 lines of javascript; writes state; event handler; depends on dynamodb. |
| 4 | petfood-cleanup-processor-node | lambda | 0.53 | 0.36 | 0.55 | **0.49** | $6.87 | 263 lines of javascript; writes state; event handler; depends on dynamodb, s3, eventbridge. |
| 5 | petfood-image-generator-python | lambda | 0.48 | 0.42 | 0.55 | **0.49** | $8.40 | 285 lines of python; writes state; event handler; depends on dynamodb, s3, bedrock, eventbridge. |
| 6 | payforadoption-go | http-service | 0.15 | 0.3 | 0.85 | **0.48** | $31.13 | 2,303 lines of go; writes state; 5 HTTP endpoints; depends on dynamodb, postgres, secretsmanager, sqs, ssm, petsearch-java. |
| 7 | petfood-stock-processor-node | lambda | 0.58 | 0.36 | 0.5 | **0.48** | $5.71 | 283 lines of javascript; writes state; event handler; depends on dynamodb, eventbridge. |
| 8 | user-creator-python | lambda | 0.52 | 0.42 | 0.5 | **0.48** | $7.53 | 337 lines of python; writes state; event handler; depends on postgres, secretsmanager, ssm. |
| 9 | petsite-canary | canary | 0.94 | 0.12 | 0.3 | **0.44** | $2.38 | 58 lines of javascript; read-only; event handler; depends on ssm. |
| 10 | pipeline-retry-python | tooling | 0.98 | 0.07 | 0.3 | **0.43** | $1.29 | 85 lines of python; read-only; event handler; no dependencies found. |
| 11 | housekeeping | canary | 0.89 | 0.12 | 0.3 | **0.42** | $3.73 | 60 lines of javascript; read-only; event handler; depends on ssm, petsite-net. |
| 12 | traffic-generator-node | tooling | 0.81 | 0.06 | 0.35 | **0.4** | $6.50 | 371 lines of javascript; read-only; event handler; depends on ssm, petsite-net. |
| 13 | rds-seeder-python | tooling | 0.8 | 0.07 | 0.3 | **0.38** | $6.14 | 181 lines of python; read-only; event handler; depends on postgres, secretsmanager, ssm. |
| 14 | petsite-net | frontend | 0.0 | 0.8 | 0.3 | **0.36** | $62.54 | 3,936 lines of csharp; writes state; 17 HTTP endpoints; depends on bedrock, sqs, ssm, petfood-rs, petlistadoptions-py, petsearch-java. |
| 15 | dynamo-capacity-test-python | tooling | 0.63 | 0.07 | 0.2 | **0.29** | $4.44 | 290 lines of python; writes state; event handler; depends on dynamodb. |
| 16 | waggle_ai_agents | agent | 0.1 | 0.35 | 0.1 | **0.17** | $20.10 | 1,212 lines of python; read-only; 0 HTTP endpoints; depends on s3, bedrock, ssm, payforadoption-go, petfood-rs, petlistadoptions-py, petsearch-java. |

Excluded: petfood-rs (Already Rust.)

## How the scores are made

- **Risk** starts at 1 and loses 0.25 if the code writes state, 0.05 per dependency (up to 0.3), up to 0.3 for size (lines / 4,000), and 0.2 for a frontend or 0.3 for an agent.
- **Payoff** is what a Rust port can save at run time, by the runtime replaced (Java 0.9, C# 0.8, Python 0.7, Node 0.6, Go 0.3), times how central the component is to requests (service or frontend 1.0, Lambda 0.6, agent 0.5, canary 0.2, deployment or test tooling 0.1).
- **Verifiability** is how well an HTTP oracle in another language can pin the behavior down: service 0.9, Lambda 0.6 (needs event fixtures), frontend 0.4 (HTML), canary or tooling 0.3, agent 0.1 (model output is not deterministic); 0.1 less if it writes state, 0.05 more if it has tests.

## Cost estimate

Structural size = loc x language effort (java, csharp 1.3; else 1.0) + 150 per dependency + 60 per endpoint. Estimate = size x $0.00889 per unit.

The constant comes from the only port so far (petlistadoptions-py, $9.67 over 12,994,633 tokens). That service's estimate therefore matches its actual spend by construction and proves nothing; what the model claims is the *ratio* between services. The next port is the first real test of it.

## Pick

Top of the ranking: **petsearch-java**.

petlistadoptions-py, picked by hand, ranks **2** (0.79 against 0.83, a gap of 0.04). Per criterion, petlistadoptions-py minus petsearch-java: risk +0.07, payoff -0.2, verifiability +0.0.
It would rank first only if risk carried a weight above 0.86 with the others unchanged (now 0.3).

Chris approved petlistadoptions-py as the target in https://github.com/chrisking/one-observability-demo/pull/1 (M2).
