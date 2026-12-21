// Feature: `availability` filter on GET /api/search (spec.md in this folder).
// Self-contained: Node's fetch, node:test and node:assert/strict only.
// Expected results are derived from the service's own unfiltered response (the live DynamoDB
// scan), never hard-coded, so they hold for whatever data the table is seeded with.
import { test } from "node:test";
import assert from "node:assert/strict";

const raw = process.env.ORACLE_BASE_URL ?? "";
if (!raw) throw new Error("Set ORACLE_BASE_URL to the service under test, e.g. http://HOST:18082");
const BASE = raw.replace(/\/+$/, "");

type Pet = Record<
  "petid" | "availability" | "cuteness_rate" | "petcolor" | "pettype" | "price" | "peturl",
  string
>;

async function get(path: string): Promise<{ status: number; type: string; text: string }> {
  const res = await fetch(BASE + path, { redirect: "manual" });
  return { status: res.status, type: res.headers.get("content-type") ?? "", text: await res.text() };
}

async function search(query: string): Promise<Pet[]> {
  const r = await get("/api/search" + query);
  assert.equal(r.status, 200, query);
  assert.match(r.type, /^application\/json(;\s*charset=utf-8)?$/i, query);
  const body = JSON.parse(r.text);
  assert.ok(Array.isArray(body), query);
  return body as Pet[];
}

/** Every pet, as the service returns it today with no filter (scan order). */
async function allPets(): Promise<Pet[]> {
  const all = await search("");
  assert.ok(all.length > 0, "the pets table must not be empty for these tests to mean anything");
  return all;
}

const enc = encodeURIComponent;
const withAvailability = (all: Pet[], v: string) => all.filter((p) => p.availability === v);

test("availability keeps exactly the pets whose availability equals the value", async () => {
  const all = await allPets();
  const values = new Set(["yes", "no", ...all.map((p) => p.availability)]);
  for (const v of values) {
    assert.deepEqual(await search(`?availability=${enc(v)}`), withAvailability(all, v), v);
  }
});

test("availability is case-sensitive and compared exactly (no lowercasing, no trimming)", async () => {
  const all = await allPets();
  for (const v of ["YES", "Yes", "NO", "No", " yes", "yes ", " no "]) {
    assert.deepEqual(await search(`?availability=${enc(v)}`), withAvailability(all, v), JSON.stringify(v));
  }
});

test("availability combines with pettype, petcolor and petid (and their aliases) as AND", async () => {
  const all = await allPets();
  const cases: [string, (p: Pet) => boolean][] = [];
  for (const v of ["yes", "no"]) {
    const a = (p: Pet) => p.availability === v;
    cases.push(
      [`?availability=${v}&pettype=kitten`, (p) => a(p) && p.pettype === "kitten"],
      [`?pettype=puppy&availability=${v}`, (p) => a(p) && p.pettype === "puppy"],
      [`?availability=${v}&pet_type=kitten`, (p) => a(p) && p.pettype === "kitten"],
      [`?availability=${v}&petcolor=brown`, (p) => a(p) && p.petcolor === "brown"],
      [`?availability=${v}&pet_color=BROWN`, (p) => a(p) && p.petcolor === "brown"],
      [`?availability=${v}&petid=001`, (p) => a(p) && p.petid === "001"],
      [`?availability=${v}&pet_id=016`, (p) => a(p) && p.petid === "016"],
      [`?availability=${v}&pettype=puppy&petcolor=brown`,
        (p) => a(p) && p.pettype === "puppy" && p.petcolor === "brown"],
      [`?availability=${v}&petid=001&pettype=kitten`,
        (p) => a(p) && p.petid === "001" && p.pettype === "kitten"],
    );
  }
  for (const [q, keep] of cases) assert.deepEqual(await search(q), all.filter(keep), q);
});

test("a value that matches no pet gives the same response as any other empty search", async () => {
  const all = await allPets();
  const empty = await get("/api/search?petid=999"); // an existing no-match search
  assert.equal(empty.status, 200);
  assert.deepEqual(JSON.parse(empty.text), []);
  for (const v of ["no", "maybe", "YES"]) {
    if (withAvailability(all, v).length) continue; // only values that really match nothing
    for (const q of [`?availability=${enc(v)}`, `?availability=${enc(v)}&pettype=puppy`]) {
      const r = await get("/api/search" + q);
      assert.equal(r.status, empty.status, q);
      assert.equal(r.type, empty.type, q);
      assert.deepEqual(JSON.parse(r.text), [], q);
    }
  }
});

test("a repeated availability is joined with commas, so yes and no together match nothing", async () => {
  const all = await allPets();
  for (const [q, joined] of [
    ["?availability=yes&availability=no", "yes,no"],
    ["?availability=no&availability=yes", "no,yes"],
    ["?availability=yes&availability=yes", "yes,yes"],
  ]) {
    assert.deepEqual(await search(q), withAvailability(all, joined), q);
  }
});

test("absent or blank availability: the response is exactly what it is without it", async () => {
  for (const base of ["", "pettype=kitten", "petcolor=brown", "pettype=puppy&petcolor=brown",
                      "petid=016", "pet_id=001", "petid=999"]) {
    const plain = await get("/api/search" + (base ? `?${base}` : ""));
    for (const blank of ["", "%20", "%20%20%20", "%09", "%20%09%20"]) {
      const q = `?${base ? base + "&" : ""}availability=${blank}`;
      const r = await get("/api/search" + q);
      assert.equal(r.status, plain.status, q);
      assert.equal(r.type, plain.type, q);
      assert.deepEqual(JSON.parse(r.text), JSON.parse(plain.text), q);
    }
  }
});

test("requests without availability are unchanged: each existing filter keeps its pets", async () => {
  const all = await allPets();
  for (const [q, keep] of [
    ["?pettype=kitten", (p: Pet) => p.pettype === "kitten"],
    ["?petcolor=brown", (p: Pet) => p.petcolor === "brown"],
    ["?pettype=puppy&petcolor=brown", (p: Pet) => p.pettype === "puppy" && p.petcolor === "brown"],
    ["?petid=001", (p: Pet) => p.petid === "001"],
    ["?foo=bar", () => true],
    ["?Availability=no", () => true], // parameter names are case-sensitive; this is unknown
    ["?available=no", () => true],
  ] as const) {
    assert.deepEqual(await search(q), all.filter(keep), q);
  }
});

test("an unknown pet type is still a 404 with the same error body when availability is given", async () => {
  for (const q of ["?pettype=dragon&availability=yes", "?availability=no&pettype=dragon",
                   "?pettype=dragon&availability=%20"]) {
    const r = await get("/api/search" + q);
    assert.equal(r.status, 404, q);
    assert.match(r.type, /^application\/json(;\s*charset=utf-8)?$/i, q);
    const b = JSON.parse(r.text) as Record<string, unknown>;
    assert.deepEqual(Object.keys(b).sort(), ["error", "message", "path", "status", "timestamp"], q);
    const msg = "dragon pet type not found";
    assert.deepEqual({ ...b, timestamp: 0 },
                     { timestamp: 0, status: 404, error: msg, message: msg, path: "/api/search" }, q);
  }
});

test("availability also applies on /api/search/ (trailing slash still accepted)", async () => {
  const all = await allPets();
  for (const v of ["yes", "no"]) {
    const r = await get(`/api/search/?availability=${v}`);
    assert.equal(r.status, 200, v);
    assert.deepEqual(JSON.parse(r.text), withAvailability(all, v), v);
  }
});
