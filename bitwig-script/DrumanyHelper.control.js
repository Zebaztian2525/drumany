loadAPI(17);
host.setShouldFailOnDeprecatedUse(false);
host.defineController("Drumany", "Drumany Helper", "1.0.0", "cd1297fc-05e7-40da-984a-652a896069d7", "Jan Ekbom");
host.defineMidiPorts(0, 0);  // no MIDI: everything goes over UDP on 127.0.0.1

// PAD NAMES. Gives the Drumany plugin the pad names of the Drum Machine on the
// selected track, so its rows can be named, or given notes, after the pads.
//
// What is read: the selected track (cursor track) and its first instrument.
// If that instrument has drum pads (a Drum Machine), the pads from note 36
// (C1) up to note 99 (D#6), 64 in all. A pad counts if it exists (has
// something in it) and has a name.
//
// PROTOCOL. UDP on 127.0.0.1 only.
//   The script listens on port 47823.
//   Request, from Drumany, plain ASCII:
//     DRUMANY-PADS 1 <reply port>
//     (1 = protocol version, the reply port is where Drumany waits.)
//   Reply, to 127.0.0.1:<reply port>, one packet, JSON in UTF-8 (so letters like
//   å and ö come through as they are):
//     {"track":"Drums","pads":[{"note":36,"name":"Kick"},{"note":38,"name":"Snare"}]}
//   "pads" is an empty list if the track has no Drum Machine; "track" is ""
//   if no track is selected. Pads come in note order.
//   Anything else that arrives on the port is ignored.

var PORT = 47823;
var FIRST_NOTE = 36;       // C1
var NUM_PADS = 64;         // notes 36-99
var REQUEST = "DRUMANY-PADS 1 ";

var track;
var instrument;
var pads;

function init() {
    track = host.createCursorTrack("drumany-helper", "Drumany Helper", 0, 0, true);
    track.name().markInterested();
    track.exists().markInterested();

    instrument = track.createCursorDevice("drumany-helper-instrument", "Drumany Helper", 0,
        CursorDeviceFollowMode.FIRST_INSTRUMENT);
    instrument.exists().markInterested();
    instrument.hasDrumPads().markInterested();

    pads = instrument.createDrumPadBank(NUM_PADS);
    pads.setIndication(false);  // no frame drawn around the pads in the Drum Machine
    pads.scrollPosition().markInterested();
    pads.scrollPosition().set(FIRST_NOTE);
    for (var i = 0; i < NUM_PADS; i++) {
        var pad = pads.getItemAt(i);
        pad.exists().markInterested();
        pad.name().markInterested();
    }

    if (host.addDatagramPacketObserver("Drumany pad names", PORT, onPacket)) {
        println("Drumany Helper 1.0.0: listening on 127.0.0.1:" + PORT);
    } else {
        host.errorln("Drumany Helper: port " + PORT + " is taken, Drumany can't reach the script");
    }
}

function onPacket(data) {
    var text = "";
    for (var i = 0; i < data.length && i < 64; i++) text += String.fromCharCode(data[i] & 0xFF);
    if (text.indexOf(REQUEST) !== 0) return;
    var port = parseInt(text.substr(REQUEST.length), 10);
    if (!(port > 0 && port < 65536)) return;
    host.sendDatagramPacket("127.0.0.1", port, toBytes(utf8(JSON.stringify(reply()))));
}

// What the selected track has now
function reply() {
    var list = [];
    // The bank might not have reached C1 yet (just after start); no guessing then.
    var atC1 = pads.scrollPosition().get() === FIRST_NOTE;
    if (instrument.exists().get() && instrument.hasDrumPads().get() && atC1) {
        for (var i = 0; i < NUM_PADS; i++) {
            var pad = pads.getItemAt(i);
            var name = String(pad.name().get() || "");
            if (pad.exists().get() && name !== "") list.push({ note: FIRST_NOTE + i, name: name });
        }
    } else if (!atC1) {
        pads.scrollPosition().set(FIRST_NOTE);
    }
    return { track: track.exists().get() ? String(track.name().get() || "") : "", pads: list };
}

// String → UTF-8 bytes, 0-255
function utf8(s) {
    var out = [];
    for (var i = 0; i < s.length; i++) {
        var c = s.charCodeAt(i);
        if (c >= 0xD800 && c < 0xDC00 && i + 1 < s.length) {  // surrogate pair
            var low = s.charCodeAt(i + 1);
            if (low >= 0xDC00 && low < 0xE000) {
                c = 0x10000 + ((c - 0xD800) << 10) + (low - 0xDC00);
                i++;
            }
        }
        if (c < 0x80) out.push(c);
        else if (c < 0x800) out.push(0xC0 | c >> 6, 0x80 | c & 0x3F);
        else if (c < 0x10000) out.push(0xE0 | c >> 12, 0x80 | c >> 6 & 0x3F, 0x80 | c & 0x3F);
        else out.push(0xF0 | c >> 18, 0x80 | c >> 12 & 0x3F, 0x80 | c >> 6 & 0x3F, 0x80 | c & 0x3F);
    }
    return out;
}

// sendDatagramPacket wants a Java byte[], whose values are signed (-128..127)
function toBytes(values) {
    var signed = values.map(function (b) { return b > 127 ? b - 256 : b; });
    return typeof Java !== "undefined" ? Java.to(signed, "byte[]") : signed;
}

function flush() {}

function exit() {}
