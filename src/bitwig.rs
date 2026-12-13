//! Pad names from Bitwig's Drum Machine, through the Drumany Helper controller script
//! (`bitwig-script/DrumanyHelper.control.js`).
//!
//! Protocol, UDP on 127.0.0.1 only:
//! - The script listens on [`HELPER_PORT`].
//! - Drumany binds a socket of its own (any free port) and sends `DRUMANY-PADS 1 <that port>`.
//! - The script answers there with one packet of JSON in UTF-8:
//!   `{"track":"Drums","pads":[{"note":36,"name":"Kick"}, …]}`; `pads` is empty when the
//!   selected track has no Drum Machine.
//!
//! [`fetch`] blocks for up to [`TIMEOUT`]: call it from its own thread, never the audio thread.
//!
//! [`match_rows`] gives each row the pad whose name means the same drum ("BD" ↔ "Kick",
//! "Closed Hat" ↔ "HH Closed", …).

use std::net::UdpSocket;
use std::time::Duration;

/// The port Drumany Helper listens on.
pub const HELPER_PORT: u16 = 47823;
/// How long to wait for the reply.
pub const TIMEOUT: Duration = Duration::from_millis(500);
const REQUEST: &str = "DRUMANY-PADS 1";
/// A reply is one packet; UDP's own limit.
const MAX_PACKET: usize = 65_536;

/// One pad of the Drum Machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pad {
    pub note: u8,
    pub name: String,
}

/// What the script answered: the selected track's name and its pads in note order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub track: String,
    pub pads: Vec<Pad>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// Nothing came back in time: the script isn't added in Bitwig (or Bitwig isn't running).
    NoReply,
    /// Something came back, but not a reply we understand.
    Invalid(String),
    /// The socket itself failed.
    Network(String),
}

/// Ask Drumany Helper on `port` (normally [`HELPER_PORT`]) for the pads; wait up to `timeout`.
pub fn fetch(port: u16, timeout: Duration) -> Result<Reply, FetchError> {
    let network = |e: std::io::Error| FetchError::Network(e.to_string());
    let socket = UdpSocket::bind(("127.0.0.1", 0)).map_err(network)?;
    let reply_port = socket.local_addr().map_err(network)?.port();
    socket
        .send_to(request(reply_port).as_bytes(), ("127.0.0.1", port))
        .map_err(received)?;
    let deadline = std::time::Instant::now() + timeout;
    let mut buffer = vec![0; MAX_PACKET];
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(FetchError::NoReply);
        }
        socket.set_read_timeout(Some(left)).map_err(network)?;
        match socket.recv_from(&mut buffer) {
            // Only the script, on this machine, is listened to.
            Ok((len, from)) if from.ip().is_loopback() => return parse_reply(&buffer[..len]),
            Ok(_) => continue,
            Err(e) => return Err(received(e)),
        }
    }
}

/// A socket error while asking the script: [`FetchError::NoReply`] when it means nobody answered
/// (a timeout, or the port closed: "connection refused" on Linux and macOS, "connection reset",
/// os error 10054, on Windows), otherwise [`FetchError::Network`].
fn received(e: std::io::Error) -> FetchError {
    use std::io::ErrorKind;
    /// WSAECONNRESET, should the kind not say so.
    const WINDOWS_CONNECTION_RESET: i32 = 10054;
    let nobody = matches!(
        e.kind(),
        ErrorKind::WouldBlock
            | ErrorKind::TimedOut
            | ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
    ) || (cfg!(windows) && e.raw_os_error() == Some(WINDOWS_CONNECTION_RESET));
    if nobody {
        FetchError::NoReply
    } else {
        FetchError::Network(e.to_string())
    }
}

/// The request that asks for a reply on `reply_port`.
pub fn request(reply_port: u16) -> String {
    format!("{REQUEST} {reply_port}")
}

/// The script's JSON. Pads with a note outside 0–127 or without a name are left out; pads come
/// back in note order, one per note.
pub fn parse_reply(bytes: &[u8]) -> Result<Reply, FetchError> {
    let invalid = |what: &str| FetchError::Invalid(what.to_owned());
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("not UTF-8"))?;
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| FetchError::Invalid(e.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| invalid("not a JSON object"))?;
    let list = object
        .get("pads")
        .and_then(|p| p.as_array())
        .ok_or_else(|| invalid("no \"pads\""))?;
    let track = object
        .get("track")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_owned();
    let mut pads: Vec<Pad> = list
        .iter()
        .filter_map(|pad| {
            let note = pad.get("note")?.as_u64().filter(|&n| n <= 127)? as u8;
            let name = pad.get("name")?.as_str()?.trim();
            (!name.is_empty()).then(|| Pad {
                note,
                name: name.to_owned(),
            })
        })
        .collect();
    pads.sort_by_key(|pad| pad.note);
    pads.dedup_by_key(|pad| pad.note);
    Ok(Reply { track, pads })
}

/// For each row name, the note of the pad with the same name or a name that means the same drum,
/// or None. Exactly the same name (ignoring case, spaces and dashes) first; then the same kind of
/// drum, preferring a pad no other row took, then the same number ("Kick 2" ↔ "BD 2").
pub fn match_rows(names: &[String], pads: &[Pad]) -> Vec<Option<u8>> {
    // Without the kit's name, so "Closed Hat" (a row named after the pad, the kit name already
    // taken out) is the same name as "Closed Hat Berlin 512", and "512" is no pad number.
    let kit = kit_words(pads);
    let words = |name: &str| {
        let all = words(name);
        let own: Vec<String> = all.iter().filter(|w| !kit.contains(w)).cloned().collect();
        if own.is_empty() {
            all
        } else {
            own
        }
    };
    let pad_words: Vec<Vec<String>> = pads.iter().map(|pad| words(&pad.name)).collect();
    let pad_kinds: Vec<Option<Kind>> = pad_words.iter().map(|w| kind_of(w)).collect();
    let mut taken = vec![false; pads.len()];
    let mut result = vec![None; names.len()];

    // Same name first, so a row named exactly like a pad gets that pad before a synonym takes it.
    let row_words: Vec<Vec<String>> = names.iter().map(|name| words(name)).collect();
    for (row, words) in row_words.iter().enumerate() {
        if words.is_empty() {
            continue;
        }
        if let Some(i) = (0..pads.len()).find(|&i| &pad_words[i] == words) {
            result[row] = Some(pads[i].note);
            taken[i] = true;
        }
    }
    for (row, words) in row_words.iter().enumerate() {
        if result[row].is_some() {
            continue;
        }
        let Some(kind) = kind_of(words) else { continue };
        let number = number_of(words);
        // Only a plain name ("Kick", "BD", "Bass Drum") shares a pad another row has: those are
        // the same drum written twice. "Snare 2" or "Electric Snare" is a drum of its own, so it
        // takes a free pad of its kind or none.
        let plain = is_plain(words, kind);
        let best = (0..pads.len())
            .filter(|&i| plain || !taken[i])
            .filter_map(|i| {
                let score = pad_kinds[i].and_then(|k| kind.closeness(k))?;
                // Lower is better: kind, then free, then the same number, then note order.
                let other_number = number != number_of(&pad_words[i]);
                Some(((score, taken[i], other_number), i))
            })
            .min();
        if let Some((_, i)) = best {
            result[row] = Some(pads[i].note);
            taken[i] = true;
        }
    }
    result
}

/// Kinds of drum, for matching names that mean the same thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Kick,
    Snare,
    Rim,
    Clap,
    Snap,
    ClosedHat,
    OpenHat,
    PedalHat,
    Ride,
    RideBell,
    Crash,
    Splash,
    China,
    /// A tom with no place given ("Tom"): any tom will do.
    Tom,
    HighTom,
    MidTom,
    LowTom,
    FloorTom,
    Cowbell,
    Tambourine,
    Shaker,
    Maracas,
    Clave,
    Conga,
    Bongo,
    Timbale,
    Agogo,
    Cabasa,
    Guiro,
    Perc,
}

impl Kind {
    fn is_tom(self) -> bool {
        matches!(
            self,
            Kind::Tom | Kind::HighTom | Kind::MidTom | Kind::LowTom | Kind::FloorTom
        )
    }

    /// 0 for the same kind, 1 for "Tom" against a particular tom, None otherwise.
    fn closeness(self, other: Kind) -> Option<u8> {
        if self == other {
            Some(0)
        } else if self.is_tom() && other.is_tom() && (self == Kind::Tom || other == Kind::Tom) {
            Some(1)
        } else {
            None
        }
    }
}

/// Names (as words, see [`words`]) for each kind. The longest one found in a name decides, so
/// "HH Open" is an open hat, not the closed one plain "HH" means.
const SYNONYMS: &[(Kind, &[&str])] = &[
    (
        Kind::Kick,
        &[
            "kick",
            "bd",
            "bass drum",
            "bassdrum",
            "kick drum",
            "kik",
            "kck",
            "bastrumma",
            "baskagge",
        ],
    ),
    (
        Kind::Snare,
        &[
            "snare",
            "sd",
            "snare drum",
            "snr",
            "sn",
            "virvel",
            "virveltrumma",
        ],
    ),
    (
        Kind::Rim,
        &[
            "rim",
            "rimshot",
            "rim shot",
            "rs",
            "side stick",
            "sidestick",
            "cross stick",
            "crossstick",
            "x stick",
            "xstick",
            "stick",
            "rim click",
            "rimclick",
            "snare rim",
        ],
    ),
    (
        Kind::Clap,
        &[
            "clap",
            "claps",
            "hand clap",
            "handclap",
            "cp",
            "clp",
            "handklapp",
        ],
    ),
    (Kind::Snap, &["snap", "finger snap", "fingersnap"]),
    (
        Kind::ClosedHat,
        &[
            "hh",
            "hat",
            "hihat",
            "hi hat",
            "hh closed",
            "closed hat",
            "closed hh",
            "closed hihat",
            "closed hi hat",
            "hat closed",
            "hihat closed",
            "hi hat closed",
            "ch",
            "chh",
            "hhc",
            "cl hat",
            "cl hh",
        ],
    ),
    (
        Kind::OpenHat,
        &[
            "hh open",
            "open hat",
            "open hh",
            "open hihat",
            "open hi hat",
            "hat open",
            "hihat open",
            "hi hat open",
            "oh",
            "ohh",
            "hho",
            "op hat",
            "op hh",
        ],
    ),
    (
        Kind::PedalHat,
        &[
            "pedal hat",
            "pedal hh",
            "pedal hihat",
            "pedal hi hat",
            "hh pedal",
            "hat pedal",
            "hihat pedal",
            "hi hat pedal",
            "foot hat",
            "ph",
            "phh",
            "hhp",
        ],
    ),
    (Kind::Ride, &["ride", "rd", "ride cymbal", "rc"]),
    (Kind::RideBell, &["ride bell", "bell"]),
    (
        Kind::Crash,
        &["crash", "cr", "crash cymbal", "cymbal", "cym", "cy"],
    ),
    (Kind::Splash, &["splash", "splash cymbal"]),
    (Kind::China, &["china", "china cymbal"]),
    (Kind::Tom, &["tom", "puka"]),
    (
        Kind::HighTom,
        &[
            "tom 1",
            "high tom",
            "hi tom",
            "tom hi",
            "tom high",
            "ht",
            "hi tom 1",
            "high tom 1",
            "hightom",
            "tom h",
        ],
    ),
    (
        Kind::MidTom,
        &[
            "tom 2",
            "mid tom",
            "tom mid",
            "mt",
            "low mid tom",
            "hi mid tom",
            "high mid tom",
            "midtom",
            "tom m",
        ],
    ),
    (
        Kind::LowTom,
        &[
            "tom 3", "low tom", "lo tom", "tom low", "tom lo", "lt", "lowtom", "tom l",
        ],
    ),
    (
        Kind::FloorTom,
        &[
            "tom 4",
            "floor tom",
            "high floor tom",
            "low floor tom",
            "ft",
            "floortom",
            "golvpuka",
        ],
    ),
    (Kind::Cowbell, &["cowbell", "cow bell", "cb", "koskälla"]),
    (
        Kind::Tambourine,
        &["tambourine", "tamb", "tambo", "tamburin"],
    ),
    (Kind::Shaker, &["shaker", "shk", "shake"]),
    (Kind::Maracas, &["maracas", "maraca"]),
    (Kind::Clave, &["clave", "claves", "cl"]),
    (Kind::Conga, &["conga", "congas", "hi conga", "low conga"]),
    (Kind::Bongo, &["bongo", "bongos", "hi bongo", "low bongo"]),
    (Kind::Timbale, &["timbale", "timbales"]),
    (Kind::Agogo, &["agogo"]),
    (Kind::Cabasa, &["cabasa"]),
    (Kind::Guiro, &["guiro"]),
    (Kind::Perc, &["perc", "percussion"]),
];

/// Is the whole name one of `kind`'s synonyms (nothing else in it)?
fn is_plain(name: &[String], kind: Kind) -> bool {
    SYNONYMS
        .iter()
        .filter(|(k, _)| *k == kind)
        .flat_map(|(_, names)| names.iter())
        .any(|synonym| synonym.split(' ').eq(name.iter().map(String::as_str)))
}

/// The kind of drum a name means, from the longest synonym in it (in words; on a tie, the one
/// with more letters, so "tom 1" beats "tom").
fn kind_of(name: &[String]) -> Option<Kind> {
    SYNONYMS
        .iter()
        .flat_map(|(kind, names)| names.iter().map(move |n| (*kind, n)))
        .filter_map(|(kind, synonym)| {
            let synonym: Vec<&str> = synonym.split(' ').collect();
            let found = name
                .windows(synonym.len())
                .any(|w| w.iter().zip(&synonym).all(|(a, b)| a == b));
            found.then(|| ((synonym.len(), synonym.concat().len()), kind))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, kind)| kind)
}

/// The kit's own name in its pad names: the words (as from [`words`]) that nearly every pad has,
/// like "berlin" and "512" in "Hi-Hat Berlin 512 Closed". At least 80 % of the pads, of a kit of
/// at least 3; never a word that names a drum ("Tom" in a kit of toms stays).
pub(crate) fn kit_words(pads: &[Pad]) -> Vec<String> {
    if pads.len() < 3 {
        return Vec::new();
    }
    let need = (pads.len() * 4).div_ceil(5);
    let lists: Vec<Vec<String>> = pads.iter().map(|pad| words(&pad.name)).collect();
    let mut kit: Vec<String> = Vec::new();
    for word in lists.iter().flatten() {
        if kit.contains(word) || kind_of(std::slice::from_ref(word)).is_some() {
            continue;
        }
        if lists.iter().filter(|list| list.contains(word)).count() >= need {
            kit.push(word.clone());
        }
    }
    kit
}

/// `name` without the kit's words ([`kit_words`]): "Hi-Hat Berlin 512 Closed" → "Hi-Hat Closed".
/// Whole space-separated parts go, and separators ("-", "|") left at the ends or doubled. A name
/// that would be left empty stays as it is.
pub(crate) fn without_kit_words(name: &str, kit: &[String]) -> String {
    if kit.is_empty() {
        return name.to_owned();
    }
    let mut kept: Vec<&str> = Vec::new();
    for part in name.split_whitespace() {
        let part_words = words(part);
        if !part_words.is_empty() && part_words.iter().all(|w| kit.contains(w)) {
            continue;
        }
        // A separator right after another (or first) adds nothing.
        let previous_separator = kept.last().is_none_or(|last| words(last).is_empty());
        if part_words.is_empty() && previous_separator {
            continue;
        }
        kept.push(part);
    }
    while kept.last().is_some_and(|last| words(last).is_empty()) {
        kept.pop();
    }
    if kept.is_empty() {
        name.to_owned()
    } else {
        kept.join(" ")
    }
}

/// The last number in a name ("Tom 2" → 2), to tell pads of the same kind apart.
fn number_of(name: &[String]) -> Option<u32> {
    name.iter().rev().find_map(|word| word.parse().ok())
}

/// A name as lowercase words: split at spaces and punctuation, between a lowercase letter and a
/// capital ("ClosedHat"), at the end of a run of capitals ("HHClosed") and between letters and
/// digits ("Tom1").
pub(crate) fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            continue;
        }
        if let Some(&previous) = i.checked_sub(1).map(|j| &chars[j]) {
            let next = chars.get(i + 1).copied();
            let boundary = (previous.is_lowercase() && c.is_uppercase())
                || (previous.is_uppercase()
                    && c.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
                || (previous.is_alphabetic() && c.is_numeric())
                || (previous.is_numeric() && c.is_alphabetic());
            if boundary && !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        }
        word.extend(c.to_lowercase());
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pads(list: &[(u8, &str)]) -> Vec<Pad> {
        list.iter()
            .map(|&(note, name)| Pad {
                note,
                name: name.to_owned(),
            })
            .collect()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn names_split_into_lowercase_words() {
        assert_eq!(words("HH Closed"), ["hh", "closed"]);
        assert_eq!(words("HHClosed"), ["hh", "closed"]);
        assert_eq!(words("ClosedHat"), ["closed", "hat"]);
        assert_eq!(words("hi-hat_open"), ["hi", "hat", "open"]);
        assert_eq!(words("Tom1"), ["tom", "1"]);
        assert_eq!(words("  KICK  2 "), ["kick", "2"]);
        assert_eq!(words("Virvel Ö"), ["virvel", "ö"]);
    }

    #[test]
    fn synonyms_and_case_find_the_same_kind() {
        let kind = |name: &str| kind_of(&words(name));
        for name in [
            "Kick",
            "KICK",
            "bd",
            "BD 2",
            "Bass Drum",
            "BassDrum",
            "Bastrumma",
        ] {
            assert_eq!(kind(name), Some(Kind::Kick), "{name}");
        }
        for name in ["Snare", "SD", "snare drum", "Virvel"] {
            assert_eq!(kind(name), Some(Kind::Snare), "{name}");
        }
        for name in [
            "HH Closed",
            "Closed Hat",
            "CH",
            "closed hihat",
            "Hi-Hat",
            "HHClosed",
        ] {
            assert_eq!(kind(name), Some(Kind::ClosedHat), "{name}");
        }
        for name in ["HH Open", "Open Hat", "OH", "Open Hi-Hat", "hihat open"] {
            assert_eq!(kind(name), Some(Kind::OpenHat), "{name}");
        }
        for name in ["Tom1", "Tom 1", "High Tom", "Hi Tom"] {
            assert_eq!(kind(name), Some(Kind::HighTom), "{name}");
        }
        assert_eq!(kind("Low Tom"), Some(Kind::LowTom));
        assert_eq!(kind("High Floor Tom"), Some(Kind::FloorTom));
        assert_eq!(kind("Clap"), Some(Kind::Clap));
        assert_eq!(kind("Hand Clap"), Some(Kind::Clap));
        assert_eq!(kind("Rimshot"), Some(Kind::Rim));
        assert_eq!(kind("Rim"), Some(Kind::Rim));
        assert_eq!(kind("Ride"), Some(Kind::Ride));
        assert_eq!(kind("Ride Bell"), Some(Kind::RideBell));
        assert_eq!(kind("Crash 2"), Some(Kind::Crash));
        assert_eq!(kind("Cowbell"), Some(Kind::Cowbell));
        assert_eq!(kind("Pad 5"), None);
        assert_eq!(kind("Zap"), None);
    }

    #[test]
    fn side_stick_is_a_rim_and_never_a_clap() {
        let kind = |name: &str| kind_of(&words(name));
        for name in [
            "Side Stick",
            "SideStick",
            "Side-Stick",
            "side stick 2",
            "Cross Stick",
            "X-Stick",
            "XStick",
            "Rim",
            "Rimshot",
            "Rim Shot",
            "Rim Click",
            "RS",
            "Snare Side Stick",
            "Snare Rim",
        ] {
            assert_eq!(kind(name), Some(Kind::Rim), "{name}");
        }
        for name in ["Clap", "Hand Clap", "HandClap", "CP", "Clap 808", "Claps"] {
            assert_eq!(kind(name), Some(Kind::Clap), "{name}");
        }
        // A kit with both: each row its own pad.
        let rows = names(&["Side Stick", "Hand Clap"]);
        let both = pads(&[(37, "Rimshot"), (39, "Clap")]);
        assert_eq!(match_rows(&rows, &both), [Some(37), Some(39)]);
        let both = pads(&[(37, "Clap 909"), (39, "Rim 909"), (40, "Kick 909")]);
        assert_eq!(match_rows(&rows, &both), [Some(39), Some(37)]);
        // Without a rim pad, Side Stick has no pad: it doesn't take (or share) the clap.
        let clap_only = pads(&[(36, "Kick"), (38, "Snare"), (39, "Clap")]);
        assert_eq!(match_rows(&rows, &clap_only), [None, Some(39)]);
        assert_eq!(match_rows(&names(&["Side Stick"]), &clap_only), [None]);
        // And a clap row doesn't take a side stick pad.
        let rim_only = pads(&[(36, "Kick"), (37, "Side Stick"), (38, "Snare")]);
        assert_eq!(match_rows(&names(&["Clap"]), &rim_only), [None]);
    }

    #[test]
    fn rows_get_the_pad_that_means_the_same_drum() {
        let pads = pads(&[
            (36, "BD"),
            (37, "Rimshot"),
            (38, "SD"),
            (39, "Hand Clap"),
            (42, "Closed Hat"),
            (46, "Open Hat"),
            (48, "High Tom"),
            (45, "Low Tom"),
            (49, "Crash"),
            (51, "Ride"),
            (60, "Zap"),
        ]);
        let rows = names(&[
            "Kick",
            "SNARE",
            "hh closed",
            "HH Open",
            "Tom1",
            "tom 3",
            "Clap",
            "Rim",
            "zap",
            "Ride",
            "Crash",
            "Cowbell",
            "Pad 5",
            "",
        ]);
        assert_eq!(
            match_rows(&rows, &pads),
            [
                Some(36),
                Some(38),
                Some(42),
                Some(46),
                Some(48),
                Some(45),
                Some(39),
                Some(37),
                Some(60),
                Some(51),
                Some(49),
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn same_name_wins_then_number_then_a_free_pad() {
        let pads = pads(&[
            (36, "Kick"),
            (35, "Kick 2"),
            (40, "Snare"),
            (38, "Snare Drum"),
        ]);
        // "Snare Drum" by name, so "Snare" gets the plain snare even though it comes later.
        // "Kick 3" is a kick of its own: with both kick pads taken, it gets none (it doesn't
        // join another row's pad).
        let rows = names(&["Kick 2", "Kick", "Snare Drum", "Snare", "Kick 3"]);
        assert_eq!(
            match_rows(&rows, &pads),
            [Some(35), Some(36), Some(38), Some(40), None]
        );
        // A plain name is the same drum written another way: it shares the pad.
        let rows = names(&["Kick", "BD", "Bass Drum", "Snare 2"]);
        let one_each = super::tests::pads(&[(36, "Kick"), (38, "Snare")]);
        assert_eq!(
            match_rows(&rows, &one_each),
            [Some(36), Some(36), Some(36), Some(38)]
        );
        let rows = names(&["Snare", "Electric Snare", "Snare 2"]);
        assert_eq!(match_rows(&rows, &one_each), [Some(38), None, None]);
        // Two rows of the same kind take different pads while there are any.
        let pads = super::tests::pads(&[(42, "CH"), (44, "Closed Hat 2")]);
        let rows = names(&["HH Closed", "HH Closed"]);
        assert_eq!(match_rows(&rows, &pads), [Some(42), Some(44)]);
    }

    #[test]
    fn a_plain_tom_takes_any_tom_and_a_particular_tom_only_its_own() {
        let pads = pads(&[(47, "Mid Tom"), (43, "Floor Tom")]);
        assert_eq!(
            match_rows(&names(&["Tom", "High Tom", "Floor Tom"]), &pads),
            [Some(47), None, Some(43)]
        );
    }

    #[test]
    fn a_reply_is_read_with_its_letters_whole() {
        let json = r#"{"track":"Trummor åäö","pads":[
            {"note":38,"name":"Virvel"},{"note":36,"name":"Bastrumma Ö"},
            {"note":200,"name":"Too high"},{"note":40,"name":""},{"note":41},
            {"note":42,"name":"  HH  "},{"note":36,"name":"Twice"}]}"#;
        let reply = parse_reply(json.as_bytes()).unwrap();
        assert_eq!(reply.track, "Trummor åäö");
        assert_eq!(
            reply.pads,
            pads(&[(36, "Bastrumma Ö"), (38, "Virvel"), (42, "HH")])
        );
        let empty = parse_reply(br#"{"track":"Bas","pads":[]}"#).unwrap();
        assert_eq!((empty.track.as_str(), empty.pads.len()), ("Bas", 0));
        assert_eq!(parse_reply(br#"{"pads":[]}"#).unwrap().track, "");
        for bad in [&b"nonsense"[..], b"[1,2]", br#"{"track":"x"}"#, b"\xff\xfe"] {
            assert!(matches!(parse_reply(bad), Err(FetchError::Invalid(_))));
        }
    }

    #[test]
    fn fetch_asks_on_the_port_and_reads_the_reply() {
        // A stand-in for the script: reads the request, answers on the port it names.
        let helper = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = helper.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let mut buffer = [0; 256];
            let (len, _) = helper.recv_from(&mut buffer).unwrap();
            let text = std::str::from_utf8(&buffer[..len]).unwrap().to_owned();
            let reply_port: u16 = text
                .strip_prefix("DRUMANY-PADS 1 ")
                .unwrap()
                .parse()
                .unwrap();
            let json = r#"{"track":"Trummor","pads":[{"note":36,"name":"Kick"}]}"#;
            helper
                .send_to(json.as_bytes(), ("127.0.0.1", reply_port))
                .unwrap();
            text
        });
        let reply = fetch(port, Duration::from_secs(5)).unwrap();
        assert!(thread.join().unwrap().starts_with("DRUMANY-PADS 1 "));
        assert_eq!(reply.track, "Trummor");
        assert_eq!(reply.pads, pads(&[(36, "Kick")]));
    }

    #[test]
    fn a_closed_port_or_a_reset_connection_is_no_reply() {
        use std::io::{Error, ErrorKind};
        // Windows: a UDP reply to a port nobody listens on comes back as "connection reset"
        // (os error 10054), not as a timeout.
        for kind in [
            ErrorKind::ConnectionReset,
            ErrorKind::ConnectionRefused,
            ErrorKind::HostUnreachable,
            ErrorKind::NetworkUnreachable,
            ErrorKind::TimedOut,
            ErrorKind::WouldBlock,
        ] {
            assert_eq!(received(Error::from(kind)), FetchError::NoReply, "{kind:?}");
        }
        #[cfg(windows)]
        assert_eq!(
            received(Error::from_raw_os_error(10054)),
            FetchError::NoReply
        );
        // Anything else is still a network error.
        assert!(matches!(
            received(Error::from(ErrorKind::PermissionDenied)),
            FetchError::Network(_)
        ));
    }

    #[test]
    fn no_reply_in_time_is_no_reply() {
        // Something is on the port but never answers (the script missing looks the same).
        let silent = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = silent.local_addr().unwrap().port();
        let started = std::time::Instant::now();
        assert_eq!(
            fetch(port, Duration::from_millis(100)),
            Err(FetchError::NoReply)
        );
        assert!(started.elapsed() < Duration::from_secs(2));
        // Nothing on the port at all.
        drop(silent);
        assert_eq!(
            fetch(port, Duration::from_millis(100)),
            Err(FetchError::NoReply)
        );
    }
}
