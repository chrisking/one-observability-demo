# petlistadoptions-rs

Rust port of [`petlistadoptions-py`](../petlistadoptions-py/). It has the same HTTP
contract, the same configuration sources, and the same metrics.

| Endpoint | Behavior |
|---|---|
| `GET /health/status` | `{"status":"alive"}` |
| `GET /api/adoptionlist/` | The latest 25 completed adoptions from Postgres, each enriched with petsearch data |
| `GET /metrics` | Prometheus: `petlistadoptions_requests_total`, `petlistadoptions_requests_latency_seconds` (labels `endpoint`, `error`) |

Routing matches FastAPI: unknown paths get a 404 `{"detail":"Not Found"}`, a method other than GET
gets a 405 with `Allow: GET`, and a wrong trailing slash gets a 307 redirect.

## Configuration
| Variable | Meaning |
|---|---|
| `APP_PET_SEARCH_URL`, `APP_RDS_SECRET_ARN` | Taken from the environment. If either is unset, both are read from SSM (`/petstore/searchapiurl`, `/petstore/rdssecretarn`) |
| `CONFIG_REFRESH_INTERVAL` | Seconds between SSM and secret refreshes. Default `300`; `-1` disables refresh. As in the original, the first petsearch lookup always refreshes from SSM |
| `PORT` / `HOST` | Listen address. Defaults are `8080` and `0.0.0.0` |
| `AWS_*` | The standard SDK settings, including `AWS_ENDPOINT_URL` |
| `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` / `OTEL_EXPORTER_OTLP_ENDPOINT` | When either is set, traces are exported over OTLP (`OTEL_EXPORTER_OTLP_PROTOCOL` is `grpc` or `http/protobuf`). `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`, `OTEL_TRACES_SAMPLER` and `OTEL_PROPAGATORS` (`tracecontext`, `baggage`, `xray`) are honored |
| `RUST_LOG` | Log filter. Default `info` |

The database secret is the Secrets Manager JSON (`host`, `port`, `username`, `password`,
`dbname`). When the secret id is `local-secret`, the service reads `/app/local-secret.json` instead.

## Develop
```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
docker build -t petlistadoptions-rs .
```

## Application Signals

With `OTEL_AWS_APPLICATION_SIGNALS_ENABLED=true` the service exports Application Signals
metrics like ADOT does for the original: `Latency` (ms), `Error` and `Fault` delta exponential
histograms (scope `AwsSpanMetricsProcessor`) over OTLP http/protobuf to
`OTEL_AWS_APPLICATION_SIGNALS_EXPORTER_ENDPOINT`, one LOCAL_ROOT series per route and one
CLIENT series per dependency call (petsearch, the Postgres `SELECT`, SSM `GetParameters`,
Secrets Manager `GetSecretValue`). Spans carry the same `aws.local.*` / `aws.remote.*`
attributes. The service name comes from `OTEL_SERVICE_NAME` or `OTEL_RESOURCE_ATTRIBUTES`;
`OTEL_METRIC_EXPORT_INTERVAL` (ms, default 60000) sets the export interval.

## Image size

The runtime image ships the original's `dbload-simulation-scripts/` (at `/app/dbload-simulation-scripts`) plus `postgresql-client`, `jq` and the AWS CLI (pip-installed, as in the original). This makes the image considerably larger than a bare Rust runtime image (python3 and the AWS CLI dominate).
