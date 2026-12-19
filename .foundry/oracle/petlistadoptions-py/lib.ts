// Shared helpers. Zero dependencies: Node's fetch, node:test, node:assert.
import assert from "node:assert/strict";

const raw = process.env.ORACLE_BASE_URL ?? "";
if (!raw) throw new Error("Set ORACLE_BASE_URL to the service under test, e.g. http://HOST:18080");
export const BASE = raw.replace(/\/+$/, "");

export const ADOPTION_FIELDS = [
  "transactionid", "adoptiondate", "availability", "cuteness_rate", "petcolor", "petid",
  "pettype", "peturl", "price", "user_id", "user_name", "user_email", "name_length",
  "email_lower",
] as const;

export async function call(method: string, path: string): Promise<Response> {
  // Never follow redirects: the redirect itself is part of the contract.
  return fetch(BASE + path, { method, redirect: "manual" });
}

export async function getJson(path: string): Promise<{ res: Response; body: unknown }> {
  const res = await call("GET", path);
  const text = await res.text();
  return { res, body: text ? JSON.parse(text) : undefined };
}

export function assertJsonContentType(res: Response): void {
  assert.equal(res.headers.get("content-type"), "application/json");
}

/** Parse Prometheus text into [name, labels, value] rows. */
export function promSamples(text: string): Array<[string, Record<string, string>, number]> {
  const rows: Array<[string, Record<string, string>, number]> = [];
  for (const line of text.split("\n")) {
    if (!line || line.startsWith("#")) continue;
    const m = line.match(/^([a-zA-Z_:][\w:]*)(?:\{(.*)\})?\s+(\S+)/);
    if (!m) continue;
    const labels: Record<string, string> = {};
    for (const [, k, v] of (m[2] ?? "").matchAll(/(\w+)="((?:[^"\\]|\\.)*)"/g)) labels[k] = v;
    rows.push([m[1], labels, Number(m[3])]);
  }
  return rows;
}

export async function counter(name: string, labels: Record<string, string>): Promise<number> {
  const res = await call("GET", "/metrics");
  const rows = promSamples(await res.text());
  const hit = rows.find(
    ([n, l]) => n === name && Object.entries(labels).every(([k, v]) => l[k] === v),
  );
  return hit ? hit[2] : 0;
}
