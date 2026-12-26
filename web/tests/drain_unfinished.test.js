// Downloads the drain leaves alone are not said to owe seeding time. Run with:
// node web/tests/drain_unfinished.test.js (from the repository root).
"use strict";
const fs = require("fs");
const path = require("path");
const assert = require("assert");
const src = fs.readFileSync(path.join(__dirname, "..", "static", "app.js"), "utf8");
const cut = name => {
    const at = src.indexOf(`function ${name}(`);
    assert.ok(at > 0, name);
    return src.slice(src.lastIndexOf("\n", at) + 1, src.indexOf("\n}\n", at) + 2);
};
const t = (s, v = {}) => s.replace(/\{(\w+)\}/g, (_, k) => v[k]);
const OWED = /owes? seeding time/, UNFINISHED = /unfinished/;

(async () => {
    const badge = async rows => {
        let dot = null;
        const el = {
            querySelector: () => dot,
            appendChild: d => { dot = d; d.remove = () => { dot = null; }; },
        };
        const document = {
            querySelector: () => el,
            createElement: () => ({ style: {} }),
        };
        await new Function("document", "api", "t", "_rpHistOpen", `
            const RACE_STUCK_WINDOW_S = 86400;
            ${cut("_updateRaceBadge")}
            return _updateRaceBadge;`)(document, async () => rows, t, new Set())();
        return dot;
    };
    const now = Date.now() / 1000;
    const row = (o, ago = 60) => ({ volume: "/race", timestamp: now - ago, stuck: 0, unfinished: 0, ...o });

    let dot = await badge([row({ unfinished: 2 })]);
    assert.strictEqual(dot.textContent, "2");
    assert.ok(UNFINISHED.test(dot.title) && !OWED.test(dot.title), dot.title);
    dot = await badge([row({ stuck: 3 })]);
    assert.strictEqual(dot.textContent, "3");
    assert.ok(OWED.test(dot.title) && !UNFINISHED.test(dot.title), dot.title);
    dot = await badge([row({ stuck: 3, unfinished: 2 })]);
    assert.strictEqual(dot.textContent, "5");
    assert.ok(/^2 unfinished/.test(dot.title) && /3 torrent/.test(dot.title), dot.title);
    assert.strictEqual(await badge([row({}), row({ unfinished: 2 }, 600)]), null, "over");

    const msg = new Function("t", "formatBytes", `${cut("_rpDrainMsg")} return _rpDrainMsg;`)(t, n => n + " B");
    let m = msg({ status: "no_drain_needed", stuck: 0, unfinished: 4 });
    assert.ok(/4 unfinished/.test(m) && !OWED.test(m), m);
    m = msg({ status: "ok", deleted: 1, stuck: 0, unfinished: 4, freed_bytes: 5 });
    assert.ok(/1 deleted.*4 unfinished/.test(m) && !OWED.test(m), m);
    m = msg({ status: "ok", deleted: 1, stuck: 2, unfinished: 0, freed_bytes: 5 });
    assert.ok(OWED.test(m) && !UNFINISHED.test(m), m);
    console.log("drain_unfinished: ok");
})().catch(e => { console.error(e.message); process.exit(1); });
