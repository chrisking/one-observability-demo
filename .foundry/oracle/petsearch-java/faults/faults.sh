#!/usr/bin/env bash
# Stop LocalStack (DynamoDB and SSM), run the fault tests, and restart it. LocalStack reseeds
# from src/cdk/scripts/seed.json on start, so the contract tests pass again afterwards.
#   foundry/bin/with-secrets .foundry/oracle/petsearch-java/faults/faults.sh \
#     .foundry/local/compose.yaml http://HOST:18082
set -euo pipefail
compose="${1:?path to the local compose.yaml}"; export ORACLE_BASE_URL="${2:?base url}"
here="$(cd "$(dirname "$0")" && pwd)"
dc() { docker compose -p foundry-target -f "$compose" "$@"; }
echo "== aws-down"
dc stop -t 5 localstack >/dev/null
trap 'dc up -d --wait localstack >/dev/null' EXIT
ORACLE_FAULT=aws-down node --test --test-concurrency=1 "$here/faults.test.ts" || rc=$?
dc up -d --wait localstack >/dev/null; trap - EXIT
exit "${rc:-0}"
