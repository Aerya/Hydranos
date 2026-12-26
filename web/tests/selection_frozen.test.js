"use strict";
// An action applies to the selection the operator was shown. A Ctrl+A whose
// count arrives late does not replace a selection made since, and an action
// that asks something first acts on what was selected when it asked.
const fs = require("fs"), path = require("path"), assert = require("assert");
const src = fs.readFileSync(path.join(__dirname, "../static/app.js"), "utf8");
function grab(name) {
    const start = src.search(new RegExp("^(?:async )?function " + name + "\\(", "m"));
    assert.ok(start >= 0, name);
    return src.slice(start, src.indexOf("\n}\n", start) + 2);
}
const from = src.indexOf("const _selected = new Map();");
const to = src.indexOf("function _selMode(", from);
assert.ok(from >= 0 && to > from, "the selection state is found");
const names = ["_selMode", "_selAgent", "_selHash", "_agentKey", "_selKeyOf", "_rowSelKey", "_selEntry",
    "_selectAllFiltered", "_selectAllRace", "handleRowClick", "handleRowContextMenu", "_showCtxMenu", "openSelectionActions",
    "_hideCtxMenu", "_removeSelected", "_pauseSelected", "_setLocationSelected", "_runMoveSelection",
    "_limitRateSelected", "_shareLimitsSelected", "_exportSelected", "_showTagPicker"];

function page() {
    return new Function(`
    const log = { sent: [], notes: [], menus: 0, sub: 0 };
    const nodes = {};
    const node = () => ({ style: {}, value: "", textContent: "", classList: { toggle() {} }, children: [],
        addEventListener() {}, appendChild(c) { this.children.push(c); }, focus() {}, select() {}, remove() {},
        submit() { log.sent.push(["export", JSON.parse(this.children.find(c => c.name === "selection").value)]); } });
    const document = { getElementById: id => nodes[id] = nodes[id] || node(), querySelectorAll: () => [],
        createElement: node, body: node() };
    const answers = [];
    const later = () => new Promise(ok => answers.push(ok));
    const api = later, hydraConfirm = later, hydraPrompt = later, hydraDialog = later, _hydraPromptLimits = later;
    const hydraNotify = m => log.notes.push(m), ensureSession = async () => {};
    const t = s => s, tp = (n, s) => s.replace("{n}", n), fmtInt = String, esc = String, formatBytes = String;
    let _anchorHash = null, _passkeyChoices = [], filter = "search=x";
    const _hoardFilterQuery = () => filter, _raceTorrents = [{ info_hash: "r1" }, { info_hash: "r2" }];
    const _hoardAllTorrents = [], _hoardPinned = new Set(), BULK_CONFIRM_THRESHOLD = 500;
    const selectedTorrent = null, selectedHoardTorrent = null;
    const nop = () => {}, _updateRowHighlights = nop, _flashSelectionCount = nop, _isUserPaused = () => false,
        _refreshOrderMarks = nop, _applyCtxGroups = nop, _hideCtxSubmenu = nop, _clampCtxMenuToViewport = nop,
        _refreshCtxNodes = async () => {}, _openCtxSubmenu = () => { log.sub++; }, requestAnimationFrame = nop,
        showDetail = nop, showHoardDetail = nop, closeDetail = nop, closeHoardDetail = nop, fetchHoardPage = nop,
        updateRaceTorrents = nop, updateHoardStats = nop, updateOverview = nop, _markLocallyStopped = nop, _bulkNote = nop,
        _searchMatches = () => true;
    // What the real one sends: the selection it is handed, else the one of now.
    const _runSelection = async (action, params, label, selection) => {
        log.sent.push([action, JSON.parse(JSON.stringify(selection || _selectionPayload()))]); return { tally: {} };
    };
    ${src.slice(from, to)}
    ${names.map(grab).join("\n")}
    const row = h => ({ dataset: { hash: h, mode: "hoard", agent: "local" } });
    const ev = (h, x) => Object.assign({ preventDefault() {}, stopPropagation() {}, target: { closest: () => row(h) } }, x);
    return { log, answers, nodes, ev, count: _selCount, payload: _selectionPayload, all: _selectAllFiltered, allRace: _selectAllRace,
        click: (h, x) => handleRowClick(ev(h, x), h, "hoard"), menu: h => handleRowContextMenu(ev(h), h, "hoard"), clear: _clearSelection,
        actions: () => openSelectionActions(ev("x"), { getBoundingClientRect: () => ({ left: 0, bottom: 0 }) }),
        remove: _removeSelected, pause: _pauseSelected, location: _setLocationSelected, limits: _limitRateSelected,
        share: _shareLimitsSelected, exportSel: _exportSelected, tags: _showTagPicker,
        setFilter: f => { filter = f; } };`)();
}
const tick = () => new Promise(r => setImmediate(r));
const failures = [];
async function check(what, f) {
    try { await f(); } catch (e) { failures.push(what + ": " + e.message.split("\n").join(" ")); }
}
const selectAll = async (p, n) => { p.all(); p.answers.pop()({ filtered: n }); await tick(); };

(async () => {
    await check("Ctrl+A alone selects the filter", async () => {
        const p = page();
        await selectAll(p, 400);
        assert.strictEqual(p.count(), 400);
    });
    await check("two Ctrl+A, the answers in either order", async () => {
        const p = page();
        p.all(); p.all();
        p.answers[1]({ filtered: 401 }); await tick();
        p.answers[0]({ filtered: 400 }); await tick();
        assert.strictEqual(p.count(), 401);
    });
    await check("a row clicked while the count is on its way stays the selection", async () => {
        const p = page();
        p.all(); p.click("a");
        p.answers[0]({ filtered: 400 }); await tick();
        assert.strictEqual(p.count(), 1);
    });
    await check("a row added with Ctrl while the count is on its way", async () => {
        const p = page();
        p.click("a"); p.all(); p.click("b", { ctrlKey: true });
        p.answers[0]({ filtered: 400 }); await tick();
        assert.strictEqual(p.count(), 2);
    });
    await check("a row taken out of an earlier Ctrl+A while the next is on its way", async () => {
        const p = page();
        await selectAll(p, 400);
        p.all(); p.click("b", { ctrlKey: true });
        p.answers.pop()({ filtered: 400 }); await tick();
        assert.strictEqual(p.count(), 399);
    });
    await check("the selection cleared while the count is on its way stays empty", async () => {
        const p = page();
        p.click("a"); p.all(); p.clear();
        p.answers[0]({ filtered: 400 }); await tick();
        assert.strictEqual(p.count(), 0);
    });
    for (const how of ["menu", "actions"]) {
        await check("a menu opened (" + how + ") on the selection keeps the count it shows", async () => {
            const p = page();
            p.click("a"); p.all(); p[how]("a");
            const said = p.nodes["ctx-label"].textContent;
            p.answers[0]({ filtered: 400 }); await tick();
            assert.strictEqual(said, "1 torrent selected");
            assert.strictEqual(p.count(), 1);
        });
    }
    await check("a menu already open closes when Ctrl+A replaces the selection", async () => {
        const p = page();
        p.menu("a");
        await selectAll(p, 400);
        assert.strictEqual(p.count(), 400);
        assert.strictEqual(p.nodes["ctx-menu"].style.display, "none");
        p.menu("r1"); p.allRace();
        assert.strictEqual(p.nodes["ctx-menu"].style.display, "none", "in the race list too");
    });
    // The question is on screen, the selection changes, the answer is yes.
    const yes = [["remove", p => p.remove(true), true], ["stop", p => p.pause(true), true],
        ["location", p => p.location(), "/new"], ["limits", p => p.limits(), { up: "5", down: "" }],
        ["share_limits", p => p.share(), true], ["export", p => p.exportSel("zip"), "keep"]];
    for (const [action, run, answer] of yes) {
        await check(action + " acts on what was selected when it asked", async () => {
            const p = page();
            await selectAll(p, 600);
            const asked = JSON.parse(JSON.stringify(p.payload()));
            run(p); await tick();
            // The share limits fields are read when the dialog closes.
            for (const c of p.nodes["hydra-modal-body"]?.children || []) for (const i of c.children) i.value = "1";
            p.click("other");
            p.answers.pop()(answer); await tick(); await tick();
            assert.deepStrictEqual(p.log.sent, [[action, asked]]);
        });
    }
    await check("the tag list does not open for a selection that is gone", async () => {
        const p = page();
        p.menu("a"); p.tags(); p.click("b");
        p.answers.pop()([]); await tick();
        assert.strictEqual(p.log.sub, 0);
        p.menu("b"); p.tags();
        p.answers.pop()([]); await tick();
        assert.strictEqual(p.log.sub, 1, "and opens for one that is still there");
    });
    if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
    console.log("selection frozen: ok");
})();
