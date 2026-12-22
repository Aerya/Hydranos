"use strict";
// The page runs under a policy with no inline script, so its buttons carry
// `data-on-<event>` calls that inline-handlers.js reads and runs itself. This
// proves the page has no inline script or event attribute left, that the little
// language runs what the page writes in it, that it refuses what it should
// not run, and that every handler the page contains is one it can run.
const fs = require("fs"), path = require("path"), assert = require("assert");
const H = require("../static/inline-handlers.js");
const tpl = fs.readFileSync(path.join(__dirname, "../templates/index.html"), "utf8");
const app = fs.readFileSync(path.join(__dirname, "../static/app.js"), "utf8");

// 1. The page: no inline script, no on<event>= attribute, the shim before app.js.
{
    const scripts = [...tpl.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)];
    assert.ok(scripts.length >= 4, "the page loads its scripts");
    for (const m of scripts) {
        assert.match(m[1], /\bsrc="/, "an inline <script> is in the page: " + m[0].slice(0, 60));
        assert.strictEqual(m[2].trim(), "", "a <script src> carries a body");
    }
    const attrs = [...tpl.matchAll(/<[a-z][^>]*\s(on[a-z]+)\s*=/gi)].map(m => m[1]);
    assert.deepStrictEqual(attrs, [], "event attributes in index.html: " + attrs);
    assert.ok(!/javascript:/i.test(tpl), "a javascript: address in index.html");
    assert.ok(tpl.indexOf("inline-handlers.js") < tpl.indexOf("/static/app.js"), "the shim loads before app.js");
    // Nothing in app.js writes an on<event>= attribute into the page either.
    const dyn = [...app.matchAll(/(?<![\w.-])on(?:click|change|input|keydown|contextmenu)=/g)];
    assert.strictEqual(dyn.length, 0, "app.js writes an event attribute");
}

// 2. Running a handler.
function el(extra) {
    return Object.assign({
        dataset: { id: "7", name: "a b", on: "true" },
        value: "12.5", checked: true,
        closest(sel) { calls.push(["closest", sel]); return { remove() { calls.push(["remove"]); } }; },
        parentElement: { remove() { calls.push(["parent.remove"]); } },
    }, extra);
}
let calls = [];
function ev(extra) {
    return Object.assign({
        key: "Enter",
        stopPropagation() { calls.push(["stop"]); },
        preventDefault() { calls.push(["prevent"]); },
    }, extra);
}
// A window that already holds fetch and eval, then gets the page's functions.
const win = { fetch, eval, setTimeout };
const before = H.snapshot(win);
win.f = function (...a) { calls.push(["f", ...a]); return undefined; };
win.nope = function () { calls.push(["nope"]); return false; };
const fns = H.resolver(win, before, new Set(["f", "nope"]));
function go(src, e, v) { calls = []; return H.run(src, e || el(), v || ev(), fns); }

go("f(this.dataset.id)");
assert.deepStrictEqual(calls, [["f", "7"]]);
go("f(Number(this.dataset.id), this.dataset.on === 'true', this.checked, this.value)");
assert.deepStrictEqual(calls, [["f", 7, true, true, "12.5"]]);
go("f(parseInt(this.value), parseFloat(this.value)||0, -1, 'x\\'y', \"z\", false, null)");
assert.deepStrictEqual(calls, [["f", 12, 12.5, -1, "x'y", "z", false, null]]);
go("f(this.dataset.on !== 'true'); f(!this.checked)");
assert.deepStrictEqual(calls, [["f", false], ["f", false]]);
go("f(this, event)", el({ tag: 1 }), ev({ k: 2 }));
assert.strictEqual(calls[0][1].tag, 1);
go("event.stopPropagation()");
assert.deepStrictEqual(calls, [["stop"]]);
go("this.closest('tr').remove()");
assert.deepStrictEqual(calls, [["closest", "tr"], ["remove"]]);
go("this.parentElement.remove()");
assert.deepStrictEqual(calls, [["parent.remove"]]);
go("f();return false");
assert.deepStrictEqual(calls, [["f"], ["prevent"]], "return false cancels the event");
go("return nope()");
assert.deepStrictEqual(calls, [["nope"], ["prevent"]]);
go("return;f()");
assert.deepStrictEqual(calls, [], "return ends the handler");
go("f(this.dataset.name)", el(), ev());
assert.deepStrictEqual(calls, [["f", "a b"]]);
go("f(event.key==='Enter')");
assert.deepStrictEqual(calls, [["f", true]]);

// 3. What it refuses: a built-in, an unknown name, a property or method the
// page does not use, a variable read, a statement it does not know.
for (const bad of [
    "fetch('/api/x')", "eval('1')", "setTimeout('x')", "missing()", "toString()", "constructor('x')()",
    "this.ownerDocument.defaultView.alert(1)", "this.dataset.id.constructor('x')",
    "this.innerHTML", "this.click()", "f(selectedTorrent)", "if(1){f()}", "f(1) + 1",
    "window.f()", "f(function(){})", "new f()",
]) {
    let failed = false;
    try { go(bad); } catch (e) { failed = true; }
    assert.ok(failed, "should refuse: " + bad);
    assert.ok(!calls.length || calls[0][0] !== "f" || /^f\(/.test(bad), "ran part of: " + bad);
}

// 3b. Markup presses the page's buttons and nothing else: a function of the page
// that no button names is refused, whatever arguments the markup brings.
{
    const page = { fetch };
    const held = H.snapshot(page), ran = [];
    for (const name of ["api", "_runSelection", "handleRowClick", "saveSettings", "_removeSelected"]) {
        page[name] = (...a) => { ran.push([name, ...a]); };
    }
    const found = H.resolver(page, held);
    const node = el({ dataset: { method: "POST", body: "{}" } });
    for (const src of ["api('/x', this.dataset)", "api('/x')", "_runSelection('remove', this.dataset)", "handleRowClick(event, 'x')"]) {
        let failed = false;
        try { H.run(src, node, ev(), found); } catch (e) { failed = true; }
        assert.deepStrictEqual(ran, [], "ran: " + src);
        assert.ok(failed, "should refuse: " + src);
    }
    H.run("saveSettings(); _removeSelected(true)", node, ev(), found);
    assert.deepStrictEqual(ran, [["saveSettings"], ["_removeSelected", true]], "a button's own call still runs");
}

// 3c. A button's argument names one thing under its own route: it cannot walk
// the request to another one.
async function routes() {
    const grab = name => {
        const at = app.indexOf("async function " + name + "(");
        assert.ok(at >= 0, name);
        return app.slice(at, app.indexOf("\n}\n", at) + 2);
    };
    const asked = [];
    const page = new Function("asked", `
        const api = async (url, o) => { asked.push(url); return []; }, t = s => s, esc = String, confirm = () => true, alert = () => {};
        const node = { value: "", options: [1], style: {} }, document = { getElementById: () => node }, textToTiers = () => [];
        const _rssSay = () => {}, updateRss = () => {}, rssCloseArticles = () => {}, closeTrackerEditor = () => {};
        const id = "../../x?", _rssState = { feeds: [{ id: id, path: "p" }] }, _trkEditHash = id, _trkEditAgent = "local";
        let _rssOpenFeed = id, _rssArticles = [{ guid: "g" }];
        ${["rssRefresh", "rssDeleteFeed", "rssOpenArticles", "rssDownload", "rssMarkAllRead", "saveTrackerEditor"].map(grab).join("\n")}
        return async () => { await rssDownload(0); await rssRefresh(id); await rssDeleteFeed(id); await rssMarkAllRead(); await saveTrackerEditor(); };`)(asked);
    await page();
    assert.ok(asked.length >= 5, "the requests were made");
    assert.deepStrictEqual(asked.filter(u => !u.includes("/..%2F..%2Fx%3F")), []);
}

// 4. Every handler the page contains can be run, and calls only functions the
// page declares at its top level (a lexical variable cannot be reached from
// here, which is why the two that needed one became functions).
const declared = new Set([
    ...app.matchAll(/^(?:async\s+)?function\s+([A-Za-z_$][\w$]*)/gm),
    ...app.matchAll(/^window\.([A-Za-z_$][\w$]*)\s*=/gm),
].map(m => m[1]));
const allowedNames = new Set(["Number", "parseInt", "parseFloat", "String", "this", "event", "return", "true", "false", "null", "undefined"]);
function handlers(text) {
    const out = [];
    const re = /data-on-(click|change|input|keydown|contextmenu)=(["'])((?:(?!\2).)*)\2/g;
    let m;
    while ((m = re.exec(text))) out.push({ type: m[1], src: m[3] });
    // Handlers written inside a JS string with the other quote, escaped.
    const re2 = /data-on-(click|change|input|keydown|contextmenu)=\\'((?:(?!\\').)*)\\'/g;
    while ((m = re2.exec(text))) out.push({ type: m[1], src: m[2] });
    return out;
}
function concrete(src) {
    // `${...}` is a value the page fills in; a quoted one stands for a string,
    // a bare one for a number. ' + i + ' pieces of string concatenation too.
    return src
        .replace(/'\s*\+\s*[^'+]+?\s*\+\s*'/g, "'X'")
        .replace(/(['"])\$\{[^}]*\}\1/g, "'X'")
        .replace(/\$\{[^}]*\}/g, "'X'")
        .replace(/\\'/g, "'");
}
let seen = 0;
const called = new Set();
const problems = [];
for (const [file, text] of [["index.html", tpl], ["app.js", app]]) {
    for (const h of handlers(text)) {
        seen++;
        const src = concrete(h.src);
        let prog;
        try { prog = H.parse(src); } catch (e) { problems.push(`${file}: cannot parse ${h.type} handler ${JSON.stringify(h.src)}: ${e.message}`); continue; }
        for (const name of src.replace(/'(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*"/g, "").match(/(?<![.\w$])[A-Za-z_$][\w$]*(?=\s*\()/g) || []) {
            if (!allowedNames.has(name)) called.add(name);
            if (!(declared.has(name) || allowedNames.has(name))) problems.push(`${file}: ${h.type} handler calls ${name}, which app.js does not declare at its top level`);
        }
        assert.ok(prog.length > 0);
    }
}
assert.deepStrictEqual(problems, []);
assert.ok(seen > 250, "found the page's handlers (" + seen + ")");
// None written in a form the reading above misses.
const written = [tpl, app].reduce((n, text) => n + (text.match(/data-on-(?:click|change|input|keydown|contextmenu)=/g) || []).length, 0);
assert.strictEqual(seen, written, "every data-on-* attribute was read");
// CALLABLE in inline-handlers.js is the list of what those handlers call: a
// name missing there is a dead button, a name too many is one more thing
// markup from outside could call.
assert.deepStrictEqual([...called].filter(n => !H.CALLABLE.has(n)).sort(), [], "add to CALLABLE in inline-handlers.js");
assert.deepStrictEqual([...H.CALLABLE].filter(n => !called.has(n)).sort(), [], "no handler calls these: remove from CALLABLE");

// 5. install(): a handler is bound once, its attribute removed, and an element
// added later is bound too.
{
    const listeners = [];
    function node(attrs) {
        const n = {
            nodeType: 1, attrs: Object.assign({}, attrs), children: [],
            hasAttribute(a) { return a in this.attrs; },
            getAttribute(a) { return this.attrs[a]; },
            removeAttribute(a) { delete this.attrs[a]; },
            addEventListener(t, f) { listeners.push([this, t, f]); },
            matches(sel) { return Object.keys(this.attrs).some(a => sel.includes("[" + a + "]")); },
            querySelectorAll(sel) { return this.children.filter(c => c.matches(sel)); },
        };
        return n;
    }
    const child = node({ "data-on-click": "f(1)" });
    const rootEl = node({}); rootEl.children.push(child);
    let observed;
    global.MutationObserver = function (cb) { this.observe = () => { observed = cb; }; };
    calls = [];
    const win2 = { fetch };
    H.install({ documentElement: rootEl }, win2, new Set(["f"]));
    win2.f = win.f;
    global.MutationObserver = undefined;
    assert.strictEqual(listeners.length, 1);
    assert.ok(!child.hasAttribute("data-on-click"), "the attribute is consumed");
    listeners[0][2](ev());
    assert.deepStrictEqual(calls, [["f", 1]]);
    const added = node({ "data-on-change": "f(2)" });
    observed([{ addedNodes: [added] }]);
    assert.strictEqual(listeners.length, 2);
    listeners[1][2](ev());
    assert.deepStrictEqual(calls, [["f", 1], ["f", 2]]);
}
routes().then(() => console.log("inline handlers: OK (" + seen + " handlers read)"),
    e => { console.error(e); process.exit(1); });
