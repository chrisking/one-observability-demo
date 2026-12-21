# Feature evidence: petlistadoptions-py pettype-filter

Commit `66e2ec8e` on base `91f758e2`, generated 2026-12-21T22:09:41Z. Nothing in this pack stands against approval.

## Timeline

- Issue: https://github.com/chrisking/claudefoundry/issues/99, opened 2026-12-21T21:09:05Z
- Tests approved and merged: https://github.com/chrisking/one-observability-demo/pull/14 at 2026-12-21T21:38:07Z (0.5 h after the issue)
- Implementation ready for approval: 2026-12-21T22:07:28Z (1 h after the issue). The merge time is recorded when the issue is closed.

## Tests

- Feature tests: pettype-filter.test.ts, unchanged.test.ts; frozen at `26b7acc2`, manifest ok, 0 changed since. When frozen, the oracle passed (True) and the feature tests failed (feature_ok False).
- Port oracle: unchanged.
- Last passing check (`20261221T214507Z-bc8e0b` r1.check): in the sandbox, oracle 17/17 pass, feature 16/18 pass, 2 skipped; against the built image, oracle and feature together 33/35 pass, 2 skipped.
- Live from the host: oracle 17/17 pass, feature 16/18 pass, 2 skipped.

## Existing traffic (shadow)

- Last run `20261221T220549Z-dbbc05` on `a9dc0bbe`: 208 requests, 208 matched, 0 mismatched, 0 open. Normalized by rule: date-header 208, docs-endpoints-dropped 3, error-detail-text 3, metrics-order 10, metrics-own-families 10, metrics-values 10, server-banner 208.

## Change

- 1 file changed, 48 insertions(+), 2 deletions(-) in `src/applications/microservices/petlistadoptions-rs`:
  - `src/applications/microservices/petlistadoptions-rs/src/http.rs`

## Reviews and spend

- Review findings: 0 (none); open: 0.
- Spend: $1.05 over 3 tasks (implementer (claude-opus-5-5) 0.38, reviewer (claude-opus-5-5) 0.17, test-writer (claude-opus-5-5) 0.5).

## Notes

- Two feature tests (petsearch down, postgres down) run only under fault injection (ORACLE_FAULT) and are skipped in every run here.
