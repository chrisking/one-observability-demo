// Shared helpers. Zero dependencies: Node's fetch, node:test, node:assert.
//
// The function under test is a Lambda invoked by an EventBridge rule on CodePipeline stage
// failures. The oracle invokes it through the Runtime Interface Emulator and checks both halves
// of the contract: the result, and the exact CodePipeline calls, which the fake API records.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";

function url(name: string, example: string): string {
  const raw = process.env[name] ?? "";
  if (!raw) throw new Error(`Set ${name}, e.g. ${example}`);
  return raw.replace(/\/+$/, "");
}

/** The emulator's base URL. */
export const BASE = url("ORACLE_BASE_URL", "http://HOST:18086");
/** The fake CodePipeline API (fake/server.ts), which the function must also be pointed at. */
export const FAKE = url("ORACLE_CODEPIPELINE_URL", "http://HOST:18087");

export type Json = Record<string, unknown>;
export type Call = { op: string; input: Json };

/** Invoke the function with any JSON payload; returns the parsed invocation result. */
export async function invoke(event: unknown): Promise<Json> {
  const res = await fetch(BASE + "/2015-03-31/functions/function/invocations",
    { method: "POST", body: JSON.stringify(event) });
  assert.equal(res.status, 200, "the Invoke API itself answers 200, even for function errors");
  return JSON.parse(await res.text()) as Json;
}

/** The EventBridge event the removed CDK rule matched (stage execution FAILED). */
export function failureEvent(pipeline: unknown, executionId: unknown, detail: Json = {}): Json {
  return {
    version: "0",
    id: randomUUID(),
    "detail-type": "CodePipeline Stage Execution State Change",
    source: "aws.codepipeline",
    account: "000000000000",
    time: "2026-12-22T12:00:00Z",
    region: "us-east-1",
    resources: [`arn:aws:codepipeline:us-east-1:000000000000:${pipeline}`],
    detail: { pipeline, "execution-id": executionId, stage: "build", state: "FAILED", version: 1, ...detail },
  };
}

export const stage = (stageName: string, status?: string, pipelineExecutionId: string = randomUUID()) => ({
  stageName,
  inboundTransitionState: { enabled: true },
  actionStates: [],
  ...(status && { latestExecution: { pipelineExecutionId, status } }),
});

/** Execution summaries, newest first, one per status. */
export const history = (...statuses: string[]) => statuses.map((status) => ({
  pipelineExecutionId: randomUUID(), status, startTime: 1789000000.5, lastUpdateTime: 1789000100.5,
}));

const FAILED_BUILD = [stage("Source", "Succeeded"), stage("build", "Failed")];

/** Script a fresh pipeline whose build stage failed once, with overrides. */
export async function pipeline(script: Json = {}): Promise<{ name: string; id: string }> {
  const name = "oracle-" + randomUUID();
  const res = await fetch(`${FAKE}/_fake/pipelines/${name}`, {
    method: "PUT",
    body: JSON.stringify({ stages: FAILED_BUILD, executions: history("Failed", "Succeeded"), ...script }),
  });
  assert.equal(res.status, 200);
  return { name, id: randomUUID() };
}

export async function calls(name: string): Promise<Call[]> {
  const res = await fetch(`${FAKE}/_fake/pipelines/${name}`);
  return ((await res.json()) as { calls: Call[] }).calls;
}

// The four requests, in the only order the function makes them.
export const expected = (name: string, id: string): Call[] => [
  { op: "GetPipelineExecution", input: { pipelineName: name, pipelineExecutionId: id } },
  { op: "GetPipelineState", input: { name } },
  { op: "ListPipelineExecutions", input: { pipelineName: name, maxResults: 10 } },
  { op: "RetryStageExecution", input: { pipelineName: name, pipelineExecutionId: id, stageName: "build", retryMode: "FAILED_ACTIONS" } },
];

export const retried = (name: string, id: string): Json => ({
  statusCode: 200, message: "Retry triggered successfully", pipelineName: name, executionId: id, retriedStage: "build",
});

/** A handled error: a normal result with statusCode 500, NOT a failed invocation (which would make
 * Lambda redeliver the event). The text after the prefix names Python and boto3 internals and is
 * not in the contract. */
export function assertHandledError(out: Json): void {
  assert.deepEqual(Object.keys(out).sort(), ["message", "statusCode"], JSON.stringify(out));
  assert.equal(out.statusCode, 500);
  assert.match(String(out.message), /^Failed to retry: ./s);
}
