// GET /health/status: the load balancer's health check.
import { test } from "node:test";
import assert from "node:assert/strict";
import { call } from "../lib.ts";

test("health: 200 text/plain 'Alive', with or without a trailing slash", async () => {
  for (const path of ["/health/status", "/health/status/"]) {
    const res = await call("GET", path);
    assert.equal(res.status, 200, path);
    assert.match(res.headers.get("content-type") ?? "", /^text\/plain/i);
    assert.equal(await res.text(), "Alive");
  }
});
