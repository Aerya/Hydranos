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
const roots = new Function(grab('_storageRoots') + ';return _storageRoots;')();
assert.deepEqual(roots(['/data/a','/data','/data/b','/downloads','/database']), ['/data','/database','/downloads']);
assert.deepEqual(roots(['C:\\data\\a','C:\\data','D:\\']), ['D:\\','C:\\data']);
const elements = {};
function element() { return {children:[],dataset:{},innerHTML:'',textContent:'',setAttribute(){},appendChild(c){this.children.push(c);},showModal(){this.open=true;}}; }
for (const id of ['header-storage-value','header-storage-volumes','storage-dialog','storage-settings']) elements[id]=element();
// innerHTML assignment clears the DOM children.
Object.defineProperty(elements['header-storage-value'],'innerHTML',{set(v){this.children=[];},get(){return '';}});
let saved={};
const render = new Function('document','localStorage','t','esc', 'let _incognito=false,_storageVolumes=[];' + ['_storagePreferences','_storageRoots','_storageKey','_storageBytes','_renderHeaderStorage'].map(grab).join('\n') + ';return _renderHeaderStorage;')(
 {documentElement:{lang:'fr'},getElementById:id=>elements[id],createElement:element},
 {getItem:()=>JSON.stringify(saved)}, (s,v={})=>s.replace(/\{(\w+)\}/g,(_,k)=>v[k]), s=>String(s).replaceAll('<','&lt;').replaceAll('"','&quot;'));
render([{available:true,paths:['/data','/data/subfolder','/downloads<script>'],used:20,free:10,total:32}]);
assert(elements['header-storage-value'].children[0].innerHTML.includes('63% used'));
assert(!elements['header-storage-volumes'].innerHTML.includes('subfolder'));
assert(elements['header-storage-volumes'].innerHTML.includes('/downloads&lt;script>'));
elements['header-storage-value'].children[0].onclick();assert(elements['storage-dialog'].open);
saved={'/data':{visible:false}};
render([{available:true,paths:['/data'],used:20,free:10,total:32}]);
assert.equal(elements['header-storage-value'].textContent,'No volume selected');
render([{available:false,paths:['/offline']}]);
assert(elements['header-storage-volumes'].innerHTML.includes('Unavailable'));
assert(!elements['header-storage-volumes'].innerHTML.includes('undefined'));
render([]);assert.equal(elements['header-storage-value'].textContent,'No data volume');
const explain = new Function('t',grab('trackerErrorText')+';return trackerErrorText;')(s=>s);
assert.equal(explain('<url>): operation timed out'),'Timed out: the tracker did not respond in time.');
assert.equal(explain('https://tracker.test/passkey-timeout: tracker: Unregistered torrent'),'tracker: Unregistered torrent');
assert.equal(explain('<url>): client error (Connect): dns error: host has no address'),'DNS error: the tracker address could not be resolved.');
assert.equal(explain('tracker: Unregistered torrent'),'tracker: Unregistered torrent');
console.log('tracker sorting, messages and storage rendering: OK');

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

require('node:test')('one storage request updates both Hoard and the header', async () => {
    const volumes = [{available:true,paths:['/data'],used:20,free:80,total:100}];
    const requests = [], hoard = [], header = [];
    const update = new Function('document', 'api', '_renderStorageVolumes', '_renderHeaderStorage',
        'async ' + grab('updateStorageVolumes') + ';return updateStorageVolumes;')(
        {getElementById: () => ({})},
        async path => { requests.push(path); return {volumes}; },
        data => hoard.push(data), data => header.push(data));
    await update();
    assert.deepEqual(requests, ['/api/storage/volumes']);
    assert.deepEqual(hoard, [volumes]);
    assert.deepEqual(header, [volumes]);
});
