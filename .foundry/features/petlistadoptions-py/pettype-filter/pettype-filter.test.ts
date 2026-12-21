// Feature: GET /api/adoptionlist/?pettype=<value> filters the list (spec.md).
// Every test here fails against a service that ignores `pettype`, because the seed's
// unfiltered list mixes puppies, kittens and bunnies (asserted below as a precondition).
// The expected result is always derived from the same service's unfiltered response, so
// these tests hold for any correct implementation on the deterministic local seed.
import { test, before } from "node:test";
import assert from "node:assert/strict";

const raw = process.env.ORACLE_BASE_URL ?? "";
if (!raw) throw new Error("Set ORACLE_BASE_URL to the service under test, e.g. http://HOST:18080");
const BASE = raw.replace(/\/+$/, "");

type Adoption = Record<string, string | number | null>;

async function list(path: string): Promise<Adoption[]> {
  const res = await fetch(BASE + path, { method: "GET", redirect: "manual" });
  const text = await res.text();
  assert.equal(res.status, 200, `status for ${path}: ${text.slice(0, 200)}`);
  assert.equal(res.headers.get("content-type"), "application/json", `content-type for ${path}`);
  const body = JSON.parse(text);
  assert.ok(Array.isArray(body), `body for ${path} is a JSON array`);
  return body as Adoption[];
}

const q = (value: string) => `/api/adoptionlist/?pettype=${encodeURIComponent(value)}`;

let baseline: Adoption[] = [];

before(async () => {
  baseline = await list("/api/adoptionlist/");
  // Preconditions on the seed data, so that filtering is observable.
  assert.equal(baseline.length, 25, "unfiltered list has the 25 latest adoptions");
  const types = new Set(baseline.map((a) => a.pettype));
  for (const t of ["puppy", "kitten", "bunny"]) assert.ok(types.has(t), `seed list contains a ${t}`);
});

for (const pettype of ["puppy", "kitten", "bunny"]) {
  test(`pettype=${pettype}: exactly the ${pettype} adoptions, in today's order`, async () => {
    const expected = baseline.filter((a) => a.pettype === pettype);
    assert.ok(expected.length > 0 && expected.length < baseline.length);
    assert.deepEqual(await list(q(pettype)), expected);
  });
}

test("every pettype in the list partitions it: each filter returns its own items, nothing else", async () => {
  const types = [...new Set(baseline.map((a) => a.pettype))].filter(
    (t): t is string => typeof t === "string" && t.trim() !== "",
  );
  let total = 0;
  for (const t of types) {
    const got = await list(q(t));
    for (const item of got) assert.equal(item.pettype, t, `only ${t} in ?pettype=${t}`);
    assert.deepEqual(got, baseline.filter((a) => a.pettype === t));
    total += got.length;
  }
  assert.equal(total, baseline.length);
});

test("matching is case-sensitive: other cases match nothing (200, [])", async () => {
  for (const v of ["Puppy", "PUPPY", "puppY", "Kitten", "BUNNY"]) {
    assert.deepEqual(await list(q(v)), [], `?pettype=${v}`);
  }
});

test("matching is exact: no prefix, substring, plural or padded matches (200, [])", async () => {
  // Non-blank values are compared as given; only all-blank values mean "no filter".
  for (const v of ["pup", "uppy", "puppies", "kittens", "puppy ", " puppy", "\tkitten", "puppy,kitten"]) {
    assert.deepEqual(await list(q(v)), [], `?pettype=${JSON.stringify(v)}`);
  }
});

test("a value that matches nothing: 200 with an empty JSON list", async () => {
  for (const v of ["dog", "zzz-no-such-type", "0", "null"]) {
    const res = await fetch(BASE + q(v), { redirect: "manual" });
    assert.equal(res.status, 200, `?pettype=${v}`);
    assert.equal(res.headers.get("content-type"), "application/json");
    assert.deepEqual(JSON.parse(await res.text()), [], `?pettype=${v}`);
  }
});

test("other query parameters are still ignored when pettype is given", async () => {
  const expected = baseline.filter((a) => a.pettype === "kitten");
  for (const path of [
    "/api/adoptionlist/?pettype=kitten&userId=user0004&x=1",
    "/api/adoptionlist/?userId=user0004&pettype=kitten",
    "/api/adoptionlist/?limit=1&pettype=kitten&offset=3",
  ]) {
    assert.deepEqual(await list(path), expected, path);
  }
});

test("repeated filtered calls return the same result", async () => {
  const a = await list(q("bunny"));
  const b = await list(q("bunny"));
  assert.deepEqual(a, b);
  assert.deepEqual(a, baseline.filter((x) => x.pettype === "bunny"));
});
