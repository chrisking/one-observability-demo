// A scripted stand-in for the CodePipeline API (AWS JSON 1.1), with zero dependencies.
// LocalStack is not used: the contract needs exact failure histories, injected AWS errors and a
// record of every call. State is per pipeline name, so tests never see each other's data.
//
//   PUT    /_fake/pipelines/<name>   script a pipeline (see Script)
//   GET    /_fake/pipelines/<name>   {calls: [{op, input}]} in arrival order
//   DELETE /_fake/pipelines/<name>
//   GET    /_fake/health
//   POST   /                         the AWS API, by X-Amz-Target
import { readFileSync } from "node:fs";
import { createServer } from "node:http";

type Failure = { type: string; message?: string; status?: number; times?: number };
type Script = {
  executionStatus?: string;                       // GetPipelineExecution
  stages?: object[];                              // GetPipelineState stageStates, verbatim
  executions?: object[];                          // ListPipelineExecutions summaries, newest first
  retryExecutionId?: string;                      // RetryStageExecution result (default: the input's)
  failures?: Record<string, Failure>;             // per operation; `times` omitted = always
};
type Entry = { script: Script; calls: { op: string; input: unknown }[] };

const pipelines = new Map<string, Entry>();
// Fixed pipelines for the baseline's events (.foundry/baseline/pipeline-retry-python.events.json).
const seeds = JSON.parse(readFileSync(new URL("./baseline.json", import.meta.url), "utf8")) as Record<string, Script>;
for (const [name, script] of Object.entries(seeds)) pipelines.set(name, { script, calls: [] });

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

class AwsError extends Error {
  type: string;
  status: number;
  constructor(type: string, message: string, status = 400) {
    super(message);
    this.type = type;
    this.status = status;
  }
}

function answer(op: string, input: Record<string, any>): object {
  const name = op === "GetPipelineState" ? input.name : input.pipelineName;
  const entry = pipelines.get(name);
  if (!entry) throw new AwsError("PipelineNotFoundException", `no pipeline ${name}`);
  entry.calls.push({ op, input });
  const { script } = entry;
  const f = script.failures?.[op];
  if (f && (f.times === undefined || f.times-- > 0)) {
    throw new AwsError(f.type, f.message ?? `injected ${f.type}`, f.status);
  }
  const id = input.pipelineExecutionId;
  if (id !== undefined && !UUID.test(id)) throw new AwsError("ValidationException", "bad pipelineExecutionId");
  switch (op) {
    case "GetPipelineExecution":
      return { pipelineExecution: { pipelineName: name, pipelineVersion: 1, pipelineExecutionId: id,
        status: script.executionStatus ?? "Failed", artifactRevisions: [] } };
    case "GetPipelineState":
      return { pipelineName: name, pipelineVersion: 1, stageStates: script.stages ?? [],
        created: 1789000000.5, updated: 1789000000.5 };
    case "ListPipelineExecutions": {
      const all = script.executions ?? [];
      const from = Number(input.nextToken ?? 0), to = from + (input.maxResults ?? 100);
      return { pipelineExecutionSummaries: all.slice(from, to), ...(to < all.length && { nextToken: String(to) }) };
    }
    case "RetryStageExecution": {
      if (!["FAILED_ACTIONS", "ALL_ACTIONS"].includes(input.retryMode)) throw new AwsError("ValidationException", "bad retryMode");
      const stage = (script.stages ?? []).find((s: any) => s.stageName === input.stageName) as any;
      if (!stage) throw new AwsError("StageNotFoundException", `no stage ${input.stageName}`);
      return { pipelineExecutionId: script.retryExecutionId ?? id };
    }
  }
  throw new AwsError("UnknownOperationException", op);
}

createServer(async (req, res) => {
  const send = (status: number, body: object, headers = {}) => {
    res.writeHead(status, { "Content-Type": "application/x-amz-json-1.1", ...headers });
    res.end(JSON.stringify(body));
  };
  try {
    let text = "";
    for await (const chunk of req) text += chunk;
    const control = /^\/_fake\/pipelines\/([^/]+)$/.exec(req.url ?? "");
    if (req.url === "/_fake/health") return send(200, { ok: true });
    if (control) {
      const name = decodeURIComponent(control[1]);
      if (req.method === "PUT") pipelines.set(name, { script: JSON.parse(text), calls: [] });
      if (req.method === "DELETE") pipelines.delete(name);
      return send(200, { calls: pipelines.get(name)?.calls ?? [] });
    }
    const op = String(req.headers["x-amz-target"] ?? "").replace(/^CodePipeline_20150709\./, "");
    return send(200, answer(op, JSON.parse(text || "{}")));
  } catch (e) {
    const err = e instanceof AwsError ? e : new AwsError("InternalFailure", String(e), 500);
    return send(err.status, { __type: err.type, message: err.message }, { "x-amzn-ErrorType": err.type });
  }
}).listen(8080, () => console.log("fake CodePipeline on :8080"));
process.on("SIGTERM", () => process.exit(0));
