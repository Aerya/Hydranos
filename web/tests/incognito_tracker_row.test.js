'use strict';
const assert = require('assert');
const fs = require('fs');
const src = fs.readFileSync(require('path').join(__dirname, '../static/app.js'), 'utf8');
function grab(name) {
 const start = src.search(new RegExp('(?:async )?function '+name+'\\('));
 assert(start >= 0, name);
 return src.slice(start,src.indexOf('\n}\n',start)+2);
}
const names = ['_incoHash','incoTracker','incoAnnounce','incoMsg','incoHostIn','trackerRowHtml'];
function row(incognito) {
 const make = new Function('_incognito','t','esc','trackerErrorText','fmtCountdown','formatAgo',
  names.map(grab).join('\n')+';return trackerRowHtml;');
 return make(incognito, v=>v, v=>String(v), v=>v, v=>v, ()=>'-')(
  {url:'https://private-tracker.test/announce?passkey=SECRETKEY', endpoints:[]});
}
assert(row(false).includes('private-tracker.test'));
assert(row(false).includes('SECRETKEY'));
const masked = row(true);
assert(!masked.includes('private-tracker.test'), masked);
assert(!masked.includes('SECRETKEY'), masked);

// An error that names the tracker without its URL: the resolver's own words,
// wherever the page writes them.
const HOST = 'private-tracker.test';
const errors = [
 `tunnel DNS on wg-x: ${HOST} has no address`,
 `tunnel DNS on wg-x: no server answered for ${HOST}`,
 `udp: dns lookup of ${HOST} failed: Name or service not known`,
 `dns lookup of ${HOST} refused: the tunnel wg-x is not up`,
 `error sending request for url (https://${HOST}/announce?passkey=SECRETKEY): dns lookup of ${HOST} refused: the tunnel wg-x is not up`,
];
function column(re) {
 const line = src.split('\n').find(l => re.test(l));
 assert(line, String(re));
 return line;
}
function page(incognito) {
 return new Function('_incognito', `
  const window = {}, t = v => v, fmtCountdown = v => v, formatAgo = () => '-', displayState = () => ({label: '', cls: ''});
  ${['esc','trackerErrorText','incoName',...names].map(grab).join('\n')}
  const _INCO_DISTROS = ['distro'];
  const errTip = r => ${/const errTip = (.*);$/m.exec(src)[1].replace('counts.some(([c]) => c === "udp_proxied")', 'false')};
  const rowTip = r => ${/: (esc\(.*trackerErrorText\(r\.last_error \|\| ""\).*);$/m.exec(src)[1]};
  const cell = r => ${/: \((r\.last_error \? .*)\);$/m.exec(src)[1]};
  const sample = sm => ${/<code>\$\{(esc\(.*_oneHalfIfSame.*)\}<\/code>/.exec(src)[1].replace('_oneHalfIfSame', '')};
  const name = t => ${/<td title="\$\{(esc\(t\.torrent_error \?.*?)\}">\$\{esc\(incoName/.exec(column(/id: "name", label: "Name", sort: "name", mobile: true/))[1]};
  const mobile = t => { ${/const m = t\.torrent_error \?.*trackerErrorText.*;/.exec(src)[0]} return m; };
  return m => ({
   'trackers table': trackerRowHtml({url: 'https://private-tracker.test/announce', endpoints: [{status: 'error', message: m}]}),
   'OK message': trackerRowHtml({url: 'https://private-tracker.test/announce', endpoints: [{status: 'ok', message: m}]}),
   'Trackers tab, tooltip': errTip({last_error: m}), 'Trackers tab, row': rowTip({last_error: m}), 'Trackers tab, cell': cell({last_error: m}),
   'error samples': sample({message: m}),
   'list, name tooltip': name({tracker_error: true, tracker_error_msg: m}), 'list, badge': mobile({tracker_error: true, tracker_error_msg: m}),
  });`)(incognito);
}
const leaks = [];
for (const m of errors) for (const [where, html] of Object.entries(page(true)(m))) {
 if (html.includes(HOST) || html.includes('SECRETKEY')) leaks.push(where + ': ' + html);
}
assert.deepEqual(leaks, []);
// Two trackers stay two, the name is the one its row shows, the reason stays readable.
const said = page(true)(errors[0])['error samples'];
const alias = /tracker-\d+\.example\.org/.exec(masked)[0];
assert.equal(said, `tunnel DNS on wg-x: ${alias} has no address`);
assert.equal(page(true)('tracker: Unregistered torrent')['error samples'], 'tracker: Unregistered torrent');
assert.equal(page(true)('connect to 192.0.2.7:443 timed out after 1.5s')['error samples'], 'connect to 192.0.2.7:443 timed out after 1.5s');
// The words around the host stay, whatever is stuck to it.
for (const [said, left] of [[`(${HOST}).`, `(${alias}).`], [`..${HOST}.1`, `..${alias}.1`], [`${HOST}:443`, `${alias}:443`]]) {
 assert.equal(page(true)(said)['error samples'], left);
}
// A tracker chooses the length of its refusal: a long one costs its length.
for (const long of ['a'.repeat(1 << 16), 'a.'.repeat(1 << 15), '1.'.repeat(1 << 15), 'ab.'.repeat(1 << 14)]) {
 const start = Date.now();
 page(true)('tracker: ' + long)['error samples'];
 assert(Date.now() - start < 2000, 'masking ' + long.slice(0, 4) + '... took ' + (Date.now() - start) + ' ms');
}
// Out of incognito nothing changes.
assert.equal(page(false)(errors[0])['error samples'], errors[0]);
console.log('incognito tracker row: OK');
