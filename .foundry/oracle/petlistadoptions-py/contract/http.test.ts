// Framework-level behavior a caller can observe. Deliberately NOT in the contract:
// HEAD and OPTIONS (FastAPI answers 405; most servers answer 200), /docs, /redoc,
// /openapi.json, and the text of 5xx error details.
import { test } from "node:test";
import assert from "node:assert/strict";
import { assertJsonContentType, call } from "../lib.ts";

const ROUTES = ["/health/status", "/api/adoptionlist/"];

test("unknown path: 404 {detail: Not Found}", async () => {
  for (const path of ["/nope", "/api/adoptionlist/extra", "/api/"]) {
    const res = await call("GET", path);
    assert.equal(res.status, 404, path);
    assertJsonContentType(res);
    assert.deepEqual(await res.json(), { detail: "Not Found" });
  }
});

test("wrong method on a route: 405, Allow: GET, {detail: Method Not Allowed}", async () => {
  for (const path of ROUTES) {
    for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
      const res = await call(method, path);
      assert.equal(res.status, 405, `${method} ${path}`);
      assert.equal(res.headers.get("allow"), "GET");
      assertJsonContentType(res);
      assert.deepEqual(await res.json(), { detail: "Method Not Allowed" });
    }
  }
});

test("trailing slash mismatch: 307 redirect to the canonical path", async () => {
  for (const [from, to] of [
    ["/api/adoptionlist", "/api/adoptionlist/"],
    ["/health/status/", "/health/status"],
  ]) {
    const res = await call("GET", from);
    assert.equal(res.status, 307, from);
    const loc = new URL(res.headers.get("location") ?? "", "http://placeholder");
    assert.equal(loc.pathname, to);
  }
});
