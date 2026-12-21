// Feature: pettype filter (spec.md), the "nothing else changes" half. These are regression
// guards: they pass against today's port and must keep passing once the filter exists.
// Absent or blank pettype (empty or whitespace only) returns exactly today's response.
import { test, before } from "node:test";
import assert from "node:assert/strict";

const raw = process.env.ORACLE_BASE_URL ?? "";
if (!raw) throw new Error("Set ORACLE_BASE_URL to the service under test, e.g. http://HOST:18080");
const BASE = raw.replace(/\/+$/, "");

type Adoption = Record<string, string | number | null>;

function call(method: string, path: string): Promise<Response> {
  return fetch(BASE + path, { method, redirect: "manual" });
}

async function list(path: string): Promise<Adoption[]> {
  const res = await call("GET", path);
  const text = await res.text();
  assert.equal(res.status, 200, `status for ${path}: ${text.slice(0, 200)}`);
  assert.equal(res.headers.get("content-type"), "application/json", `content-type for ${path}`);
  const body = JSON.parse(text);
  assert.ok(Array.isArray(body), `body for ${path} is a JSON array`);
  return body as Adoption[];
}

let baseline: Adoption[] = [];

before(async () => {
  baseline = await list("/api/adoptionlist/");
  assert.equal(baseline.length, 25, "unfiltered list has the 25 latest adoptions");
});

test("blank pettype (empty or whitespace only) returns the unfiltered list", async () => {
  for (const path of [
    "/api/adoptionlist/?pettype=",
    "/api/adoptionlist/?pettype",
    "/api/adoptionlist/?pettype=%20",
    "/api/adoptionlist/?pettype=%20%20%20",
    "/api/adoptionlist/?pettype=%09",
    "/api/adoptionlist/?pettype=%0A",
    "/api/adoptionlist/?pettype=%20%09%0D%0A%20",
  ]) {
    assert.deepEqual(await list(path), baseline, path);
  }
});

test("blank pettype with other query parameters returns the unfiltered list", async () => {
  for (const path of [
    "/api/adoptionlist/?pettype=&userId=user0004",
    "/api/adoptionlist/?userId=user0004&pettype=%20&x=1",
  ]) {
    assert.deepEqual(await list(path), baseline, path);
  }
});

test("without pettype, other query parameters are still ignored", async () => {
  for (const path of [
    "/api/adoptionlist/?userId=user0004&x=1",
    "/api/adoptionlist/?type=puppy",
    "/api/adoptionlist/?petType=puppy",
    "/api/adoptionlist/?PETTYPE=kitten",
  ]) {
    assert.deepEqual(await list(path), baseline, path);
  }
});

test("redirect from /api/adoptionlist is unchanged, with or without pettype", async () => {
  for (const from of ["/api/adoptionlist", "/api/adoptionlist?pettype=puppy"]) {
    const res = await call("GET", from);
    assert.equal(res.status, 307, from);
    const loc = new URL(res.headers.get("location") ?? "", "http://placeholder");
    assert.equal(loc.pathname, "/api/adoptionlist/", from);
  }
});

test("wrong method is still 405 when pettype is given", async () => {
  for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
    const res = await call(method, "/api/adoptionlist/?pettype=puppy");
    assert.equal(res.status, 405, method);
    assert.equal(res.headers.get("allow"), "GET");
    assert.equal(res.headers.get("content-type"), "application/json");
    assert.deepEqual(await res.json(), { detail: "Method Not Allowed" });
  }
});

test("unknown paths are still 404 when pettype is given", async () => {
  for (const path of ["/api/adoptionlist/extra?pettype=puppy", "/api/?pettype=puppy", "/nope?pettype=kitten"]) {
    const res = await call("GET", path);
    assert.equal(res.status, 404, path);
    assert.equal(res.headers.get("content-type"), "application/json");
    assert.deepEqual(await res.json(), { detail: "Not Found" });
  }
});

test("other paths ignore pettype: health", async () => {
  const res = await call("GET", "/health/status?pettype=puppy");
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "application/json");
  assert.deepEqual(await res.json(), { status: "alive" });
});

// Fault runs only (the oracle's faults.sh sets ORACLE_FAULT); skipped otherwise.
const fault = process.env.ORACLE_FAULT ?? "";

test("petsearch down: a filtered request is 200 [] (failed lookups have no pettype)", {
  skip: fault !== "petsearch-down" && "needs ORACLE_FAULT=petsearch-down",
}, async () => {
  for (const v of ["puppy", "kitten", "bunny"]) {
    assert.deepEqual(await list(`/api/adoptionlist/?pettype=${v}`), [], v);
  }
});

test("postgres down: a filtered request is still 500 {detail: <string>}", {
  skip: fault !== "postgres-down" && "needs ORACLE_FAULT=postgres-down",
}, async () => {
  const res = await call("GET", "/api/adoptionlist/?pettype=puppy");
  assert.equal(res.status, 500);
  assert.equal(res.headers.get("content-type"), "application/json");
  const body = (await res.json()) as Record<string, unknown>;
  assert.deepEqual(Object.keys(body), ["detail"]);
  assert.equal(typeof body.detail, "string");
});
