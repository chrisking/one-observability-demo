# Lifecycle map

Commit `3bae00be`, generated 2026-12-20T21:52:32Z by `foundry lifecycle` (no model calls). Every row cites the file and line it was read from.

## Release

Pipeline `OneObservability` (CDK Pipelines). Stages and the stacks they create:

| Stack | Stage | From |
|---|---|---|
| `Core-Stack` | `Core` | `src/cdk/lib/pipeline.ts:245` |
| `Applications-ContainersStack` | `Applications` | `src/cdk/lib/pipeline.ts:254` |
| `Storage-StorageStack` | `Storage` | `src/cdk/lib/pipeline.ts:278` |
| `Compute-ComputeStack` | `Compute` | `src/cdk/lib/pipeline.ts:303` |
| `Microservices-Microservice` | `Microservices` | `src/cdk/lib/pipeline.ts:321` |

## Environments

- **aws**: account_from `AWS_ACCOUNT_ID`, region_from `AWS_REGION`, tag `non-prod` (`src/cdk/bin/environment.ts:64`)
- **aws-dev-flat**: stacks `['DevApplicationsStack', 'DevComputeStack', 'DevCoreStack', 'DevMicroservicesStack', 'DevStorageStack']` (`src/cdk/bin/local.ts`)
- **ci-acceptance**: region `us-east-2` (`.github/workflows/acceptance.yaml`)
- **foundry-local**: what `compose + LocalStack` (`.foundry/local/compose.yaml`)

## Services

| Service | Runs on | Stack | Data | Tests | CI | Checks |
|---|---|---|---|---|---|---|
| payforadoption-go | ECS/Fargate/AMD64 | Microservices-Microservice | dynamodb read-write; secretsmanager read; secretsmanager read; sqs write; ssm read | go test ./... | build-test.yml, scheduled-container-build.yml | the CDK grants dynamodb access the code pass did not find |
| petfood-rs | ECS/Fargate/AMD64 | Microservices-Microservice | dynamodb read-write; dynamodb read-write; eventbridge write; s3 read-write; ssm read | cargo test | build-test.yml, scheduled-container-build.yml, tests.yml | - |
| petlistadoptions-py | ECS/Fargate/AMD64 | Microservices-Microservice | secretsmanager read; ssm read | none | build-test.yml, scheduled-container-build.yml | no tests declared |
| petsearch-java | ECS/Fargate/AMD64 | Microservices-Microservice | dynamodb read; s3 read; ssm read | gradle test (no test files) | build-test.yml, scheduled-container-build.yml | - |
| petsite-net | EKS/Fargate/AMD64 | Microservices-Microservice | bedrock-agentcore read; ssm read | none | build-test.yml, scheduled-container-build.yml | code uses sqs, but the CDK grants no sqs access; the CDK grants bedrock-agentcore access the code pass did not find; no tests declared |
| waggle_ai_agents | None/Fargate/ARM64 | image only (hostType None): the containers pipeline builds it; nothing in the stages this pass reads runs it | - | none | tests.yml | code uses s3, but the CDK grants no s3 access; code uses ssm, but the CDK grants no ssm access; no tests declared |
| dynamo-capacity-test-python | Lambda/PYTHON_3_13 | Microservices-Microservice | - | none | none | code uses dynamodb, but the CDK grants no dynamodb access; no tests declared |
| petfood-cleanup-processor-node | Lambda/NODEJS_22_X | Microservices-Microservice | bedrock read; dynamodb read-write; s3 read-write | npm test | build-test.yml | code uses eventbridge, but the CDK grants no eventbridge access; the CDK grants bedrock access the code pass did not find |
| petfood-image-generator-python | Lambda/PYTHON_3_13 | Microservices-Microservice | bedrock read; dynamodb read-write; s3 read-write | pytest | build-test.yml | code uses eventbridge, but the CDK grants no eventbridge access; the CDK grants bedrock access the code pass did not find |
| petfood-stock-processor-node | Lambda/NODEJS_22_X | Microservices-Microservice | dynamodb read-write | npm test (no test files) | none | code uses eventbridge, but the CDK grants no eventbridge access; tests declared, but no CI workflow names this service |
| petstatusupdater-node | Lambda/NODEJS_22_X | Microservices-Microservice | dynamodb read-write | npm test | build-test.yml | - |
| pipeline-retry-python | - | not in bin/environment.ts: not deployed by the CDK app | - | none | none | no tests declared |
| rds-seeder-python | Lambda/PYTHON_3_13 | Storage-StorageStack | secretsmanager read; ssm read | none | none | no tests declared |
| traffic-generator-node | Lambda/NODEJS_22_X | Microservices-Microservice | ssm read | npm test | build-test.yml | - |
| user-creator-python | Lambda/PYTHON_3_13 | Microservices-Microservice | secretsmanager read; sqs read-write; ssm read | none | none | the CDK grants sqs access the code pass did not find; no tests declared |
| housekeeping | Synthetics canary/syn-nodejs-puppeteer-11.0 | Microservices-Microservice | s3 read-write; ssm read | none | none | the CDK grants s3 access the code pass did not find; no tests declared |
| petsite-canary | Synthetics canary/syn-nodejs-puppeteer-11.0 | Microservices-Microservice | s3 read-write; ssm read | none | none | the CDK grants s3 access the code pass did not find; no tests declared |

## Data access per service

**payforadoption-go**

- dynamodb `imports.dynamodbExports.table`: read-write via grantReadWriteData() (`src/cdk/lib/microservices/pay-for-adoption.ts:150`)
- secretsmanager `None`: read via secretsmanager:ListSecrets (`src/cdk/lib/microservices/pay-for-adoption.ts:128`)
- secretsmanager `imports.rdsExports.adminSecret`: read via grantRead() (`src/cdk/lib/microservices/pay-for-adoption.ts:118`)
- sqs `imports.queueExports.queue`: write via grantSendMessages() (`src/cdk/lib/microservices/pay-for-adoption.ts:151`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/microservices/pay-for-adoption.ts:145`)

**petfood-rs**

- dynamodb `imports.dynamodbExports.petFoodsCartTable`: read-write via grantReadWriteData() (`src/cdk/lib/microservices/petfood.ts:134`)
- dynamodb `imports.dynamodbExports.petFoodsTable`: read-write via grantReadWriteData() (`src/cdk/lib/microservices/petfood.ts:133`)
- eventbridge `default event bus`: write via getDefaultEventBridgePolicy() (`src/cdk/lib/microservices/petfood.ts:152`)
- s3 `imports.assetsBucket`: read-write via grantReadWrite() (`src/cdk/lib/microservices/petfood.ts:135`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/microservices/petfood.ts:151`)

**petlistadoptions-py** (CDK name `petlistadoption-py`)

- secretsmanager `imports.rdsExports.adminSecret`: read via grantRead() (`src/cdk/lib/microservices/petlist-adoptions.ts:133`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/microservices/petlist-adoptions.ts:144`)

**petsearch-java**

- dynamodb `imports.dynamodbExports.table`: read via grantReadData() (`src/cdk/lib/microservices/pet-search.ts:165`)
- s3 `imports.assetsBucket`: read via grantRead() (`src/cdk/lib/microservices/pet-search.ts:166`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/microservices/pet-search.ts:160`)

**petsite-net**

- bedrock-agentcore `None`: read via bedrock-agentcore:InvokeAgentRuntime (`src/cdk/lib/microservices/petsite.ts:295`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/microservices/petsite.ts:294`)

**petfood-cleanup-processor-node**

- bedrock `None`: read via bedrock:InvokeModel (`src/cdk/lib/serverless/functions/petfood/cleanup-processor.ts:59`)
- dynamodb `imports.dynamodbExports.petFoodsTable`: read-write via dynamodb:UpdateItem, dynamodb:GetItem, dynamodb:DeleteItem (`src/cdk/lib/serverless/functions/petfood/cleanup-processor.ts:69`)
- s3 `imports.assetsBucket`: read-write via s3:PutObject, s3:PutObjectAcl, s3:GetObject, s3:DeleteObject, s3:HeadObject (`src/cdk/lib/serverless/functions/petfood/cleanup-processor.ts:64`)

**petfood-image-generator-python**

- bedrock `None`: read via bedrock:InvokeModel (`src/cdk/lib/serverless/functions/petfood/image-generator.ts:68`)
- dynamodb `imports.dynamodbExports.petFoodsTable`: read-write via dynamodb:UpdateItem, dynamodb:GetItem (`src/cdk/lib/serverless/functions/petfood/image-generator.ts:78`)
- s3 `imports.assetsBucket`: read-write via s3:PutObject, s3:PutObjectAcl, s3:GetObject (`src/cdk/lib/serverless/functions/petfood/image-generator.ts:73`)

**petfood-stock-processor-node**

- dynamodb `imports.dynamodbExports.petFoodsTable`: read-write via dynamodb:GetItem, dynamodb:UpdateItem, dynamodb:ConditionCheckItem (`src/cdk/lib/serverless/functions/petfood/stock-processor.ts:67`)

**petstatusupdater-node** (CDK name `petupdater-node`)

- dynamodb `imports.dynamodbExports.table`: read-write via grantReadWriteData() (`src/cdk/lib/serverless/functions/status-updater/status-updater.ts:167`)

**rds-seeder-python** (CDK name `rds-seeder`)

- secretsmanager `this.auroraDatabase.cluster.secret!`: read via secretsmanager:GetSecretValue (`src/cdk/lib/serverless/functions/rds-seeder/rds-seeder.ts:58`)
- ssm `None`: read via ssm:GetParameter (`src/cdk/lib/serverless/functions/rds-seeder/rds-seeder.ts:51`)

**traffic-generator-node**

- ssm `None`: read via ssm:GetParameter (`src/cdk/lib/serverless/functions/traffic-generator/traffic-generator.ts:81`)

**user-creator-python** (CDK name `user-creator`)

- secretsmanager `imports.rdsExports.adminSecret`: read via secretsmanager:GetSecretValue (`src/cdk/lib/serverless/functions/user-creator/user-creator.ts:71`)
- sqs `imports.queueExports.queue`: read-write via sqs:ReceiveMessage, sqs:DeleteMessage, sqs:GetQueueAttributes (`src/cdk/lib/serverless/functions/user-creator/user-creator.ts:76`)
- ssm `None`: read via ssm:GetParameter (`src/cdk/lib/serverless/functions/user-creator/user-creator.ts:64`)

**housekeeping** (CDK name `housekeeping-canary`)

- s3 `canaryArtifactBucket`: read-write via grantReadWrite() (`src/cdk/lib/constructs/canary.ts:61`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/constructs/canary.ts:106`)

**petsite-canary**

- s3 `canaryArtifactBucket`: read-write via grantReadWrite() (`src/cdk/lib/constructs/canary.ts:61`)
- ssm `/petstore/*`: read via getDefaultSSMPolicy() (`src/cdk/lib/constructs/canary.ts:106`)

