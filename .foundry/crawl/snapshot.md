# Production crawl

Recorded 2026-12-21T20:38:16Z in `us-east-2` (account redacted) with 7 read-only calls (cloudformation:describe_stacks, cloudformation:list_stack_resources, lambda:list_functions, ecs:list_clusters, ecs:list_services, synthetics:describe_canaries, resourcegroupstaggingapi:get_resources); replayed by `foundry crawl replay`, no AWS access.

| Service | Resources | Types |
|---|---|---|
| dynamo-capacity-test-python | 7 | AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:dynamo-capacity-test-dlq |
| housekeeping | 6 | AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Synthetics::Canary |
| payforadoption-go | 20 | AWS::EC2::SecurityGroup, AWS::EC2::SecurityGroupEgress, AWS::ECR::Repository, AWS::ECS::Service, AWS::ECS::TaskDefinition, AWS::ElasticLoadBalancingV2::Listener, AWS::ElasticLoadBalancingV2::LoadBalancer, AWS::ElasticLoadBalancingV2::TargetGroup, AWS::IAM::Policy, AWS::IAM::Role, AWS::Logs::LogGroup, AWS::SSM::Parameter, AWS::ServiceDiscovery::Service |
| petfood-cleanup-processor-node | 10 | AWS::Events::Rule, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::Permission, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:petfood-cleanup-processor-node-dlq |
| petfood-image-generator-python | 12 | AWS::Events::Rule, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::Permission, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:petfood-image-generator-python-dlq |
| petfood-rs | 19 | AWS::EC2::SecurityGroup, AWS::EC2::SecurityGroupEgress, AWS::ECR::Repository, AWS::ECS::Service, AWS::ECS::TaskDefinition, AWS::ElasticLoadBalancingV2::Listener, AWS::ElasticLoadBalancingV2::LoadBalancer, AWS::ElasticLoadBalancingV2::TargetGroup, AWS::IAM::Policy, AWS::IAM::Role, AWS::Logs::LogGroup, AWS::SSM::Parameter, AWS::ServiceDiscovery::Service |
| petfood-stock-processor-node | 10 | AWS::Events::Rule, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::Permission, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:petfood-stock-processor-node-dlq |
| petlistadoptions-py | 18 | AWS::EC2::SecurityGroup, AWS::EC2::SecurityGroupEgress, AWS::ECR::Repository, AWS::ECS::Service, AWS::ECS::TaskDefinition, AWS::ElasticLoadBalancingV2::Listener, AWS::ElasticLoadBalancingV2::LoadBalancer, AWS::ElasticLoadBalancingV2::TargetGroup, AWS::IAM::Policy, AWS::IAM::Role, AWS::Logs::LogGroup, AWS::SSM::Parameter, AWS::ServiceDiscovery::Service |
| petsearch-java | 17 | AWS::EC2::SecurityGroup, AWS::EC2::SecurityGroupEgress, AWS::ECR::Repository, AWS::ECS::Service, AWS::ECS::TaskDefinition, AWS::ElasticLoadBalancingV2::Listener, AWS::ElasticLoadBalancingV2::LoadBalancer, AWS::ElasticLoadBalancingV2::TargetGroup, AWS::IAM::Policy, AWS::IAM::Role, AWS::Logs::LogGroup, AWS::SSM::Parameter, AWS::ServiceDiscovery::Service |
| petsite-canary | 6 | AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Synthetics::Canary |
| petsite-net | 9 | AWS::CloudFront::Distribution, AWS::ECR::Repository, AWS::EKS::PodIdentityAssociation, AWS::IAM::Policy, AWS::IAM::Role, AWS::S3::Bucket, AWS::SSM::Parameter, Custom::AWSCDK-EKS-KubernetesResource |
| petstatusupdater-node | 22 | AWS::ApiGateway::Account, AWS::ApiGateway::Deployment, AWS::ApiGateway::Method, AWS::ApiGateway::RequestValidator, AWS::ApiGateway::Resource, AWS::ApiGateway::RestApi, AWS::ApiGateway::Stage, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::Permission, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, AWS::SSM::Parameter, sqs:petupdater-node-dlq |
| rds-seeder-python | 9 | AWS::EC2::SecurityGroup, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:rds-seeder-dlq |
| traffic-generator-node | 10 | AWS::Events::Rule, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::Permission, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:traffic-generator-node-dlq |
| user-creator-python | 10 | AWS::EC2::SecurityGroup, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::EventSourceMapping, AWS::Lambda::Function, AWS::Logs::LogGroup, AWS::SQS::Queue, AWS::SQS::QueuePolicy, sqs:user-creator-dlq |
| waggle_ai_agents | 60 | AWS::Bedrock::DataSource, AWS::Bedrock::KnowledgeBase, AWS::BedrockAgentCore::Runtime, AWS::ECR::Repository, AWS::IAM::Policy, AWS::IAM::Role, AWS::Lambda::LayerVersion, AWS::Logs::Delivery, AWS::Logs::DeliveryDestination, AWS::Logs::DeliverySource, AWS::S3::Bucket, AWS::S3Vectors::Index, AWS::S3Vectors::VectorBucket, AWS::SSM::Parameter, Custom::AWS, Custom::CDKBucketDeployment, Custom::S3AutoDeleteObjects, s3vectors:bucket |

455 resources belong to no single service (shared infrastructure: the VPC, clusters, tables, roles).

