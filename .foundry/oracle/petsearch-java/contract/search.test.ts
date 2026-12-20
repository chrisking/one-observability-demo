// GET /api/search: what petsite, petlistadoptions and payforadoption read.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  GOLDEN_QUERIES, LOCAL_TS, PET_FIELDS, type Pet, assertJsonContentType, assertRecent, call,
  getJson, search,
} from "../lib.ts";

const golden = JSON.parse(
  readFileSync(new URL("../fixtures/search.golden.json", import.meta.url), "utf8"),
) as Record<string, Pet[]>;
const ALL = golden[""];
const CDN = new URL(ALL[0].peturl).origin;
const FOLDER: Record<string, string> = { puppy: "puppies", kitten: "kittens", bunny: "bunnies" };

test("recorded responses: same pets, same order, for every recorded query", async () => {
  for (const q of GOLDEN_QUERIES) assert.deepEqual(await search(q), golden[q], q || "(none)");
});

test("each pet has exactly 7 string fields", async () => {
  for (const pet of await search("")) {
    assert.deepEqual(Object.keys(pet).sort(), [...PET_FIELDS].sort());
    for (const f of PET_FIELDS) assert.equal(typeof pet[f], "string", f);
  }
});

test("peturl is <images CDN>/<puppies|kittens|bunnies>/<image>.jpg", async () => {
  for (const pet of await search("")) {
    const m = pet.peturl.match(/^(https?:\/\/[^/]+)\/(\w+)\/([^/]+)\.jpg$/);
    assert.ok(m, pet.peturl);
    assert.equal(m[1], CDN);
    assert.equal(m[2], FOLDER[pet.pettype] ?? "kittens");
  }
});

test("no filter returns every pet; each filter keeps exactly the matching pets", async () => {
  assert.equal(ALL.length, 26);
  for (const [q, keep] of [
    ["?pettype=kitten", (p: Pet) => p.pettype === "kitten"],
    ["?petcolor=brown", (p: Pet) => p.petcolor === "brown"],
    ["?pettype=puppy&petcolor=brown", (p: Pet) => p.pettype === "puppy" && p.petcolor === "brown"],
    ["?petid=016", (p: Pet) => p.petid === "016"],
  ] as const) {
    assert.deepEqual(await search(q), ALL.filter(keep), q);
  }
});

test("pettype and petcolor are lowercased and trimmed; petid is trimmed only", async () => {
  assert.deepEqual(await search("?pettype=KiTTen"), golden["?pettype=kitten"]);
  assert.deepEqual(await search("?pettype=%20kitten%20"), golden["?pettype=kitten"]);
  assert.deepEqual(await search("?petcolor=BROWN"), golden["?petcolor=brown"]);
  assert.deepEqual(await search("?petid=%20001%20"), golden["?petid=001"]);
});

test("snake_case aliases work; the plain name wins when both are given", async () => {
  assert.deepEqual(await search("?pet_type=kitten"), golden["?pettype=kitten"]);
  assert.deepEqual(await search("?pet_color=brown"), golden["?petcolor=brown"]);
  assert.deepEqual(await search("?pet_id=001"), golden["?petid=001"]);
  assert.deepEqual(await search("?pet_type=kitten&pettype=puppy"), golden["?pettype=puppy"]);
  assert.deepEqual(await search("?pettype=&pet_type=kitten"), golden["?pettype=kitten"]);
});

test("empty or blank filters and unknown parameters are ignored", async () => {
  for (const q of ["?pettype=", "?pettype=%20%20", "?petcolor=&petid=", "?userId=u1&user_id=u2",
                   "?foo=bar"]) {
    assert.deepEqual(await search(q), ALL, q);
  }
});

test("no match is 200 []", async () => {
  assert.deepEqual(await search("?petid=999"), []);
  assert.deepEqual(await search("?petcolor=purple"), []);
  assert.deepEqual(await search("?petid=001&pettype=kitten"), []);
});

test("unknown pet type: 404 {timestamp, status, error, message, path}", async () => {
  for (const [q, shown] of [
    ["?pettype=dragon", "dragon"],
    ["?pettype=Dragon", "dragon"],
    ["?pet_type=%20cat%20", "cat"],
    ["?pettype=puppy&pettype=kitten", "puppy,kitten"], // repeated values are joined with commas
  ]) {
    const { res, body } = await getJson("/api/search" + q);
    assert.equal(res.status, 404, q);
    assertJsonContentType(res);
    const b = body as Record<string, unknown>;
    assert.deepEqual(Object.keys(b).sort(), ["error", "message", "path", "status", "timestamp"]);
    const msg = `${shown} pet type not found`;
    assert.deepEqual({ ...b, timestamp: 0 },
                     { timestamp: 0, status: 404, error: msg, message: msg, path: "/api/search" });
    assert.match(b.timestamp as string, LOCAL_TS, q);
    assertRecent(b.timestamp as string);
  }
});

test("bunny searches are delayed by at least 3 s (deliberate, for the workshop's traces)", async () => {
  const t0 = performance.now();
  assert.deepEqual(await search("?pettype=bunny"), golden["?pettype=bunny"]);
  assert.ok(performance.now() - t0 >= 2950, "bunny search returned too fast");
  const t1 = performance.now();
  await search("?pettype=puppy");
  assert.ok(performance.now() - t1 < 2500, "only bunny searches are delayed");
});

test("read-only: repeated searches return the same data", async () => {
  await search("?petid=001");
  await call("GET", "/api/search?pettype=dragon");
  assert.deepEqual(await search(""), ALL);
});
