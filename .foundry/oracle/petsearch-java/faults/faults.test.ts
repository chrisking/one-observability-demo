// Behavior when LocalStack (DynamoDB and SSM) is down. Run by faults.sh, which stops it and
// sets ORACLE_FAULT; skipped otherwise. How long the failure takes is not in the contract (the
// original retries for 8-43 s before giving up; failing sooner is fine).
import { test } from "node:test";
import assert from "node:assert/strict";
import { assertSpringError, call, getJson } from "../lib.ts";

const down = process.env.ORACLE_FAULT === "aws-down";
const skip = !down && "needs ORACLE_FAULT=aws-down";

test("AWS down: /api/search is 500 with Spring's error body", { skip }, async () => {
  for (const q of ["?petid=001", ""]) {
    await assertSpringError(await call("GET", "/api/search" + q), 500, "Internal Server Error",
                            "/api/search");
  }
});

test("AWS down: an unknown pet type is still a 404 (checked before any AWS call)", { skip },
  async () => {
    const { res, body } = await getJson("/api/search?pettype=dragon");
    assert.equal(res.status, 404);
    assert.equal((body as { message: string }).message, "dragon pet type not found");
  });

test("AWS down: health stays 200", { skip }, async () => {
  const res = await call("GET", "/health/status");
  assert.equal(res.status, 200);
  assert.equal(await res.text(), "Alive");
});
