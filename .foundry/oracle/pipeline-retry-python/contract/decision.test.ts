// When the function retries the build stage, and when it does not.
import { test } from "node:test";
import assert from "node:assert/strict";
import { calls, expected, failureEvent, history, invoke, pipeline, retried, stage } from "../lib.ts";
import { randomUUID } from "node:crypto";

const skip = (message: string) => ({ statusCode: 200, message });

test("a failed build stage is retried: exact calls, order and result", async () => {
  const { name, id } = await pipeline();
  assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
  assert.deepEqual(await calls(name), expected(name, id));
});

for (const [label, stages, message] of [
  ["no stage failed", [stage("Source", "Succeeded"), stage("build", "Succeeded")], "No failed stages to retry"],
  ["the pipeline has no stages", [], "No failed stages to retry"],
  ["no stage has run yet", [stage("Source"), stage("build")], "No failed stages to retry"],
  ["build is stopped, cancelled or in progress, not failed",
    ["Stopped", "Cancelled", "InProgress"].map((s) => stage("build", s)), "No failed stages to retry"],
  ["only another stage failed", [stage("Source", "Failed"), stage("build", "Succeeded")], "Build stage did not fail"],
  // Known bug, kept on purpose (README): the deployed pipeline's stage is "Build".
  ["the failed stage is named Build (case matters)", [stage("Source", "Succeeded"), stage("Build", "Failed")], "Build stage did not fail"],
] as const) {
  test(`no retry when ${label}`, async () => {
    const { name, id } = await pipeline({ stages });
    assert.deepEqual(await invoke(failureEvent(name, id)), skip(message));
    assert.deepEqual(await calls(name), expected(name, id).slice(0, 2));
  });
}

test("with several failed stages, only build is retried", async () => {
  const { name, id } = await pipeline({
    stages: [stage("Source", "Failed"), stage("lint"), stage("build", "Failed"), stage("Deploy", "Failed")],
  });
  assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
  assert.deepEqual(await calls(name), expected(name, id));
});

for (const [label, statuses, retries] of [
  ["empty history", [], true],
  ["2 failures in a row", ["Failed", "Failed", "Succeeded"], true],
  ["2 failures and nothing older", ["Failed", "Failed"], true],
  ["3 failures in a row", ["Failed", "Failed", "Failed", "Succeeded"], false],
  ["10 failures in a row", Array(10).fill("Failed"), false],
  ["3 failures split by a success", ["Failed", "Failed", "Succeeded", "Failed"], true],
  ["a newer run in progress ahead of 3 failures", ["InProgress", "Failed", "Failed", "Failed"], true],
  ["a stopped run ahead of 3 failures", ["Stopped", "Failed", "Failed", "Failed"], true],
  ["more than one page", Array(25).fill("Succeeded"), true],
] as [string, string[], boolean][]) {
  test(`history: ${label} -> ${retries ? "retry" : "max retries reached"}`, async () => {
    const { name, id } = await pipeline({ executions: history(...statuses) });
    assert.deepEqual(await invoke(failureEvent(name, id)), retries ? retried(name, id) : skip("Max retries reached"));
    assert.deepEqual(await calls(name), expected(name, id).slice(0, retries ? 4 : 3));
  });
}

// Known bug, kept on purpose (README): the limit counts executions, not retries of one execution.
test("the same execution failing again and again is retried every time", async () => {
  const { name, id } = await pipeline();
  for (let i = 0; i < 5; i++) assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
  assert.equal((await calls(name)).filter((c) => c.op === "RetryStageExecution").length, 5);
});

test("only the pipeline and execution id are read from the event", async () => {
  const { name, id } = await pipeline();
  assert.deepEqual(await invoke(failureEvent(name, id, { stage: "Deploy", state: "SUCCEEDED" })), retried(name, id));
  assert.deepEqual(await invoke({ detail: { pipeline: name, "execution-id": id } }), retried(name, id));
});

test("the execution's own status does not matter", async () => {
  const { name, id } = await pipeline({ executionStatus: "Succeeded" });
  assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
});

test("the event's execution id is retried and reported, whatever ids the API returns", async () => {
  const { name, id } = await pipeline({ stages: [stage("build", "Failed", randomUUID())], retryExecutionId: randomUUID() });
  assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
  assert.deepEqual(await calls(name), expected(name, id));
});
