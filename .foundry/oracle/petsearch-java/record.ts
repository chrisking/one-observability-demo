// Records fixtures/search.golden.json from the ORIGINAL service on the deterministic local
// seed (src/cdk/scripts/seed.json in LocalStack). Run once when writing the oracle; never on
// a port/ branch.   ORACLE_BASE_URL=http://HOST:18082 node record.ts
import { writeFileSync } from "node:fs";
import { GOLDEN_QUERIES, search } from "./lib.ts";

const golden: Record<string, unknown> = {};
for (const q of GOLDEN_QUERIES) {
  const body = await search(q);
  const again = await search(q);
  if (JSON.stringify(again) !== JSON.stringify(body)) throw new Error(`not stable: ${q}`);
  golden[q] = body;
}
writeFileSync(
  new URL("./fixtures/search.golden.json", import.meta.url),
  JSON.stringify(golden, null, 2) + "\n",
);
console.log(Object.entries(golden).map(([q, b]) => `${q || "(none)"}: ${(b as []).length}`).join("\n"));
