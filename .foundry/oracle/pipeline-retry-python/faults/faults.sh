#!/usr/bin/env bash
# Stop the fake CodePipeline API, run the fault tests, and restart it.
#   foundry/bin/with-secrets .foundry/oracle/pipeline-retry-python/faults/faults.sh \
#     .foundry/local/compose.yaml http://HOST:18086 http://HOST:18087
set -euo pipefail
compose="${1:?path to the local compose.yaml}"
export ORACLE_BASE_URL="${2:?invoke base url}" ORACLE_CODEPIPELINE_URL="${3:?fake codepipeline url}"
here="$(cd "$(dirname "$0")" && pwd)"
dc() { docker compose -p foundry-target -f "$compose" "$@"; }
rc=0
echo "== api-down"
trap 'dc up -d --no-deps --wait codepipeline-fake >/dev/null' EXIT
dc stop -t 5 codepipeline-fake >/dev/null
ORACLE_FAULT=api-down node --test --test-concurrency=1 "$here/faults.test.ts" || rc=$?
dc up -d --no-deps --wait codepipeline-fake >/dev/null; trap - EXIT
echo "== api-back"
ORACLE_FAULT=api-back node --test --test-concurrency=1 "$here/faults.test.ts" || rc=$?
exit "$rc"
