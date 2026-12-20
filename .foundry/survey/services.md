# Survey: services

Code pass over commit `1fb1c57a`, generated 2026-12-20T22:42:53Z. Lines are non-blank source lines, tests excluded.

| Service | Kind | Languages | Lines | Files | Longest fn | Tests | Endpoints | Datastores | AWS | Calls | Writes |
|---|---|---|---|---|---|---|---|---|---|---|---|
| payforadoption-go | http-service | go 2,303 | 2,303 | 15 | 177 | 19 | 5 | dynamodb, postgres | secretsmanager, sqs, ssm | petsearch-java | yes |
| petfood-rs | http-service | rust 9,996 | 9,996 | 30 | 159 | 149 | 13 | dynamodb, s3 | eventbridge, ssm | - | yes |
| petlistadoptions-py | http-service | python 308 | 308 | 1 | 50 | 0 | 3 | postgres | secretsmanager, ssm | petsearch-java | no |
| petsearch-java | http-service | java 781 | 781 | 12 | 92 | 0 | 2 | dynamodb, s3 | ssm | - | no |
| petsite-net | frontend | csharp 1,738, razor 1,578, javascript 620 | 3,936 | 46 | 191 | 0 | 17 | - | bedrock, sqs, ssm | petfood-rs, petlistadoptions-py, petsearch-java | yes |
| waggle_ai_agents | agent | python 1,212 | 1,212 | 27 | 55 | 0 | 0 | s3 | bedrock, ssm | payforadoption-go, petfood-rs, petlistadoptions-py, petsearch-java | no |
| dynamo-capacity-test-python | tooling | python 290 | 290 | 1 | 279 | 0 | 1 | dynamodb | - | - | yes |
| petfood-cleanup-processor-node | lambda | javascript 263 | 263 | 3 | 71 | 10 | 1 | dynamodb, s3 | eventbridge | - | yes |
| petfood-image-generator-python | lambda | python 285 | 285 | 1 | 98 | 4 | 1 | dynamodb, s3 | bedrock, eventbridge | - | yes |
| petfood-stock-processor-node | lambda | javascript 283 | 283 | 2 | 69 | 0 | 1 | dynamodb | eventbridge | - | yes |
| petstatusupdater-node | lambda | javascript 42 | 42 | 1 | 10 | 3 | 1 | dynamodb | - | - | yes |
| pipeline-retry-python | tooling | python 85 | 85 | 2 | 74 | 0 | 1 | - | - | - | no |
| rds-seeder-python | tooling | python 181 | 181 | 2 | 38 | 0 | 1 | postgres | secretsmanager, ssm | - | no |
| traffic-generator-node | tooling | javascript 371 | 371 | 1 | 180 | 6 | 1 | - | ssm | petsite-net | no |
| user-creator-python | lambda | python 337 | 337 | 1 | 95 | 0 | 1 | postgres | secretsmanager, ssm | - | yes |
| housekeeping | canary | javascript 60 | 60 | 1 | 51 | 0 | 1 | - | ssm | petsite-net | no |
| petsite-canary | canary | javascript 58 | 58 | 1 | 49 | 0 | 1 | - | ssm | - | no |

- petsearch-java also carries manual-instrumentation-complete, an alternative copy kept for a workshop; it is not counted.

Known limits: endpoints and dependencies are found by pattern, so a call made through an indirect name (for example a URL parameter called `PAYMENT_API`) is missed; conventional ASP.NET routes are shown by controller.

