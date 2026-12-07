'use strict';
const assert = require('assert');
const fs = require('fs');
const src = fs.readFileSync(require('path').join(__dirname, '../static/app.js'), 'utf8');
function grab(name) {
    const start = src.indexOf('function ' + name + '(');
    assert(start >= 0);
    return src.slice(start, src.indexOf('\n}\n', start) + 2);
}
const sort = new Function(grab('_sortTrackerRows') + '; return _sortTrackerRows;')();
const rows = [{host:'a',torrents:2,status:'ok'}, {host:'c',torrents:10,status:'ok'}, {host:'b',torrents:2,status:'error'}];
assert.deepEqual(sort(rows, {}, 'torrents', false).map(r=>r.host), ['c','a','b']);
assert.deepEqual(sort(rows, {}, 'torrents', true).map(r=>r.host), ['a','b','c']);
const health = {a:{severity:'amber',errors:{timeout:5}},c:{severity:'red',errors:{auth:1}}};
assert.deepEqual(sort(rows, health, 'status', true).map(r=>r.host), ['c','a','b']);
assert.deepEqual(sort(rows, health, 'errors', false).map(r=>r.host), ['a','c','b']);
assert.deepEqual(rows.map(r=>r.host), ['a','c','b']);
const value = {}, box = {};
const render = new Function('document','t','formatBytes','esc', 'let _incognito=false;' + grab('_renderStorageVolumes') + ';return _renderStorageVolumes;')(
 {getElementById:id=>id==='header-storage-value'?value:box},
 (s,v={})=>s.replace(/\{(\w+)\}/g,(_,k)=>v[k]), String, s=>String(s).replaceAll('<','&lt;'));
render([{available:true,paths:['/data','/downloads<script>'],used:20,free:10,total:32}]);
assert.equal(value.textContent,'20 used / 10 free');
assert(box.innerHTML.includes('/downloads&lt;script>'));
render([{available:false,paths:['/offline']}]);
assert(box.innerHTML.includes('Unavailable'));
assert(!box.innerHTML.includes('undefined'));
render([]);assert.equal(value.textContent,'No data volume');
console.log('tracker sorting and storage rendering: OK');

const aggregate = new Function(grab('_trackerHealthByHost') + '; return _trackerHealthByHost;')();
const mixed = {VPN1:{hosts:{'c411.test':{severity:'amber', errors:[{class:'timeout',count:3}]}}}, hoard:{hosts:{'c411.test':{severity:'none',errors:[]}}}};
for (const h of [mixed, Object.fromEntries(Object.entries(mixed).reverse())]) {
 const a = aggregate(h)['c411.test'];
 assert.equal(a.severity, 'amber');
 assert.deepEqual(a.engines,{VPN1:'amber',hoard:'none'});
 assert.equal(a.errors.timeout,3);
}
const highest = aggregate({...mixed, Comics:{hosts:{'c411.test':{severity:'red',errors:[]}}}});
assert.equal(highest['c411.test'].severity,'red');
