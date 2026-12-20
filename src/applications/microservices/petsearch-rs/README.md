# petsearch-rs

Rust port of [`petsearch-java`](../petsearch-java/): the pet search API that petsite,
petlistadoptions and payforadoption call. Same HTTP contract (checked by the frozen oracle),
same configuration, same AWS calls.

## API
- `GET /api/search?pettype=&petcolor=&petid=` (aliases `pet_type`, `pet_color`, `pet_id`;
  the plain name wins unless blank). `pettype`/`petcolor` are lowercased and trimmed,
  `petid` trimmed. Repeated values are joined with commas, as Spring binds them. An unknown
  pet type is a 404 `{timestamp, status, error, message, path}`, checked before any AWS call.
  Bunny searches are delayed 3 s on purpose (the workshop's slow-trace demo).
- `GET /health/status`: `Alive` (`text/plain`).
- Spring Boot's routing and error bodies: one trailing slash accepted, HEAD like GET without a
  body, 405 `Allow: GET`, 404/405/500 as `{timestamp, status, error, path}`.

## How a search works
1. The table name comes from SSM `<PETSEARCH_PARAM_PREFIX>/<PETSEARCH_DYNAMODB_TABLE_NAME>`,
   the images CDN URL from `<PETSEARCH_PARAM_PREFIX>/<PETSEARCH_IMAGES_CDN_URL>`. Values are
   cached per name and re-read once older than `CONFIG_REFRESH_INTERVAL` seconds (default 300).
2. One DynamoDB `Scan` (first page, like the original) with an `EQ` condition per non-empty
   filter. Pets are returned in scan order; `peturl` is `<CDN>/<puppies|kittens|bunnies>/<image>.jpg`.

## Configuration
| Variable | Meaning |
|---|---|
| `PETSEARCH_PARAM_PREFIX`, `PETSEARCH_IMAGES_CDN_URL`, `PETSEARCH_S3_BUCKET_NAME`, `PETSEARCH_DYNAMODB_TABLE_NAME` | Required (startup fails otherwise). SSM parameter names, as in the original |
| `CONFIG_REFRESH_INTERVAL` | Seconds; `-1` disables refreshing; anything non-integer fails startup |
| `AWS_*` | Standard SDK settings; `AWS_ENDPOINT_URL` replaces the original's `--aws.local.endpoint` |
| `SERVER_PORT` / `PORT` | Listen port (default 8080) |
| `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` / `OTEL_EXPORTER_OTLP_ENDPOINT` | Export traces over OTLP (`OTEL_EXPORTER_OTLP_PROTOCOL` `http/protobuf` or `grpc`); unset means no export |
| `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`, `OTEL_PROPAGATORS`, `OTEL_TRACES_SAMPLER` | As for the ADOT agent (propagators default to `baggage,xray,tracecontext`) |
| `OTEL_AWS_APPLICATION_SIGNALS_ENABLED`, `OTEL_AWS_APPLICATION_SIGNALS_EXPORTER_ENDPOINT` | Application Signals `Latency`/`Error`/`Fault` (delta exponential histograms, scope `AwsSpanMetricsProcessor`) |
| `OTEL_METRICS_EXPORTER`, `INSTANCE_ID` | The original's own `aws-otel` metrics (`apiBytesSent`, `latency`, `petsReturned`), exported over OTLP when an endpoint is set and the exporter is not `none` |
| `RUST_LOG` | Log filter (default `info`) |

## Telemetry
Spans: a SERVER span per request (`GET /api/search`, `GET /health/status`), the original's
INTERNAL spans (`Scanning DynamoDB Table`, `Get Pet URL`,
`Get parameter from Systems Manager or cache`, with the same attributes), and CLIENT spans
`DynamoDBv2.Scan` and `AWSSimpleSystemsManagement.GetParameter`. Application Signals series
and `aws.*` attributes match `.foundry/telemetry/petsearch-java/appsignals.reference.json`
(SSM is `AWS::AWSSimpleSystemsManagement`, the Java SDK's name; DynamoDB carries the table
identifiers and the access key).

## Deliberate differences
- **`CONFIG_REFRESH_INTERVAL=-1`**: the original never fetches a parameter at all in that
  mode (its cache check returns "no refresh" before anything is cached, so it scans a `null`
  table and fails). The port fetches each parameter once and never refreshes it, which is what
  the mode is meant to do.
- **Unrouted paths** get the Application Signals operation `METHOD /<first segment>` rather
  than Spring's dispatcher name `GET /**` (the reference omits that series).
- No JVM metrics, no `/actuator`.

## Develop
```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
PETSEARCH_PARAM_PREFIX=/petstore PETSEARCH_IMAGES_CDN_URL=imagescdnurl \
PETSEARCH_S3_BUCKET_NAME=s3bucketname PETSEARCH_DYNAMODB_TABLE_NAME=dynamodbtablename \
AWS_ENDPOINT_URL=http://localstack:4566 cargo run
```
