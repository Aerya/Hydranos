"use strict";
// A settings key can be a tracker's host, which a .torrent chooses: the id of
// its field is written into an attribute, so it is escaped like the rest, and
// still reads back as the id Save looks the field up by.
const fs = require("fs"), path = require("path"), assert = require("assert");
const src = fs.readFileSync(path.join(__dirname, "../static/app.js"), "utf8");
function grab(name) {
    const start = src.indexOf("function " + name + "(");
    assert.ok(start >= 0, name);
    return src.slice(start, src.indexOf("\n}\n", start) + 2);
}
const enums = src.match(/^const _SETTINGS_ENUM = .*$/m)[0];
const field = new Function(`
    const t = s => s, _detectedIfaces = [{ name: "wg0", ip: "192.0.2.1" }];
    ${enums}
    ${grab("esc")}
    ${grab("_settingField")}
    return _settingField;`)();
const unescape = s => s.replace(/&(amp|lt|gt|quot|#39);/g, (_, e) => ({ amp: "&", lt: "<", gt: ">", quot: '"', "#39": "'" }[e]));

const KEY = `x"><b class=y>'&`;
const ID = "set__announce_hidden__" + KEY;
// One case per kind of field: text, number, switch, list, interface, API key.
const cases = [["text", KEY, "v"], ["number", KEY, 1], ["switch", KEY, true],
    ["list", "announce_sort", "size"], ["interface", "bind_interface", "wg0"], ["API key", "api_key", "k"]];
const failures = [];
for (const [what, k, v] of cases) {
    const html = field(ID, v, k);
    if (html.includes("<b class")) failures.push(`${what}: the key is drawn as markup: ${html}`);
    const m = / id="([^"]*)"/.exec(html);
    assert.ok(m, what + " has an id");
    if (unescape(m[1]) !== ID) failures.push(`${what}: the field's id reads back as ${m[1]}`);
}
assert.deepStrictEqual(failures, []);
assert.ok(field("set__race__listen_port", 6881, "listen_port").includes('id="set__race__listen_port"'), "an ordinary id is unchanged");
console.log("settings field ids: ok");
