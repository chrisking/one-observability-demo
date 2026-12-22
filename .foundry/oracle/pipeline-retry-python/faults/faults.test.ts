// Behavior with the CodePipeline API unreachable, and once it is back. Run by faults.sh, which
// stops and restarts the fake and sets ORACLE_FAULT; skipped otherwise.
import { test } from "node:test";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { assertHandledError, failureEvent, invoke, pipeline, retried } from "../lib.ts";

const fault = process.env.ORACLE_FAULT;

test("API down: a handled error inside the 60 s timeout", { skip: fault !== "api-down" && "needs ORACLE_FAULT=api-down" },
  async () => {
    const started = Date.now();
    assertHandledError(await invoke(failureEvent("oracle-down", randomUUID())));
    assert.ok(Date.now() - started < 60_000);
  });

test("API back: works again without restarting the function", { skip: fault !== "api-back" && "needs ORACLE_FAULT=api-back" },
  async () => {
    const { name, id } = await pipeline();
    assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
  });
