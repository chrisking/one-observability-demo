// The load balancer's health check (src/cdk: healthCheck '/health/status').
import { test } from "node:test";
import assert from "node:assert/strict";
import { assertJsonContentType, getJson } from "../lib.ts";

test("GET /health/status returns 200 {status: alive}", async () => {
  const { res, body } = await getJson("/health/status");
  assert.equal(res.status, 200);
  assertJsonContentType(res);
  assert.deepEqual(body, { status: "alive" });
});
