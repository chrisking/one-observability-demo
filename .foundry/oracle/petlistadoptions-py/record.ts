// Records fixtures/adoptionlist.golden.json from the ORIGINAL service running on the
// deterministic local seed. Run once when writing the oracle; never on a port/ branch.
//   ORACLE_BASE_URL=http://HOST:18080 node record.ts
import { writeFileSync } from "node:fs";
import { getJson } from "./lib.ts";

const { res, body } = await getJson("/api/adoptionlist/");
if (res.status !== 200 || !Array.isArray(body)) throw new Error(`unexpected ${res.status}`);
const again = await getJson("/api/adoptionlist/");
if (JSON.stringify(again.body) !== JSON.stringify(body)) throw new Error("response not stable");
writeFileSync(
  new URL("./fixtures/adoptionlist.golden.json", import.meta.url),
  JSON.stringify(body, null, 2) + "\n",
);
console.log(`recorded ${body.length} adoptions`);
