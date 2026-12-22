// Bad events and CodePipeline errors. All are handled: statusCode 500, never a failed invocation.
import { test } from "node:test";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { assertHandledError, calls, expected, failureEvent, invoke, pipeline, retried } from "../lib.ts";

for (const [label, event] of [
  ["null", null], ["a list", []], ["a string", "x"], ["a number", 7], ["an empty object", {}],
  ["a null detail", { detail: null }], ["an empty detail", { detail: {} }],
  ["no pipeline", { detail: { "execution-id": randomUUID() } }],
] as [string, unknown][]) {
  test(`a malformed event is a handled error: ${label}`, async () => assertHandledError(await invoke(event)));
}

for (const [label, change] of [
  ["missing", { "execution-id": undefined }], ["null", { "execution-id": null }], ["a number", { "execution-id": 5 }],
] as const) {
  test(`an execution id that is ${label} is a handled error, with no calls`, async () => {
    const { name, id } = await pipeline();
    assertHandledError(await invoke(failureEvent(name, id, change)));
    assert.deepEqual(await calls(name), []);
  });
}

test("a pipeline name that is not a string is a handled error", async () => {
  for (const bad of [null, 5, {}]) assertHandledError(await invoke(failureEvent(bad, randomUUID())));
});

test("an unknown pipeline is a handled error", async () => {
  assertHandledError(await invoke(failureEvent("oracle-none-" + randomUUID(), randomUUID())));
});

["GetPipelineExecution", "GetPipelineState", "ListPipelineExecutions", "RetryStageExecution"].forEach((op, i) => {
  test(`${op} refused: handled error, tried once, nothing after it`, async () => {
    const { name, id } = await pipeline({ failures: { [op]: { type: "AccessDeniedException" } } });
    assertHandledError(await invoke(failureEvent(name, id)));
    assert.deepEqual(await calls(name), expected(name, id).slice(0, i + 1));
  });
});

for (const type of ["StageNotRetryableException", "NotLatestPipelineExecutionException", "ConflictException"]) {
  test(`${type} from the retry is a handled error, tried once`, async () => {
    const status = type === "ConflictException" ? 409 : 400;
    const { name, id } = await pipeline({ failures: { RetryStageExecution: { type, status } } });
    assertHandledError(await invoke(failureEvent(name, id)));
    assert.deepEqual(await calls(name), expected(name, id));
  });
}

for (const [type, status] of [["ThrottlingException", 400], ["InternalFailure", 500]] as const) {
  test(`one ${type} on a read is retried by the SDK and the function succeeds`, async () => {
    const { name, id } = await pipeline({ failures: { GetPipelineState: { type, status, times: 1 } } });
    assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
    const [exec, state, list, retry] = expected(name, id);
    assert.deepEqual(await calls(name), [exec, state, state, list, retry]);
  });
}

test("after errors the function still serves", async () => {
  assertHandledError(await invoke({}));
  const { name, id } = await pipeline();
  assert.deepEqual(await invoke(failureEvent(name, id)), retried(name, id));
});
