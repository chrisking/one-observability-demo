// Behavior when a dependency is down. Run by faults.sh, which stops the dependency and
// sets ORACLE_FAULT; skipped otherwise.
import { test } from "node:test";
import assert from "node:assert/strict";
import { assertJsonContentType, call, counter, getJson } from "../lib.ts";

const fault = process.env.ORACLE_FAULT ?? "";

test("petsearch down: 200 with an empty list (each failed lookup drops its adoption)", {
  skip: fault !== "petsearch-down" && "needs ORACLE_FAULT=petsearch-down",
}, async () => {
  const { res, body } = await getJson("/api/adoptionlist/");
  assert.equal(res.status, 200);
  assertJsonContentType(res);
  assert.deepEqual(body, []);
});

test("postgres down: 500 {detail: <string>}, counted with error=true", {
  skip: fault !== "postgres-down" && "needs ORACLE_FAULT=postgres-down",
}, async () => {
  const labels = { endpoint: "adoptionlist", error: "true" };
  const before = await counter("petlistadoptions_requests_total", labels);
  const { res, body } = await getJson("/api/adoptionlist/");
  assert.equal(res.status, 500);
  assertJsonContentType(res);
  assert.deepEqual(Object.keys(body as object), ["detail"]);
  assert.equal(typeof (body as { detail: unknown }).detail, "string"); // text not in contract
  assert.ok((await counter("petlistadoptions_requests_total", labels)) >= before + 1);
});

test("health stays 200 while dependencies are down", {
  skip: !fault && "needs ORACLE_FAULT",
}, async () => {
  const res = await call("GET", "/health/status");
  assert.equal(res.status, 200);
});
