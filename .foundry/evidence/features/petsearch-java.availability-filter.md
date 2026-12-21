# Feature evidence: petsearch-java availability-filter

Commit `9f47af3b` on base `91f758e2`, generated 2026-12-21T22:09:31Z. Nothing in this pack stands against approval.

## Timeline

- Issue: https://github.com/chrisking/claudefoundry/issues/98, opened 2026-12-21T21:09:04Z
- Tests approved and merged: https://github.com/chrisking/one-observability-demo/pull/13 at 2026-12-21T21:38:03Z (0.5 h after the issue)
- Implementation ready for approval: 2026-12-21T22:05:48Z (0.9 h after the issue). The merge time is recorded when the issue is closed.

## Tests

- Feature tests: availability.test.ts; frozen at `1e2a1fa6`, manifest ok, 0 changed since. When frozen, the oracle passed (True) and the feature tests failed (feature_ok False).
- Port oracle: unchanged.
- Last passing check (`20261221T213817Z-913c39` r1.check): in the sandbox, oracle 16/16 pass, feature 10/10 pass; against the built image, oracle and feature together 26/26 pass.
- Live from the host: oracle 16/16 pass, feature 10/10 pass.

## Existing traffic (shadow)

- Last run `20261221T220327Z-2681a8` on `08be7d5a`: 291 requests, 291 matched, 0 mismatched, 0 open. Normalized by rule: date-header 288, error-timestamp 81, fragment-in-target-accepted 1, malformed-dot-segments-400 1, malformed-encoded-slash-400 1, options-accept-patch 2, tomcat-400-content-language 2, vary-on-404 49, xml-accept-not-ported 2.

## Change

- 2 files changed, 48 insertions(+) in `src/applications/microservices/petsearch-rs`:
  - `src/applications/microservices/petsearch-rs/src/query.rs`
  - `src/applications/microservices/petsearch-rs/src/search.rs`

## Reviews and spend

- Review findings: 1 (open 1); open: 1.
  - r-0001 nit `src/applications/microservices/petsearch-rs/src/query.rs`: availability_filter() treats a value as blank using Java String.trim() semantics (strips every char <= U+0020), so values made only of control characters (e.g. availability=%01 or %1F) count as absent and return the full unfiltered list. The spec defines blank as empty or only whitespace, so such a value should be an exact EQ filter that matches nothing. This matches how the existing filters behave and is very unlikely in practice; aligning it would mean checking for whitespace only (e.g. Character.isWhitespace-style) for availability.
- Spend: $1.75 over 4 tasks (implementer (claude-opus-5-5) 0.35, reviewer (claude-opus-5-5) 0.21, test-writer (claude-opus-5-5) 1.19).

## Notes

- Review r-0001 (nit, left open): a value made only of control characters counts as blank, as it does for every existing filter (the Java original's trim). Kept for consistency with the other parameters.
- The tests were revised once before approval, so a filter that ignores the parameter can't pass (see fork #13).
