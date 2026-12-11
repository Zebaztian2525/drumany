// Runs bitwig-script/DrumanyHelper.control.js against a stand-in for Bitwig and checks its reply.
// Usage: node tests/helper_script.js
const fs = require('fs'), vm = require('vm');
const src = fs.readFileSync(require('path').join(__dirname, '../bitwig-script/DrumanyHelper.control.js'), 'utf8');
const value = v => ({ markInterested() {}, get: () => v, set(x) { v = x; } });
let observer, sent = [];
function pad(name) { return { exists: () => value(name !== null), name: () => value(name) }; }
const padNames = { 0: 'Bastrumma åäö', 2: 'Snare', 6: 'HH Closed', 10: '' };
let drum = true, scroll = 0;
const bank = {
  setIndication() {},
  scrollPosition: () => ({ markInterested() {}, get: () => scroll, set(x) { scroll = x; } }),
  getItemAt: i => pad(i in padNames ? padNames[i] : null),
};
const device = { exists: () => value(true), hasDrumPads: () => ({ markInterested() {}, get: () => drum }), createDrumPadBank: n => { if (n < 32) throw 'too few'; return bank; } };
const track = { name: () => value('Trummor 😀'), exists: () => value(true), createCursorDevice: (...a) => { if (a[3] !== 'FIRST_INSTRUMENT') throw 'mode'; return device; } };
const host = {
  setShouldFailOnDeprecatedUse() {}, defineController() {}, defineMidiPorts(i, o) { if (i || o) throw 'ports'; },
  createCursorTrack: () => track,
  addDatagramPacketObserver(name, port, cb) { if (port !== 47823) throw 'port'; observer = cb; return true; },
  sendDatagramPacket(h, port, data) { sent.push({ h, port, data }); },
  errorln: console.error,
};
const ctx = { host, loadAPI() {}, println() {}, CursorDeviceFollowMode: { FIRST_INSTRUMENT: 'FIRST_INSTRUMENT' } };
vm.createContext(ctx); vm.runInContext(src, ctx); ctx.init();
const ask = s => observer(Array.from(Buffer.from(s)).map(b => b > 127 ? b - 256 : b));
ask('DRUMANY-PADS 1 50123');
ask('hello');                // ignored
drum = false; ask('DRUMANY-PADS 1 50124'); drum = true;
const decode = d => JSON.parse(Buffer.from(d.map(b => b & 255)).toString('utf8'));
console.log(sent.length, sent[0].h, sent[0].port, JSON.stringify(decode(sent[0].data)));
console.log(JSON.stringify(decode(sent[1].data)));
if (sent[0].data.some(b => b < -128 || b > 127)) throw 'not signed bytes';
const first = decode(sent[0].data), second = decode(sent[1].data);
const want = '{"track":"Trummor 😀","pads":[{"note":36,"name":"Bastrumma åäö"},{"note":38,"name":"Snare"},{"note":42,"name":"HH Closed"}]}';
if (sent.length !== 2 || JSON.stringify(first) !== want || second.pads.length !== 0 || scroll !== 36) {
  console.error('FAIL'); process.exit(1);
}
console.log('ok');
