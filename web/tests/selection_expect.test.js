"use strict";
// The count sent with a filter is the count on the screen: rows taken out of a
// Ctrl+A are not in it, or as many new torrents could slip in unasked.
const fs = require("fs"), path = require("path"), assert = require("assert");
const src = fs.readFileSync(path.join(__dirname, "../static/app.js"), "utf8");
const from = src.indexOf("const _selected = new Map();");
const to = src.indexOf("function _selMode(", from);
const runAt = src.indexOf("async function _runSelection(");
assert.ok(from >= 0 && to > from && runAt >= 0);
const page = new Function("fetch", "asked", `
    const API_KEY = "k", t = (s, p) => s.replace(/\\{(\\w+)\\}/g, (_, k) => p[k]), fmtInt = String;
    const hydraConfirm = async m => { asked.push(m); return true; }, hydraNotify = m => asked.push("notify " + m);
    let synced = 0; const _syncSelectAllButtons = () => { synced++; };
    const _bulkRun = async (id, label, total) => ({ id, total });
    ${src.slice(from, to)}
    ${src.slice(runAt, src.indexOf("\n}\n", runAt) + 2)}
    return { count: _selCount, payload: _selectionPayload, run: _runSelection, synced: () => synced, set: s => { _selAll = s; } };`);
const selection = () => ({ filter: "search=x", view: "hoard", count: 400,
    exclude: new Map([["a", { hash: "a" }], ["b", { hash: "b" }], ["c", { hash: "c" }]]) });
(async () => {
    const p = page(null, []);
    p.set(selection());
    assert.strictEqual(p.count(), 397);
    assert.strictEqual(p.payload().expect, 397, "expect is the count shown, not the filter's");
    p.set({ filter: "", view: "hoard", count: 3, exclude: new Map() });
    assert.strictEqual(p.payload().expect, 3, "nothing taken out: the whole filter");

    // The daemon counts without the rows taken out. Once the new number is
    // accepted, the page shows that number and sends it, and asks no more.
    const bodies = [], asked = [];
    const matching = 398;
    const q = page(async (url, o) => {
        const body = JSON.parse(o.body); bodies.push(body.selection.expect);
        const grew = matching > body.selection.expect;
        return { ok: !grew, status: grew ? 409 : 200,
            json: async () => grew ? { reason: "grew", count: matching, expected: body.selection.expect } : { job: "j", total: matching } };
    }, asked);
    q.set(selection());
    await q.run("stop", {}, "Stop");
    assert.deepStrictEqual(asked, ["The filter now matches 398 torrents, not 397. Apply to all 398?"]);
    assert.strictEqual(q.count(), 398, "the count accepted is the count shown");
    assert.strictEqual(q.synced(), 1, "on the button too");
    await q.run("start", {}, "Start");
    assert.strictEqual(asked.length, 1, "not asked twice");
    assert.deepStrictEqual(bodies, [397, 398, 398]);
    // A selection frozen before a question says so for its own filter only.
    q.set(selection());
    await q.run("remove", {}, "Remove", q.payload());
    assert.strictEqual(q.count(), 398, "the filter still selected takes the number accepted");
    q.set(selection());
    await q.run("remove", {}, "Remove", { filter: "search=y", view: "hoard", exclude: [], expect: 1 });
    assert.strictEqual(q.count(), 397, "another filter's number is not this one's");
    console.log("selection expect: ok");
})().catch(e => { console.error(e.message); process.exit(1); });
