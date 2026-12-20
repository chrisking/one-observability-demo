// Behavior when DynamoDB (LocalStack) is down, and once it is back. Run by faults.sh, which
// stops and restarts it and sets ORACLE_FAULT; skipped otherwise. How long the failure takes is
// not in the contract, as long as it is inside the function's 30 s timeout.
import { test } from "node:test";
import assert from "node:assert/strict";
import { assertFunctionError, assertSuccess, deleteItem, freshId, getItem, update } from "../lib.ts";

const fault = process.env.ORACLE_FAULT;

test("AWS down: an update fails the invocation", { skip: fault !== "aws-down" && "needs ORACLE_FAULT=aws-down" },
  async () => {
    const started = Date.now();
    assertFunctionError(await update({ petid: "001", pettype: "puppy" }));
    assert.ok(Date.now() - started < 30_000, "fails inside the 30 s timeout");
  });

test("AWS back: updates work again without restarting the function",
  { skip: fault !== "aws-back" && "needs ORACLE_FAULT=aws-back" }, async () => {
    const id = freshId();
    try {
      assertSuccess(await update({ petid: id, pettype: "puppy" }));
      assert.equal((await getItem("puppy", id))?.availability, "no");
    } finally {
      await deleteItem("puppy", id);
    }
  });
