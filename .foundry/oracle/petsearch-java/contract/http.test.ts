// Framework-level behavior a caller can observe. Deliberately NOT in the contract: OPTIONS,
// Spring's /error page, and whether HEAD carries a Content-Type.
import { test } from "node:test";
import assert from "node:assert/strict";
import { assertSpringError, call, search } from "../lib.ts";

test("unknown path: Spring's 404 body; paths are case-sensitive", async () => {
  for (const path of ["/nope", "/api/Search", "/api/search/extra", "/metrics", "/api"]) {
    await assertSpringError(await call("GET", path), 404, "Not Found", path);
  }
});

test("wrong method on a route: 405, Allow: GET, Spring's error body", async () => {
  for (const path of ["/api/search", "/health/status"]) {
    for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
      const res = await call(method, path);
      assert.equal(res.headers.get("allow"), "GET", `${method} ${path}`);
      await assertSpringError(res, 405, "Method Not Allowed", path);
    }
  }
});

test("a trailing slash is accepted on /api/search", async () => {
  const res = await call("GET", "/api/search/?petid=001");
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), await search("?petid=001"));
});

test("HEAD on a route: 200 with no body", async () => {
  for (const path of ["/api/search?petid=001", "/health/status"]) {
    const res = await call("HEAD", path);
    assert.equal(res.status, 200, path);
    assert.equal(await res.text(), "");
  }
});
