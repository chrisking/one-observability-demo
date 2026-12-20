// What a status update returns and what it writes. Every test uses its own pet id, written by
// the test itself, and deletes it afterwards, so seed data is never touched and order does not
// matter.
import { after, test } from "node:test";
import assert from "node:assert/strict";
import {
  assertSuccess, deleteItem, freshId, getItem, invoke, proxyEvent, putItem, seedLike, update,
} from "../lib.ts";

const made: [string, string][] = [];
function track(pettype: string, petid: string): [string, string] {
  made.push([pettype, petid]);
  return [pettype, petid];
}
after(async () => {
  for (const [t, id] of made) await deleteItem(t, id);
});

test("adopting (no petavailability) sets availability to \"no\" and answers success", async () => {
  const [t, id] = track("puppy", freshId());
  await putItem(seedLike(t, id, "yes"));
  assertSuccess(await update({ petid: id, pettype: t }));
  assert.equal((await getItem(t, id))?.availability, "no");
});

test("petavailability \"yes\" sets availability to \"yes\"", async () => {
  const [t, id] = track("kitten", freshId());
  await putItem(seedLike(t, id, "no"));
  assertSuccess(await update({ petid: id, pettype: t, petavailability: "yes" }));
  assert.equal((await getItem(t, id))?.availability, "yes");
});

// The original tests whether the field is present, not its value (index.js:
// `payload.petavailability === undefined`). payforadoption-go only ever sends "yes" or leaves
// the field out (omitempty), but the presence rule is what the function does.
for (const value of ["no", "", "false", null, 0, false]) {
  test(`petavailability present as ${JSON.stringify(value)} still sets "yes"`, async () => {
    const [t, id] = track("bunny", freshId());
    await putItem(seedLike(t, id, "no"));
    assertSuccess(await update({ petid: id, pettype: t, petavailability: value }));
    assert.equal((await getItem(t, id))?.availability, "yes");
  });
}

test("only availability changes; every other attribute is left as it was", async () => {
  const [t, id] = track("puppy", freshId());
  const before = seedLike(t, id, "yes");
  await putItem(before);
  assertSuccess(await update({ petid: id, pettype: t }));
  assert.deepEqual(await getItem(t, id), { ...before, availability: "no" });
});

test("an unknown pet is created with just its key and availability (upsert)", async () => {
  const [t, id] = track("kitten", freshId());
  assert.equal(await getItem(t, id), undefined);
  assertSuccess(await update({ petid: id, pettype: t }));
  assert.deepEqual(await getItem(t, id), { pettype: t, petid: id, availability: "no" });
});

test("a pet type outside the seed's is accepted too (no validation)", async () => {
  const [t, id] = track("dragon", freshId());
  assertSuccess(await update({ petid: id, pettype: t, petavailability: "yes" }));
  assert.deepEqual(await getItem(t, id), { pettype: t, petid: id, availability: "yes" });
});

test("other fields (userid, as payforadoption-go sends) are ignored, not stored", async () => {
  const [t, id] = track("bunny", freshId());
  await putItem(seedLike(t, id, "yes"));
  assertSuccess(await update({ petid: id, pettype: t, userid: "user1", extra: { a: 1 } }));
  const item = await getItem(t, id);
  assert.equal(item?.availability, "no");
  assert.equal(item?.userid, undefined);
  assert.equal(item?.extra, undefined);
});

test("the key is exactly (pettype, petid): the same id under another type is another pet",
  async () => {
    const id = freshId();
    track("puppy", id); track("kitten", id);
    await putItem(seedLike("puppy", id, "yes"));
    await putItem(seedLike("kitten", id, "yes"));
    assertSuccess(await update({ petid: id, pettype: "kitten" }));
    assert.equal((await getItem("puppy", id))?.availability, "yes");
    assert.equal((await getItem("kitten", id))?.availability, "no");
  });

test("repeating an update gives the same result (idempotent)", async () => {
  const [t, id] = track("puppy", freshId());
  await putItem(seedLike(t, id, "yes"));
  for (let i = 0; i < 3; i++) assertSuccess(await update({ petid: id, pettype: t }));
  assert.equal((await getItem(t, id))?.availability, "no");
});

test("adopt then return: the last update wins", async () => {
  const [t, id] = track("kitten", freshId());
  await putItem(seedLike(t, id, "yes"));
  assertSuccess(await update({ petid: id, pettype: t }));
  assert.equal((await getItem(t, id))?.availability, "no");
  assertSuccess(await update({ petid: id, pettype: t, petavailability: "yes" }));
  assert.equal((await getItem(t, id))?.availability, "yes");
});

test("method and path do not matter (proxy integration sends every route to the function)",
  async () => {
    const [t, id] = track("puppy", freshId());
    await putItem(seedLike(t, id, "yes"));
    const body = JSON.stringify({ petid: id, pettype: t });
    assertSuccess(await invoke(proxyEvent(body, "POST", "/some/other/path")));
    assert.equal((await getItem(t, id))?.availability, "no");
  });

test("key values are stored exactly as sent (no trimming or case change)", async () => {
  const [t, id] = track(" Puppy ", " " + freshId().toUpperCase() + " ");
  assertSuccess(await update({ petid: id, pettype: t }));
  assert.deepEqual(await getItem(t, id), { pettype: t, petid: id, availability: "no" });
});

test("the seed row for a real pet updates like any other (and is restored)", async () => {
  // bunny 023 is the first seed row; put back what was there.
  const before = await getItem("bunny", "023");
  assert.ok(before, "seed row bunny/023 present");
  try {
    assertSuccess(await update({ petid: "023", pettype: "bunny" }));
    assert.deepEqual(await getItem("bunny", "023"), { ...before, availability: "no" });
  } finally {
    await putItem(before);
  }
});
