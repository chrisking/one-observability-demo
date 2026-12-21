// Feature: `availability` filter on GET /api/search (spec.md in this folder).
// Self-contained: Node's fetch, node:test and node:assert/strict only.
// The local seed gives every pet availability "yes". Before the tests run we set it to "no" on
// one kitten and one puppy, directly in DynamoDB (ORACLE_DDB_URL, table ORACLE_TABLE), and we
// restore the original values afterwards. Expected results are then derived from the service's
// own unfiltered response (the live DynamoDB scan), never hard-coded.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";

const raw = process.env.ORACLE_BASE_URL ?? "";
if (!raw) throw new Error("Set ORACLE_BASE_URL to the service under test, e.g. http://HOST:18082");
const BASE = raw.replace(/\/+$/, "");
const DDB = (process.env.ORACLE_DDB_URL ?? "").replace(/\/+$/, "");
const TABLE = process.env.ORACLE_TABLE ?? "";
if (!DDB || !TABLE) {
  throw new Error("Set ORACLE_DDB_URL and ORACLE_TABLE to the DynamoDB endpoint and the pets table");
}

type Pet = Record<
  "petid" | "availability" | "cuteness_rate" | "petcolor" | "pettype" | "price" | "peturl",
  string
>;
type Attr = Record<string, unknown>;
type Item = Record<string, Attr>;

// ---- DynamoDB JSON API (LocalStack accepts any credentials) ----

async function ddb(op: string, body: unknown): Promise<any> {
  const res = await fetch(DDB + "/", {
    method: "POST",
    headers: {
      "Content-Type": "application/x-amz-json-1.0",
      "X-Amz-Target": `DynamoDB_20120810.${op}`,
      "X-Amz-Date": new Date().toISOString().replace(/[-:]|\.\d{3}/g, ""),
      Authorization:
        "AWS4-HMAC-SHA256 Credential=test/20260101/us-east-1/dynamodb/aws4_request, " +
        "SignedHeaders=content-type;host;x-amz-date;x-amz-target, Signature=0",
    },
    body: JSON.stringify(body),
  });
  const text = await res.text();
  assert.equal(res.status, 200, `DynamoDB ${op} failed: ${text}`);
  return JSON.parse(text);
}

async function scanTable(): Promise<Item[]> {
  const items: Item[] = [];
  let start: Item | undefined;
  do {
    const r = await ddb("Scan", { TableName: TABLE, ...(start ? { ExclusiveStartKey: start } : {}) });
    items.push(...(r.Items as Item[]));
    start = r.LastEvaluatedKey;
  } while (start);
  return items;
}

const str = (item: Item, name: string): string | undefined =>
  (item[name] as { S?: string } | undefined)?.S;

/** Items this file changed: their key and original `availability` attribute (undefined if absent). */
const changed: { key: Item; original: Attr | undefined }[] = [];
/** The pets set to "no": one kitten, one puppy, sharing their colour with some "yes" pets. */
let noKitten = { petid: "", petcolor: "" };
let noPuppy = { petid: "", petcolor: "" };

before(async () => {
  const desc = await ddb("DescribeTable", { TableName: TABLE });
  const keyNames: string[] = desc.Table.KeySchema.map(
    (k: { AttributeName: string }) => k.AttributeName,
  );
  const yes = (await scanTable()).filter((i) => str(i, "availability") === "yes");
  // A pet of this type whose colour is shared with other "yes" pets, so that pettype=<type> and
  // petcolor=<colour> each keep pets of both availabilities after the change. Prefer brown.
  const pick = (type: string): Item => {
    const ofType = yes.filter((i) => str(i, "pettype") === type);
    assert.ok(ofType.length >= 2, `setup: need at least two "yes" ${type}s in ${TABLE}`);
    const shared = ofType.filter((i) =>
      yes.some((o) => o !== i && str(o, "petcolor") === str(i, "petcolor")));
    return shared.find((i) => str(i, "petcolor") === "brown") ?? shared[0] ?? ofType[0];
  };
  const kitten = pick("kitten");
  const puppy = pick("puppy");
  noKitten = { petid: str(kitten, "petid")!, petcolor: str(kitten, "petcolor")! };
  noPuppy = { petid: str(puppy, "petid")!, petcolor: str(puppy, "petcolor")! };
  for (const item of [kitten, puppy]) {
    const key: Item = Object.fromEntries(keyNames.map((k) => [k, item[k]]));
    changed.push({ key, original: item.availability });
    await ddb("UpdateItem", {
      TableName: TABLE,
      Key: key,
      UpdateExpression: "SET #a = :v",
      ExpressionAttributeNames: { "#a": "availability" },
      ExpressionAttributeValues: { ":v": { S: "no" } },
    });
  }
});

after(async () => {
  for (const { key, original } of changed.reverse()) {
    await ddb("UpdateItem", {
      TableName: TABLE,
      Key: key,
      ...(original
        ? { UpdateExpression: "SET #a = :v", ExpressionAttributeValues: { ":v": original } }
        : { UpdateExpression: "REMOVE #a" }),
      ExpressionAttributeNames: { "#a": "availability" },
    });
  }
});

// ---- the service ----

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

/** Every pet, as the service returns it with no filter (scan order). Checks the data is mixed. */
async function allPets(): Promise<Pet[]> {
  const all = await search("");
  assert.ok(all.length > 0, "the pets table must not be empty for these tests to mean anything");
  for (const { petid } of [noKitten, noPuppy]) {
    const pet = all.find((p) => p.petid === petid);
    assert.equal(pet?.availability, "no", `setup: pet ${petid} should now have availability "no"`);
  }
  return all;
}

const enc = encodeURIComponent;
const withAvailability = (all: Pet[], v: string) => all.filter((p) => p.availability === v);

/** A non-empty result strictly smaller than `of`. */
function assertProperSubset(got: Pet[], of: Pet[], label: string): void {
  assert.ok(got.length > 0, `${label}: expected some pets, got none`);
  assert.ok(got.length < of.length, `${label}: expected fewer than ${of.length} pets, got ${got.length}`);
}

test("yes and no each return a non-empty, proper subset of the unfiltered list", async () => {
  const all = await allPets();
  const yes = await search("?availability=yes");
  const no = await search("?availability=no");
  assertProperSubset(yes, all, "availability=yes");
  assertProperSubset(no, all, "availability=no");
  assert.deepEqual(yes, withAvailability(all, "yes"));
  assert.deepEqual(no, withAvailability(all, "no"));
});

test("availability keeps exactly the pets whose availability equals the value", async () => {
  const all = await allPets();
  const values = new Set(["yes", "no", ...all.map((p) => p.availability)]);
  for (const v of values) {
    assert.deepEqual(await search(`?availability=${enc(v)}`), withAvailability(all, v), v);
  }
});

test("availability is case-sensitive and compared exactly (no lowercasing, no trimming)", async () => {
  const all = await allPets();
  for (const v of ["YES", "Yes", "NO", "No", " yes", "yes ", " no ", "no "]) {
    assert.deepEqual(await search(`?availability=${enc(v)}`), withAvailability(all, v), JSON.stringify(v));
  }
});

test("availability combines with pettype, petcolor and petid (and their aliases) as AND", async () => {
  const all = await allPets();
  const color = noKitten.petcolor;
  const yesKitten = all.find((p) => p.pettype === "kitten" && p.availability === "yes")!.petid;

  // The other filter alone keeps pets of both availabilities, so only a real AND passes.
  for (const q of ["?pettype=kitten", "?pettype=puppy", `?petcolor=${enc(color)}`]) {
    const base = await search(q);
    assert.ok(base.some((p) => p.availability === "yes"), `${q} should keep some "yes" pets`);
    assert.ok(base.some((p) => p.availability === "no"), `${q} should keep some "no" pets`);
    for (const v of ["yes", "no"]) {
      const got = await search(`${q}&availability=${v}`);
      assertProperSubset(got, base, `${q}&availability=${v}`);
      assert.deepEqual(got, withAvailability(base, v), `${q}&availability=${v}`);
    }
  }

  const cases: [string, (p: Pet) => boolean][] = [];
  for (const v of ["yes", "no"]) {
    const a = (p: Pet) => p.availability === v;
    cases.push(
      [`?availability=${v}&pettype=kitten`, (p) => a(p) && p.pettype === "kitten"],
      [`?pettype=puppy&availability=${v}`, (p) => a(p) && p.pettype === "puppy"],
      [`?availability=${v}&pet_type=kitten`, (p) => a(p) && p.pettype === "kitten"],
      [`?availability=${v}&petcolor=${enc(color)}`, (p) => a(p) && p.petcolor === color],
      [`?availability=${v}&pet_color=${enc(color.toUpperCase())}`, (p) => a(p) && p.petcolor === color],
      [`?availability=${v}&petid=${noKitten.petid}`, (p) => a(p) && p.petid === noKitten.petid],
      [`?availability=${v}&pet_id=${noPuppy.petid}`, (p) => a(p) && p.petid === noPuppy.petid],
      [`?availability=${v}&petid=${yesKitten}`, (p) => a(p) && p.petid === yesKitten],
      [`?availability=${v}&pettype=puppy&petcolor=${enc(noPuppy.petcolor)}`,
        (p) => a(p) && p.pettype === "puppy" && p.petcolor === noPuppy.petcolor],
      [`?availability=${v}&petid=${noKitten.petid}&pettype=kitten`,
        (p) => a(p) && p.petid === noKitten.petid && p.pettype === "kitten"],
    );
  }
  for (const [q, keep] of cases) assert.deepEqual(await search(q), all.filter(keep), q);
});

test("a value that matches no pet gives the same response as any other empty search", async () => {
  const all = await allPets();
  const empty = await get("/api/search?petid=999"); // an existing no-match search
  assert.equal(empty.status, 200);
  assert.deepEqual(JSON.parse(empty.text), []);
  const yesKitten = all.find((p) => p.pettype === "kitten" && p.availability === "yes")!.petid;
  const queries = [
    // Each filter matches some pet on its own, but not together.
    `?availability=no&petid=${yesKitten}`,
    `?availability=yes&petid=${noKitten.petid}`,
  ];
  for (const v of ["maybe", "YES", "No", "true"]) {
    if (withAvailability(all, v).length) continue; // only values that really match nothing
    queries.push(`?availability=${enc(v)}`, `?availability=${enc(v)}&pettype=puppy`);
  }
  assert.ok(queries.length > 2, "some availability value should match no pet");
  for (const q of queries) {
    const r = await get("/api/search" + q);
    assert.equal(r.status, empty.status, q);
    assert.equal(r.type, empty.type, q);
    assert.deepEqual(JSON.parse(r.text), [], q);
  }
});

test("a repeated availability is joined with commas, so yes and no together match nothing", async () => {
  const all = await allPets();
  assert.ok(withAvailability(all, "yes").length && withAvailability(all, "no").length);
  for (const [q, joined, type] of [
    ["?availability=yes&availability=no", "yes,no", ""],
    ["?availability=no&availability=yes", "no,yes", ""],
    ["?availability=yes&availability=yes", "yes,yes", ""],
    ["?availability=no&availability=no", "no,no", ""],
    ["?availability=yes&pettype=kitten&availability=no", "yes,no", "kitten"],
  ]) {
    const expected = withAvailability(all, joined).filter((p) => !type || p.pettype === type);
    assert.deepEqual(await search(q), expected, q);
  }
});

test("absent or blank availability: the response is exactly what it is without it", async () => {
  for (const base of ["", "pettype=kitten", "pettype=puppy", "petcolor=brown",
                      "pettype=puppy&petcolor=brown", `petid=${noKitten.petid}`, "petid=016",
                      "pet_id=001", "petid=999"]) {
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
    ["?pettype=puppy", (p: Pet) => p.pettype === "puppy"],
    ["?petcolor=brown", (p: Pet) => p.petcolor === "brown"],
    ["?pettype=puppy&petcolor=brown", (p: Pet) => p.pettype === "puppy" && p.petcolor === "brown"],
    ["?petid=001", (p: Pet) => p.petid === "001"],
    [`?petid=${noKitten.petid}`, (p: Pet) => p.petid === noKitten.petid],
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
    const got = JSON.parse(r.text) as Pet[];
    assertProperSubset(got, all, `/api/search/?availability=${v}`);
    assert.deepEqual(got, withAvailability(all, v), v);
  }
});
