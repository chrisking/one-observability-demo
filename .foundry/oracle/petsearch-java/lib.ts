// Shared helpers. Zero dependencies: Node's fetch, node:test, node:assert.
import assert from "node:assert/strict";

const raw = process.env.ORACLE_BASE_URL ?? "";
if (!raw) throw new Error("Set ORACLE_BASE_URL to the service under test, e.g. http://HOST:18082");
export const BASE = raw.replace(/\/+$/, "");

/** Every pet has exactly these fields, all strings. */
export const PET_FIELDS = [
  "petid", "availability", "cuteness_rate", "petcolor", "pettype", "price", "peturl",
] as const;

/** Queries recorded in fixtures/search.golden.json, in the order record.ts sends them. */
export const GOLDEN_QUERIES = [
  "",
  "?pettype=puppy",
  "?pettype=kitten",
  "?pettype=bunny",
  "?petcolor=brown",
  "?pettype=puppy&petcolor=brown",
  "?petid=001",
  "?petid=016",
] as const;

export type Pet = Record<(typeof PET_FIELDS)[number], string>;

export async function call(method: string, path: string): Promise<Response> {
  return fetch(BASE + path, { method, redirect: "manual" });
}

export async function getJson(path: string): Promise<{ res: Response; body: unknown }> {
  const res = await call("GET", path);
  const text = await res.text();
  return { res, body: text ? JSON.parse(text) : undefined };
}

export async function search(query: string): Promise<Pet[]> {
  const { res, body } = await getJson("/api/search" + query);
  assert.equal(res.status, 200, query);
  assertJsonContentType(res);
  assert.ok(Array.isArray(body), query);
  return body as Pet[];
}

export function assertJsonContentType(res: Response): void {
  // Spring writes plain "application/json"; a charset parameter would also be acceptable.
  assert.match(res.headers.get("content-type") ?? "", /^application\/json(;\s*charset=utf-8)?$/i);
}

// The two error timestamp formats the original writes (both UTC in every deployment):
// its own 404 body uses Java's LocalDateTime (no offset, up to 9 fraction digits);
// Spring's default error body uses milliseconds and +00:00.
export const LOCAL_TS = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?$/;
export const SPRING_TS = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}\+00:00$/;

/** A timestamp within two minutes of now, read as UTC. */
export function assertRecent(ts: string): void {
  const ms = Date.parse(ts.endsWith("+00:00") ? ts : ts.replace(/(\.\d{3})\d*$/, "$1") + "Z");
  assert.ok(Number.isFinite(ms), ts);
  assert.ok(Math.abs(Date.now() - ms) < 120_000, `timestamp ${ts} is not now (UTC)`);
}

/** Spring Boot's default error body: {timestamp, status, error, path}, nothing else. */
export async function assertSpringError(res: Response, status: number, error: string,
                                        path: string): Promise<void> {
  assert.equal(res.status, status);
  assertJsonContentType(res);
  const body = (await res.json()) as Record<string, unknown>;
  assert.deepEqual(Object.keys(body).sort(), ["error", "path", "status", "timestamp"]);
  assert.equal(body.status, status);
  assert.equal(body.error, error);
  assert.equal(body.path, path);
  assert.match(body.timestamp as string, SPRING_TS);
  assertRecent(body.timestamp as string);
}
