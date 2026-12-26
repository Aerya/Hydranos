// An engine whose way out cannot be read in the config file: the page says it
// in words, and a save that changes something else sends the value back as is.
//   node web/tests/unreadable_way_out.test.js
"use strict";
const fs = require("fs"), path = require("path"), assert = require("assert");
const src = fs.readFileSync(path.join(__dirname, "../static/app.js"), "utf8");
const grab = (from, last = from) => {
    const start = src.indexOf(from);
    assert.ok(start >= 0, from + " not found in app.js");
    return src.slice(start, src.indexOf("\n}\n", src.indexOf(last)) + 2);
};
const rust = fs.readFileSync(path.join(__dirname, "../../typhon-engine/src/hydra/config.rs"), "utf8");
const NO_WAY_OUT = /const NO_WAY_OUT: &str = "([^"]+)"/.exec(rust)[1];
const load = (state, inputs) => new Function("t", "_netState", "document", "_netStateWord", "incoExitIP", [
    grab("function esc("),
    grab("const _NO_WAY_OUT =", "function _ifaceName("),
    grab("function _bindIfaceOK("),
    grab("function _netSelect("),
    grab("function _netExtras("),
    grab("function netModeCollectExtras("),
    grab("function _configEngineNetworkMarkup("),
    "return { _netSelect, netModeCollectExtras, _configEngineNetworkMarkup };",
].join("\n"))(s => s, state, { getElementById: id => inputs[id] || null }, s => s, s => s);
const visible = html => html.replace(/<[^>]*>/g, " ");
const extra = { id: "vpn7", role: "race", bind_interface: NO_WAY_OUT, listen_port: 16999 };

const page = load({ extra_engines: [extra] }, { "net-extra-iface-vpn7": { value: NO_WAY_OUT } });
const select = page._netSelect("x", "Interface", NO_WAY_OUT, ["wg0"], "");
assert.ok(select.includes(`value="${NO_WAY_OUT}" selected`));
assert.ok(visible(select).includes("off the network") && !visible(select).includes(NO_WAY_OUT));
assert.ok(visible(page._netSelect("x", "Interface", "wg0", ["wg0"], "")).includes("wg0"));
assert.strictEqual(page.netModeCollectExtras()[0].bind_interface, NO_WAY_OUT);

// No field where an interface cannot be pinned: still not sent as "none".
const unpinned = { bind_interface: { supported: false } };
const elsewhere = bind_interface => load({ ...unpinned, extra_engines: [{ ...extra, bind_interface }] }, {})
    .netModeCollectExtras()[0].bind_interface;
assert.strictEqual(elsewhere(NO_WAY_OUT), NO_WAY_OUT);
assert.strictEqual(elsewhere("wg0"), "");

// The Configuration tab: a restart alone changes nothing, and it says so.
const card = visible(page._configEngineNetworkMarkup([extra], [], { engine: [{ name: "vpn7", session: { bind_interface: "wg0", socks5_outbound_host: 5 } }] }));
assert.ok(card.includes("cannot be read") && !card.includes(NO_WAY_OUT));
assert.ok(!card.includes("Restart to apply"));
console.log("unreadable way out on the page: OK");
