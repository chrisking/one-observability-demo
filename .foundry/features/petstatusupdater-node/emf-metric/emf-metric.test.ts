// Feature contract: an EMF metric line per successful status update (spec.md in this folder).
//
// Self-contained (node: builtins only). The function is reached as the oracle reaches it: API
// Gateway REST proxy events sent to the Lambda Invoke API of the Runtime Interface Emulator at
// ORACLE_BASE_URL. The table is read over DynamoDB's JSON protocol at ORACLE_DDB_URL. The metric
// is only visible in the function's stdout, which the emulator writes to the file named by
// ORACLE_SERVICE_LOG; tests that read it are skipped when that variable is not set.
//
// Every test sends its own pet type ("emf-<uuid>"; any pet type is accepted), so its metric
// line can be told apart from every other line in a shared log. Rows written are deleted after.
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";

// ---------------------------------------------------------------- service and table access

function url(name: string, example: string): string {
  const raw = process.env[name] ?? "";
  if (!raw) throw new Error(`Set ${name}, e.g. ${example}`);
  return raw.replace(/\/+$/, "");
}
const BASE = url("ORACLE_BASE_URL", "http://HOST:18084");
const DDB = url("ORACLE_DDB_URL", "http://HOST:14566");
const TABLE = process.env.ORACLE_TABLE ?? "petadoptions";
const LOG = process.env.ORACLE_SERVICE_LOG ?? "";
const NEEDS_LOG = { skip: LOG ? false : "needs ORACLE_SERVICE_LOG (the function's stdout)" };
const INVOKE = "/2015-03-31/functions/function/invocations";

/** An API Gateway REST proxy event for PUT /, as payforadoption-go's call arrives. */
function proxyEvent(body: string | null): object {
  return {
    resource: "/",
    path: "/",
    httpMethod: "PUT",
    headers: { "Content-Type": "application/json", Host: "example.execute-api.us-east-1.amazonaws.com" },
    multiValueHeaders: {
      "Content-Type": ["application/json"],
      Host: ["example.execute-api.us-east-1.amazonaws.com"],
    },
    queryStringParameters: null,
    multiValueQueryStringParameters: null,
    pathParameters: null,
    stageVariables: null,
    requestContext: {
      resourceId: "abc123",
      resourcePath: "/",
      httpMethod: "PUT",
      extendedRequestId: "feature-emf",
      requestTime: "21/Dec/2026:12:00:00 +0000",
      path: "/prod/",
      accountId: "000000000000",
      protocol: "HTTP/1.1",
      stage: "prod",
      domainPrefix: "example",
      requestTimeEpoch: 1797854400000,
      requestId: randomUUID(),
      identity: { sourceIp: "10.0.0.1", userAgent: "Go-http-client/1.1" },
      domainName: "example.execute-api.us-east-1.amazonaws.com",
      apiId: "example",
    },
    body,
    isBase64Encoded: false,
  };
}

async function invoke(event: object): Promise<Record<string, unknown>> {
  const res = await fetch(BASE + INVOKE, { method: "POST", body: JSON.stringify(event) });
  assert.equal(res.status, 200, "the Invoke API itself answers 200, even for function errors");
  return JSON.parse(await res.text()) as Record<string, unknown>;
}

function update(payload: unknown): Promise<Record<string, unknown>> {
  return invoke(proxyEvent(JSON.stringify(payload)));
}

/** Today's success result: {statusCode: 200, body: "success"}; empty headers and
 * isBase64Encoded false are accepted as API Gateway maps them to the same response. */
function assertSuccess(out: Record<string, unknown>): void {
  assert.equal(out.statusCode, 200, JSON.stringify(out));
  assert.equal(out.body, "success");
  for (const k of ["headers", "multiValueHeaders"]) {
    if (out[k] !== undefined && out[k] !== null) assert.deepEqual(out[k], {}, k);
  }
  if (out.isBase64Encoded !== undefined) assert.equal(out.isBase64Encoded, false);
  const known = ["statusCode", "body", "headers", "multiValueHeaders", "isBase64Encoded", "cookies"];
  for (const k of Object.keys(out)) assert.ok(known.includes(k), `unexpected key ${k}`);
  if (out.cookies !== undefined) assert.deepEqual(out.cookies, []);
}

/** Today's failure: a function error with a type and message and no proxy response. */
function assertFunctionError(out: Record<string, unknown>): void {
  assert.equal(typeof out.errorType, "string", JSON.stringify(out));
  assert.equal(typeof out.errorMessage, "string", JSON.stringify(out));
  assert.equal(out.statusCode, undefined, "a failed invocation has no proxy response");
}

async function ddb(op: string, input: object): Promise<Record<string, unknown>> {
  const res = await fetch(DDB + "/", {
    method: "POST",
    headers: {
      "Content-Type": "application/x-amz-json-1.0",
      "X-Amz-Target": "DynamoDB_20120810." + op,
      Authorization:
        "AWS4-HMAC-SHA256 Credential=test/20261221/us-east-1/dynamodb/aws4_request, " +
        "SignedHeaders=host, Signature=0",
    },
    body: JSON.stringify({ TableName: TABLE, ...input }),
  });
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(res.status, 200, `${op}: ${JSON.stringify(body)}`);
  return body;
}

type Item = Record<string, string>;

async function getItem(pettype: string, petid: string): Promise<Item | undefined> {
  const out = await ddb("GetItem", {
    Key: { pettype: { S: pettype }, petid: { S: petid } },
    ConsistentRead: true,
  });
  const item = out.Item as Record<string, { S?: string }> | undefined;
  if (!item) return undefined;
  return Object.fromEntries(Object.entries(item).map(([k, v]) => {
    assert.ok(typeof v.S === "string", `${k} is not a string attribute: ${JSON.stringify(v)}`);
    return [k, v.S];
  }));
}

async function putItem(item: Item): Promise<void> {
  await ddb("PutItem", {
    Item: Object.fromEntries(Object.entries(item).map(([k, v]) => [k, { S: v }])),
  });
}

async function deleteItem(pettype: string, petid: string): Promise<void> {
  await ddb("DeleteItem", { Key: { pettype: { S: pettype }, petid: { S: petid } } });
}

function seedLike(pettype: string, petid: string, availability: string): Item {
  return {
    pettype, petid, availability,
    cuteness_rate: "5", image: "p1", petcolor: "brown", price: "199",
    description: "feature fixture: every attribute a seed row has",
  };
}

const made: [string, string][] = [];
/** A fresh (pettype, petid) no other test or seed row uses; deleted after the file runs. */
function fresh(prefix = "emf-"): [string, string] {
  const key: [string, string] = [prefix + randomUUID(), "emf-" + randomUUID()];
  made.push(key);
  return key;
}
after(async () => {
  for (const [t, id] of made) await deleteItem(t, id);
});

// ---------------------------------------------------------------- the function's log

type Metric = Record<string, unknown>;

function logLines(): string[] {
  let text = "";
  try {
    text = readFileSync(LOG, "utf8");
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
  }
  return text.split("\n").map((l) => l.replace(/\r$/, ""));
}

/** Every log line that is, on its own, a JSON object with an "_aws" key (an EMF document). */
function emfLines(): Metric[] {
  const out: Metric[] = [];
  for (const line of logLines()) {
    const s = line.trim();
    if (!s.startsWith("{")) continue;
    let v: unknown;
    try {
      v = JSON.parse(s);
    } catch {
      continue;
    }
    if (v && typeof v === "object" && !Array.isArray(v) && "_aws" in v) out.push(v as Metric);
  }
  return out;
}

function metricsFor(pettype: string): Metric[] {
  return emfLines().filter((m) => m.PetType === pettype);
}

/** Lines that look like an attempt at the metric for this pet type but are not one whole JSON
 * object on their own line (a prefix, pretty-printing, ...). Only used in failure messages. */
function nearMisses(pettype: string): string[] {
  const needle = JSON.stringify(pettype).slice(1, -1);
  return logLines().filter((l) => (l.includes("_aws") || l.includes("PetStatusUpdates")) &&
    (l.includes(needle) || l.includes(pettype)));
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Wait until at least `n` metric lines for this pet type are in the log (or time runs out),
 * then a little longer so a duplicate would have landed too. Returns them in log order. */
async function waitForMetrics(pettype: string, n = 1, timeoutMs = 10_000): Promise<Metric[]> {
  const deadline = Date.now() + timeoutMs;
  while (metricsFor(pettype).length < n && Date.now() < deadline) await sleep(100);
  await sleep(300);
  return metricsFor(pettype);
}

/** The exact object the spec gives, for this pet type and availability. */
function expectedMetric(pettype: string, availability: "yes" | "no", timestamp: unknown): Metric {
  return {
    _aws: {
      Timestamp: timestamp,
      CloudWatchMetrics: [{
        Namespace: "PetAdoptions",
        Dimensions: [["PetType", "Availability"]],
        Metrics: [{ Name: "PetStatusUpdates", Unit: "Count" }],
      }],
    },
    PetType: pettype,
    Availability: availability,
    PetStatusUpdates: 1,
  };
}

/** Timestamp is the current time in epoch milliseconds: an integer between just before the
 * request was sent and the moment its line was read (1 s of slack for clock granularity). */
function assertTimestamp(m: Metric, sentAt: number, seenBy: number): void {
  const ts = (m._aws as Record<string, unknown> | undefined)?.Timestamp;
  assert.equal(typeof ts, "number", `Timestamp is a number: ${JSON.stringify(m)}`);
  assert.ok(Number.isInteger(ts), `Timestamp is whole milliseconds: ${ts}`);
  assert.ok((ts as number) >= sentAt - 1000 && (ts as number) <= seenBy + 1000,
    `Timestamp ${ts} is the current time in epoch ms (expected ${sentAt}..${seenBy})`);
}

/** Send one update and check its single metric line, its response and the table. */
async function updateAndCheckMetric(
  payload: Record<string, unknown>, pettype: string, petid: string, availability: "yes" | "no",
): Promise<void> {
  const sentAt = Date.now();
  assertSuccess(await update(payload));
  const found = await waitForMetrics(pettype);
  const seenBy = Date.now();
  assert.equal(found.length, 1,
    `exactly one EMF line for PetType ${JSON.stringify(pettype)}; found ${found.length}. ` +
    `Lines that mention it: ${JSON.stringify(nearMisses(pettype))}`);
  const [m] = found;
  assertTimestamp(m, sentAt, seenBy);
  const ts = (m._aws as Record<string, unknown>).Timestamp;
  assert.deepEqual(m, expectedMetric(pettype, availability, ts));
  assert.equal((await getItem(pettype, petid))?.availability, availability,
    "Availability is the value written to the table");
}

// ---------------------------------------------------------------- a metric per success

test("adopting (no petavailability) writes one EMF line with Availability \"no\"", NEEDS_LOG,
  async () => {
    const [t, id] = fresh();
    await putItem(seedLike(t, id, "yes"));
    await updateAndCheckMetric({ petid: id, pettype: t }, t, id, "no");
  });

test("petavailability \"yes\" writes one EMF line with Availability \"yes\"", NEEDS_LOG,
  async () => {
    const [t, id] = fresh();
    await putItem(seedLike(t, id, "no"));
    await updateAndCheckMetric({ petid: id, pettype: t, petavailability: "yes" }, t, id, "yes");
  });

// Availability is the value written to the table, which is "yes" whenever the field is present.
for (const value of ["no", "", null, false]) {
  test(`petavailability present as ${JSON.stringify(value)}: Availability is "yes", as written`,
    NEEDS_LOG, async () => {
      const [t, id] = fresh();
      await putItem(seedLike(t, id, "no"));
      await updateAndCheckMetric({ petid: id, pettype: t, petavailability: value }, t, id, "yes");
    });
}

test("an update that creates an unknown pet (upsert) also writes the EMF line", NEEDS_LOG,
  async () => {
    const [t, id] = fresh();
    await updateAndCheckMetric({ petid: id, pettype: t, userid: "user1" }, t, id, "no");
    assert.deepEqual(await getItem(t, id), { pettype: t, petid: id, availability: "no" });
  });

test("PetType is the request's pettype exactly, and the line stays one valid JSON object",
  NEEDS_LOG, async () => {
    // Spaces, case, a quote, a backslash and non-ASCII: kept as sent, escaped as JSON.
    const [t, id] = fresh(" Emf \"Pup\" \\ é ");
    await updateAndCheckMetric({ petid: id, pettype: t }, t, id, "no");
  });

test("each successful update writes its own line: adopt then return gives two, in order",
  NEEDS_LOG, async () => {
    const [t, id] = fresh();
    await putItem(seedLike(t, id, "yes"));
    const sentAt = Date.now();
    assertSuccess(await update({ petid: id, pettype: t }));
    assertSuccess(await update({ petid: id, pettype: t, petavailability: "yes" }));
    const found = await waitForMetrics(t, 2);
    const seenBy = Date.now();
    assert.equal(found.length, 2, `two EMF lines for two updates; found ${found.length}. ` +
      `Lines that mention it: ${JSON.stringify(nearMisses(t))}`);
    assert.deepEqual(found.map((m) => m.Availability), ["no", "yes"]);
    for (const m of found) {
      assertTimestamp(m, sentAt, seenBy);
      const ts = (m._aws as Record<string, unknown>).Timestamp;
      assert.deepEqual(m, expectedMetric(t, m.Availability as "yes" | "no", ts));
    }
    assert.equal((await getItem(t, id))?.availability, "yes");
  });

// ---------------------------------------------------------------- no metric for a failure

/** Send a request that must fail, then a successful update with its own pet type as a
 * barrier: one instance serves one invocation at a time, so once the barrier's line is in the
 * log, anything the failed request wrote is there too. Exactly one new EMF line (the
 * barrier's) must have appeared, and none for the failed request's pet type. */
async function assertNoMetricFor(failing: object, failingType?: string): Promise<void> {
  const before = emfLines().length;
  assertFunctionError(await invoke(failing));
  const [bt, bid] = fresh();
  assertSuccess(await update({ petid: bid, pettype: bt }));
  const barrier = await waitForMetrics(bt);
  assert.equal(barrier.length, 1, `the successful update after the failure writes its EMF line; ` +
    `lines that mention it: ${JSON.stringify(nearMisses(bt))}`);
  const all = emfLines();
  const added = all.slice(before);
  assert.deepEqual(added.map((m) => m.PetType), [bt],
    "the failed request wrote no EMF line; only the successful one after it did");
  if (failingType !== undefined) {
    assert.equal(all.filter((m) => m.PetType === failingType).length, 0,
      `no EMF line for the failed request's pettype ${JSON.stringify(failingType)}`);
  }
}

test("invalid body (not JSON): fails as today and writes no EMF line", NEEDS_LOG, async () => {
  const [t, id] = fresh();
  await assertNoMetricFor(proxyEvent(`{"petid":"${id}","pettype":"${t}"`), t);
  assert.equal(await getItem(t, id), undefined);
});

test("no body: fails as today and writes no EMF line", NEEDS_LOG, async () => {
  await assertNoMetricFor(proxyEvent(null));
});

for (const body of ["null", "[]", "\"puppy\"", "42"]) {
  test(`JSON body ${body} (not an object): fails as today and writes no EMF line`, NEEDS_LOG,
    async () => {
      await assertNoMetricFor(proxyEvent(body));
    });
}

test("missing petid: fails as today and writes no EMF line", NEEDS_LOG, async () => {
  const [t] = fresh();
  await assertNoMetricFor(proxyEvent(JSON.stringify({ pettype: t })), t);
});

test("missing pettype: fails as today and writes no EMF line", NEEDS_LOG, async () => {
  const [, id] = fresh();
  await assertNoMetricFor(proxyEvent(JSON.stringify({ petid: id })));
});

test("an empty object: fails as today and writes no EMF line", NEEDS_LOG, async () => {
  await assertNoMetricFor(proxyEvent("{}"));
});

// DynamoDB rejects these keys (empty strings; a number where the key schema says string), so
// the UpdateItem itself fails.
test("DynamoDB error (empty petid): fails as today and writes no EMF line", NEEDS_LOG,
  async () => {
    const [t] = fresh();
    await assertNoMetricFor(proxyEvent(JSON.stringify({ petid: "", pettype: t })), t);
  });

test("DynamoDB error (empty pettype): fails as today and writes no EMF line", NEEDS_LOG,
  async () => {
    const [, id] = fresh();
    await assertNoMetricFor(proxyEvent(JSON.stringify({ petid: id, pettype: "" })), "");
  });

test("DynamoDB error (numeric petid): fails as today and writes no EMF line", NEEDS_LOG,
  async () => {
    const [t] = fresh();
    const num = 1e12 + Math.floor(Math.random() * 1e12);
    made.push([t, String(num)]);
    await assertNoMetricFor(proxyEvent(JSON.stringify({ petid: num, pettype: t })), t);
    assert.equal(await getItem(t, String(num)), undefined);
  });

// Only meaningful with DynamoDB stopped, as the oracle's faults/faults.sh does (it sets
// ORACLE_FAULT=aws-down). No barrier is possible with the table down, so wait instead.
test("DynamoDB down: the update fails and writes no EMF line",
  { skip: !LOG ? NEEDS_LOG.skip : process.env.ORACLE_FAULT !== "aws-down" && "needs ORACLE_FAULT=aws-down" },
  async () => {
    const t = "emf-" + randomUUID();
    const before = emfLines().length;
    assertFunctionError(await update({ petid: "001", pettype: t }));
    await sleep(2000);
    assert.equal(emfLines().length, before, "no EMF line for a failed update");
    assert.equal(metricsFor(t).length, 0);
  });

// ---------------------------------------------------------------- nothing else changes
// These need no log and pass today; they guard the response and the table against the change.

test("unchanged: adopting answers success and changes only availability", async () => {
  const [t, id] = fresh();
  const before = seedLike(t, id, "yes");
  await putItem(before);
  assertSuccess(await update({ petid: id, pettype: t, userid: "user1" }));
  assert.deepEqual(await getItem(t, id), { ...before, availability: "no" });
});

test("unchanged: returning answers success and changes only availability", async () => {
  const [t, id] = fresh();
  const before = seedLike(t, id, "no");
  await putItem(before);
  assertSuccess(await update({ petid: id, pettype: t, petavailability: "yes" }));
  assert.deepEqual(await getItem(t, id), { ...before, availability: "yes" });
});

test("unchanged: an unknown pet is created with just its key and availability", async () => {
  const [t, id] = fresh();
  assertSuccess(await update({ petid: id, pettype: t }));
  assert.deepEqual(await getItem(t, id), { pettype: t, petid: id, availability: "no" });
});

test("unchanged: failing requests still fail the invocation and write nothing", async () => {
  const [t, id] = fresh();
  await putItem(seedLike(t, id, "yes"));
  for (const body of [
    "{", null, "null", "[]", JSON.stringify({ petid: id }), JSON.stringify({ pettype: t }),
    JSON.stringify({ petid: "", pettype: t }), JSON.stringify({ petid: id, pettype: "" }), "{}",
  ]) {
    assertFunctionError(await invoke(proxyEvent(body)));
  }
  assert.deepEqual(await getItem(t, id), seedLike(t, id, "yes"));
});
