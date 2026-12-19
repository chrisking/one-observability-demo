// GET /api/adoptionlist/: what petsite reads (PetListAdoptionsController.cs deserializes
// a JSON array of AdoptedPet). The data comes from the deterministic seed in
// .foundry/local/, so the full response is fixed and recorded in fixtures/.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { ADOPTION_FIELDS, assertJsonContentType, getJson } from "../lib.ts";

type Adoption = Record<(typeof ADOPTION_FIELDS)[number], string | number | null>;

const golden: Adoption[] = JSON.parse(
  readFileSync(new URL("../fixtures/adoptionlist.golden.json", import.meta.url), "utf8"),
);

async function list(path = "/api/adoptionlist/"): Promise<Adoption[]> {
  const { res, body } = await getJson(path);
  assert.equal(res.status, 200);
  assertJsonContentType(res);
  assert.ok(Array.isArray(body), "body is a JSON array");
  return body as Adoption[];
}

test("returns exactly the recorded response for the seed data", async () => {
  assert.deepEqual(await list(), golden);
});

test("returns the 25 latest completed adoptions", async () => {
  // 539 completed adoptions in the seed; the query is LIMIT 25.
  assert.equal((await list()).length, 25);
});

test("every item has exactly the 14 contract fields", async () => {
  for (const item of await list()) {
    assert.deepEqual(Object.keys(item).sort(), [...ADOPTION_FIELDS].sort());
  }
});

test("field types: name_length is an integer, everything else a string", async () => {
  for (const item of await list()) {
    for (const f of ADOPTION_FIELDS) {
      if (f === "name_length") assert.ok(Number.isInteger(item[f]), `${f} integer`);
      else assert.equal(typeof item[f], "string", `${f} is a string`);
    }
  }
});

test("ordered by adoption date, newest first", async () => {
  const dates = (await list()).map((i) => Date.parse(i.adoptiondate as string));
  for (let k = 1; k < dates.length; k++) assert.ok(dates[k - 1] >= dates[k], `item ${k}`);
});

test("adoptiondate is ISO 8601 with seconds and an explicit +00:00 offset", async () => {
  // Python's datetime.isoformat() on a UTC timestamptz; microseconds only when non-zero.
  for (const item of await list()) {
    assert.match(item.adoptiondate as string, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{6})?\+00:00$/);
  }
});

test("derived user fields: name_length = length(user_name), email_lower = lower(user_email)", async () => {
  for (const item of await list()) {
    assert.equal(item.name_length, [...(item.user_name as string)].length);
    assert.equal(item.email_lower, (item.user_email as string).toLowerCase());
  }
});

test("transactionid is a UUID; peturl comes from petsearch's image CDN", async () => {
  for (const item of await list()) {
    assert.match(item.transactionid as string, /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
    assert.match(item.peturl as string, /^https:\/\/images\.petstore\.local\/[a-z]+\/[a-z0-9]+\.jpg$/);
  }
});

test("query parameters are ignored", async () => {
  // petsite once built a ?userId= URL (commented out); it must not change the result.
  assert.deepEqual(await list("/api/adoptionlist/?userId=user0004&x=1"), golden);
});

test("repeated calls return the same result (read-only)", async () => {
  const a = await list();
  const b = await list();
  assert.deepEqual(a, b);
});
