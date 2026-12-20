// Shared helpers. Zero dependencies: Node's fetch, node:test, node:assert.
//
// The service under test is a Lambda function behind an API Gateway REST API with proxy
// integration (LambdaRestApi, proxy: true). The oracle talks to the Lambda Invoke API that the
// Runtime Interface Emulator serves, sending the proxy events API Gateway would send, and reads
// the DynamoDB table the function writes, so it checks both halves of the contract: what the
// caller gets back and what ends up in the table.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";

function url(name: string, example: string): string {
  const raw = process.env[name] ?? "";
  if (!raw) throw new Error(`Set ${name}, e.g. ${example}`);
  return raw.replace(/\/+$/, "");
}

/** The emulator's base URL (it serves /2015-03-31/functions/function/invocations). */
export const BASE = url("ORACLE_BASE_URL", "http://HOST:18084");
/** DynamoDB endpoint holding the table the function writes (LocalStack locally). */
export const DDB = url("ORACLE_DDB_URL", "http://HOST:14566");
export const TABLE = process.env.ORACLE_TABLE ?? "petadoptions";

const INVOKE = "/2015-03-31/functions/function/invocations";

/** An API Gateway REST proxy event, shaped as the prod stage sends it for PUT / (the URL that
 * payforadoption-go stores as UpdateAdoptionURL). Only body matters to the function. */
export function proxyEvent(body: string | null, method = "PUT", path = "/"): object {
  const resource = path === "/" ? "/" : "/{proxy+}";
  return {
    resource,
    path,
    httpMethod: method,
    headers: { "Content-Type": "application/json", Host: "example.execute-api.us-east-1.amazonaws.com" },
    multiValueHeaders: {
      "Content-Type": ["application/json"],
      Host: ["example.execute-api.us-east-1.amazonaws.com"],
    },
    queryStringParameters: null,
    multiValueQueryStringParameters: null,
    pathParameters: path === "/" ? null : { proxy: path.slice(1) },
    stageVariables: null,
    requestContext: {
      resourceId: "abc123",
      resourcePath: resource,
      httpMethod: method,
      extendedRequestId: "oracle",
      requestTime: "20/Dec/2026:12:00:00 +0000",
      path: "/prod" + path,
      accountId: "000000000000",
      protocol: "HTTP/1.1",
      stage: "prod",
      domainPrefix: "example",
      requestTimeEpoch: 1797768000000,
      requestId: randomUUID(),
      identity: { sourceIp: "10.0.0.1", userAgent: "Go-http-client/1.1" },
      domainName: "example.execute-api.us-east-1.amazonaws.com",
      apiId: "example",
    },
    body,
    isBase64Encoded: false,
  };
}

/** Invoke the function with an event; returns the parsed invocation result. */
export async function invoke(event: object): Promise<Record<string, unknown>> {
  const res = await fetch(BASE + INVOKE, { method: "POST", body: JSON.stringify(event) });
  assert.equal(res.status, 200, "the Invoke API itself answers 200, even for function errors");
  const text = await res.text();
  return JSON.parse(text) as Record<string, unknown>;
}

/** Invoke with a JSON payload as the request body, as payforadoption-go sends it. */
export async function update(payload: unknown): Promise<Record<string, unknown>> {
  return invoke(proxyEvent(JSON.stringify(payload)));
}

/** The success result. API Gateway maps it to HTTP 200 with body "success"; empty headers and
 * isBase64Encoded false map to the same response as leaving them out, so either is accepted. */
export function assertSuccess(out: Record<string, unknown>): void {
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

/** A function error: the runtime reports errorType and errorMessage and there is no proxy
 * response, which API Gateway turns into a 502. The type and message text are not part of the
 * contract (they name Node and SDK internals). */
export function assertFunctionError(out: Record<string, unknown>): void {
  assert.equal(typeof out.errorType, "string", JSON.stringify(out));
  assert.equal(typeof out.errorMessage, "string", JSON.stringify(out));
  assert.equal(out.statusCode, undefined, "a failed invocation has no proxy response");
}

// --- DynamoDB, over its JSON protocol. LocalStack does not check signatures, so a fixed
// placeholder Authorization header names the region and service without any credential.
async function ddb(op: string, input: object): Promise<Record<string, unknown>> {
  const res = await fetch(DDB + "/", {
    method: "POST",
    headers: {
      "Content-Type": "application/x-amz-json-1.0",
      "X-Amz-Target": "DynamoDB_20120810." + op,
      Authorization:
        "AWS4-HMAC-SHA256 Credential=test/20261220/us-east-1/dynamodb/aws4_request, " +
        "SignedHeaders=host, Signature=0",
    },
    body: JSON.stringify({ TableName: TABLE, ...input }),
  });
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(res.status, 200, `${op}: ${JSON.stringify(body)}`);
  return body;
}

export type Item = Record<string, string>;

/** Read an item as plain strings (every attribute in this table is a string). */
export async function getItem(pettype: string, petid: string): Promise<Item | undefined> {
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

export async function putItem(item: Item): Promise<void> {
  await ddb("PutItem", {
    Item: Object.fromEntries(Object.entries(item).map(([k, v]) => [k, { S: v }])),
  });
}

export async function deleteItem(pettype: string, petid: string): Promise<void> {
  await ddb("DeleteItem", { Key: { pettype: { S: pettype }, petid: { S: petid } } });
}

/** A pet id no seed row uses, so tests never touch shared data. */
export function freshId(): string {
  return "oracle-" + randomUUID();
}

/** A full pet row like the seed's, for tests that check what an update leaves alone. */
export function seedLike(pettype: string, petid: string, availability: string): Item {
  return {
    pettype, petid, availability,
    cuteness_rate: "5", image: "p1", petcolor: "brown", price: "199",
    description: "oracle fixture: every attribute a seed row has",
  };
}
