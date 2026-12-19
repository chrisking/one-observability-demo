// Prometheus metrics the service defines itself (app.py). Process and runtime metrics
// (python_*, process_*) are not in the contract.
import { test } from "node:test";
import assert from "node:assert/strict";
import { call, counter } from "../lib.ts";

const REQ = "petlistadoptions_requests_total";

test("GET /metrics is Prometheus text with the service's own metric families", async () => {
  const res = await call("GET", "/metrics");
  assert.equal(res.status, 200);
  assert.match(res.headers.get("content-type") ?? "", /^text\/plain/);
  const text = await res.text();
  assert.match(text, /^# TYPE petlistadoptions_requests_total counter$/m);
  assert.match(text, /^# TYPE petlistadoptions_requests_latency_seconds histogram$/m);
});

test("each successful call counts once under endpoint+error labels", async () => {
  for (const [path, endpoint] of [
    ["/health/status", "health_check"],
    ["/api/adoptionlist/", "adoptionlist"],
  ]) {
    const labels = { endpoint, error: "false" };
    const before = await counter(REQ, labels);
    await (await call("GET", path)).text();
    const after = await counter(REQ, labels);
    // >= because other traffic may hit the service at the same time.
    assert.ok(after >= before + 1, `${endpoint}: ${before} -> ${after}`);
  }
});

test("latency histogram is recorded for the same labels", async () => {
  await (await call("GET", "/api/adoptionlist/")).text();
  assert.ok(
    (await counter("petlistadoptions_requests_latency_seconds_count", {
      endpoint: "adoptionlist",
      error: "false",
    })) >= 1,
  );
});
