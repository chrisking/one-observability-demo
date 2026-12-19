#!/usr/bin/env bash
# Stop each dependency in turn, run the fault tests, and restart it.
#   foundry/bin/with-secrets .foundry/oracle/petlistadoptions-py/faults/faults.sh \
#     .foundry/local/compose.yaml http://HOST:18080
set -euo pipefail
compose="${1:?path to the local compose.yaml}"; export ORACLE_BASE_URL="${2:?base url}"
here="$(cd "$(dirname "$0")" && pwd)"
dc() { docker compose -f "$compose" "$@"; }
for pair in petsearch:petsearch-down postgres:postgres-down; do
  svc="${pair%%:*}"; fault="${pair#*:}"
  echo "== $fault"
  dc stop -t 5 "$svc" >/dev/null
  trap 'dc start "$svc" >/dev/null' EXIT
  ORACLE_FAULT="$fault" node --test --test-concurrency=1 "$here/faults.test.ts" || rc=$?
  dc start "$svc" >/dev/null; trap - EXIT
  dc up -d --wait "$svc" >/dev/null
  [[ -z "${rc:-}" ]] || exit "$rc"
done
