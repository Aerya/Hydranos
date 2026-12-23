// Deleting files always asks first, from the first torrent on; removing a
// torrent and keeping its files asks for a large selection only. Run with:
// node web/tests/remove_files_confirm.test.js (from the repository root).
"use strict";
const fs = require("fs");
const path = require("path");
const assert = require("assert");
const web = path.join(__dirname, "..");
const src = fs.readFileSync(path.join(web, "static", "app.js"), "utf8");
const limit = Number(/^const BULK_CONFIRM_THRESHOLD = (\d+);$/m.exec(src)[1]);
const at = src.indexOf("async function _removeSelected(");
assert.ok(at > 0, "_removeSelected");
const body = src.slice(at, src.indexOf("\n}\n", at) + 2);

async function run(n, deleteFiles, answer) {
    const asked = [], sent = [], nop = () => {};
    const t = (s, v = {}) => s.replace(/\{(\w+)\}/g, (_, k) => v[k]);
    const names = {
        BULK_CONFIRM_THRESHOLD: limit, t, fmtInt: String,
        tp: (k, one, other, v) => t(k === 1 ? one : other, { n: k, ...v }),
        _hideCtxMenu: nop, _selCount: () => n, _selectionPayload: () => "the selection",
        _selected: new Map(), _selHash: v => v,
        hydraConfirm: async (...a) => { asked.push(a); return answer; },
        _runSelection: async (action, params, _label, sel) => { sent.push([action, params, sel]); return null; },
        _clearSelection: nop, _updateRowHighlights: nop,
    };
    await new Function(...Object.keys(names), `${body}\nreturn _removeSelected;`)(...Object.values(names))(deleteFiles);
    return { asked, sent };
}

(async () => {
    for (const n of [1, 2, limit, limit + 1]) {
        const no = await run(n, true, false);
        assert.strictEqual(no.asked.length, 1, `${n}: files are deleted without a question`);
        assert.deepStrictEqual(no.sent, [], `${n}: refused, and sent`);
        assert.ok(no.asked[0][0].includes(String(n)) && /files/.test(no.asked[0][0]), no.asked[0][0]);
        assert.strictEqual(no.asked[0][3], true, "shown as a deletion");
        const yes = await run(n, true, true);
        assert.deepStrictEqual(yes.sent, [["remove", { delete_files: true }, "the selection"]]);
    }
    for (const n of [1, limit]) {
        const kept = await run(n, false, false);
        assert.strictEqual(kept.asked.length, 0, `${n}: keeping the files asks nothing`);
        assert.deepStrictEqual(kept.sent, [["remove", { delete_files: false }, "the selection"]]);
    }
    assert.strictEqual((await run(limit + 1, false, false)).asked.length, 1);

    // The question is asked in every language of the interface.
    const dir = path.join(web, "static", "i18n");
    for (const f of fs.readdirSync(dir).filter(f => f.endsWith(".json"))) {
        const said = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
        for (const k of ["Remove {n} torrent and delete its files?", "Remove {n} torrents and delete their files?"]) {
            assert.ok((said[k] || "").includes("{n}"), `${f}: ${k}`);
        }
    }
    console.log("remove files confirm: OK");
})().catch(e => { console.error(e); process.exit(1); });
