// Requests the function cannot handle. Each fails the invocation (API Gateway answers 502) and
// writes nothing. The error type and message are not in the contract.
import { after, test } from "node:test";
import assert from "node:assert/strict";
import {
  assertFunctionError, deleteItem, freshId, getItem, invoke, proxyEvent, putItem, seedLike, update,
} from "../lib.ts";

const made: [string, string][] = [];
after(async () => {
  for (const [t, id] of made) await deleteItem(t, id);
});

test("a body that is not JSON fails the invocation", async () => {
  assertFunctionError(await invoke(proxyEvent("petid=1&pettype=puppy")));
});

test("no body at all fails the invocation", async () => {
  assertFunctionError(await invoke(proxyEvent(null)));
});

// `num` is a fresh number per test, so the check that its string form was not written does
// not depend on what earlier runs left in the table.
for (const [name, payload] of [
  ["missing pettype", (id: string, _num: number) => ({ petid: id })],
  ["missing petid", (_id: string, _num: number) => ({ pettype: "puppy" })],
  ["empty pettype", (id: string, _num: number) => ({ petid: id, pettype: "" })],
  ["empty petid", (_id: string, _num: number) => ({ petid: "", pettype: "puppy" })],
  ["numeric petid", (_id: string, num: number) => ({ petid: num, pettype: "puppy" })],
  ["an empty object", (_id: string, _num: number) => ({})],
] as const) {
  test(`${name} fails the invocation and writes nothing`, async () => {
    const id = freshId();
    const num = 1e12 + Math.floor(Math.random() * 1e12);
    made.push(["puppy", id], ["puppy", String(num)]);
    await putItem(seedLike("puppy", id, "yes"));
    assertFunctionError(await update(payload(id, num)));
    assert.equal((await getItem("puppy", id))?.availability, "yes");
    assert.equal(await getItem("puppy", String(num)), undefined);
  });
}

test("a JSON body that is not an object fails the invocation", async () => {
  for (const body of ["null", "[]", "\"puppy\"", "42"]) {
    assertFunctionError(await invoke(proxyEvent(body)));
  }
});

test("after failures the function still serves updates", async () => {
  const id = freshId();
  made.push(["kitten", id]);
  assertFunctionError(await invoke(proxyEvent("{")));
  const out = await update({ petid: id, pettype: "kitten", petavailability: "yes" });
  assert.equal(out.statusCode, 200);
  assert.equal((await getItem("kitten", id))?.availability, "yes");
});
