# .foundry

Decisions and evidence written by Claude Foundry, committed so the history shows how
each one was reached. Plain text only; no secrets. Full spec:
[FOUNDRY-FORMAT.md](https://github.com/chrisking/claudefoundry/blob/main/docs/FOUNDRY-FORMAT.md).

| Path | Step | Contents |
|---|---|---|
| `foundry.toml` | init | Format version, target identity, creation time |
| `.gitignore` | init | Keeps run/ out of git |
| `run/` | runtime | Local, uncommitted run artifacts (raw logs and recordings) |
| `gate.local` | 8-10 | Executable per-target checks that foundry/bin/gate runs |
| `local/` | 5 | How Foundry runs the target on one machine (compose, seed data) |
| `local/compose.yaml` | 5 | The target's services plus LocalStack, on foundry-net |
| `survey/` | 2 | Code pass output |
| `survey/services.json` | 2 | Every service with language, size, tests, dependencies |
| `survey/services.md` | 2 | Human summary of services.json |
| `lifecycle/` | 3 | Lifecycle pass output |
| `lifecycle/map.json` | 3 | Build, test, release, environment, data map per service |
| `crawl/` | 4 | Production pass output |
| `crawl/snapshot.json` | 4 | Deployed resources tied to services (recorded by default) |
| `baseline/` | 5 | Before-measurements |
| `baseline/<svc>.json` | 5 | Latency, error rate, release cadence, resource use |
| `targets/` | 6 | Ranking output |
| `targets/ranking.json` | 6 | Risk, payoff, verifiability, cost estimate per service |
| `targets/ranking.md` | 6 | Human summary of ranking.json and the chosen target |
| `controls/` | 7 | Release controls |
| `controls/<svc>.toml` | 7 | Autonomy level, required checks, merge approver |
| `oracle/` | 8 | Behavioral oracles |
| `oracle/<svc>/` | 8 | Contract tests in a language other than the service's |
| `oracle/<svc>/MANIFEST.sha256` | 8 | Hash of every oracle file; frozen on approval |
| `tasks/` | 9 | Worker task ledger |
| `tasks/<svc>.jsonl` | 9 | One line per worker task: role, outcome, tokens, cost |
| `reviews/` | 9 | Reviewer findings |
| `reviews/<svc>.jsonl` | 9 | Every reviewer finding and how it was resolved |
| `shadow/` | 10 | Shadow traffic results |
| `shadow/<svc>/normalize.toml` | 10 | Fields that may legitimately differ |
| `shadow/<svc>/runs/<run>.json` | 10 | Summary of one replay run |
| `shadow/<svc>/mismatches.jsonl` | 10 | Every mismatch seen and its resolution |
| `evidence/` | 11 | Evidence packs |
| `evidence/<svc>.json` | 11 | Machine-readable before-and-after |
| `evidence/<svc>.md` | 11 | The evidence pack a human reviews before merge |
