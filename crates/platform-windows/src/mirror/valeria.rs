//! What an iPhone and a Mac say to each other over a cable while the Mac records the screen of the phone. Written from the
//! facts that Daniel Paulus found out for quicktime_video_hack (MIT). Here are only the words; what carries them and what
//! draws the pictures is elsewhere.

/// Four letters, as they stand in a number.
const fn word(w: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*w)
}
const PING: u32 = word(b"ping");
const SYNC: u32 = word(b"sync");
const ASYN: u32 = word(b"asyn");
const RPLY: u32 = word(b"rply");
/// Stands where no clock is meant.
const NO_CLOCK: u64 = 1;
/// A picture is large, but nothing of this is as large as that.
const MOST: usize = 24 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// To be sent to the phone as it is.
    Send(Vec<u8>),
    /// How the pictures that follow are coded. The parts of it that a decoder has to have first, each without a length.
    Format { hevc: bool, size: (u32, u32), sets: Vec<Vec<u8>> },
    /// One picture: parts, each after its length in four bytes, the highest first. When it is to be seen, in seconds.
    Picture { data: Vec<u8>, at: f64 },
    /// Two channels of sixteen bits, 48000 a second.
    Sound(Vec<u8>),
    /// The phone has ended it.
    Over,
}

/// Cuts what comes over the line into what was said.
#[derive(Default)]
pub struct Line(Vec<u8>);
impl Line {
    /// Nothing where the line brings nonsense, after which nothing on it can be read.
    pub fn take(&mut self, more: &[u8]) -> Option<Vec<Vec<u8>>> {
        self.0.extend_from_slice(more);
        let (mut all, mut at) = (Vec::new(), 0);
        while let Some(len) = u32_at(&self.0, at) {
            let len = len as usize;
            if !(8..=MOST).contains(&len) {
                return None;
            }
            let Some(one) = self.0.get(at..at + len) else { break };
            all.push(one.to_vec());
            at += len;
        }
        self.0.drain(..at);
        Some(all)
    }
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

// ---- what is written

fn record(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(8 + body.len());
    b.extend((8 + body.len() as u32).to_le_bytes());
    b.extend(word(kind).to_le_bytes());
    b.extend(body);
    b
}
enum Value<'a> {
    Yes,
    Small(u32),
    Float(f64),
    Text(&'a str),
    Bytes(&'a [u8]),
    More(Vec<u8>),
}
fn dict(entries: &[(&str, Value)]) -> Vec<u8> {
    let one = |(key, value): &(&str, Value)| {
        let mut b = record(b"strk", key.as_bytes());
        b.extend(match value {
            Value::Yes => record(b"bulv", &[1]),
            Value::Small(n) => record(b"nmbv", &[&[3], &n.to_le_bytes()[..]].concat()),
            Value::Float(n) => record(b"nmbv", &[&[6], &n.to_le_bytes()[..]].concat()),
            Value::Text(t) => record(b"strv", t.as_bytes()),
            Value::Bytes(d) => record(b"datv", d),
            Value::More(d) => d.clone(),
        });
        record(b"keyv", &b)
    };
    record(b"dict", &entries.iter().flat_map(one).collect::<Vec<u8>>())
}
fn whole(parts: &[&[u8]]) -> Vec<u8> {
    let len = 4 + parts.iter().map(|p| p.len()).sum::<usize>() as u32;
    let mut b = len.to_le_bytes().to_vec();
    parts.iter().for_each(|p| b.extend(*p));
    b
}
fn tell(clock: u64, kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    whole(&[&ASYN.to_le_bytes(), &clock.to_le_bytes(), &word(kind).to_le_bytes(), body])
}
fn reply(to: u64, body: &[u8]) -> Vec<u8> {
    whole(&[&RPLY.to_le_bytes(), &to.to_le_bytes(), &[0; 4], body])
}
fn ping() -> Vec<u8> {
    whole(&[&PING.to_le_bytes(), &0x0000_0001_0000_0000u64.to_le_bytes()])
}
/// This computer as a display, so large. The phone sends its own size whatever stands here.
fn display() -> Vec<u8> {
    let size = dict(&[("Width", Value::Float(1920.0)), ("Height", Value::Float(1200.0))]);
    dict(&[("Valeria", Value::Yes), ("HEVCDecoderSupports444", Value::Yes), ("DisplaySize", Value::More(size))])
}
fn speaker() -> Vec<u8> {
    let mut f = 48000f64.to_le_bytes().to_vec();
    f.extend([word(b"lpcm"), 12, 4, 1, 4, 2, 16, 0].iter().flat_map(|n| n.to_le_bytes()));
    f.extend([48000f64; 2].iter().flat_map(|n| n.to_le_bytes()));
    dict(&[
        ("BufferAheadInterval", Value::Float(0.073)),
        ("deviceUID", Value::Text("Valeria")),
        ("ScreenLatency", Value::Float(0.04)),
        ("formats", Value::Bytes(&f)),
        ("EDIDAC3Support", Value::Small(0)),
        ("deviceName", Value::Text("Valeria")),
    ])
}

// ---- what is read

/// The records that lie one after the other in there.
struct Records<'a>(&'a [u8]);
impl<'a> Iterator for Records<'a> {
    type Item = (u32, &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let len = u32_at(self.0, 0)? as usize;
        let one = self.0.get(..len).filter(|o| o.len() >= 8)?;
        self.0 = &self.0[len..];
        Some((u32_at(one, 4)?, &one[8..]))
    }
}
fn find<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    Records(b).find(|r| r.0 == word(kind)).map(|r| r.1)
}
/// What stands under a number in a list of keys and values.
fn under(b: &[u8], key: u16) -> Option<(u32, &[u8])> {
    Records(b).filter(|r| r.0 == word(b"keyv")).find_map(|(_, one)| {
        let mut both = Records(one);
        let (kind, k) = both.next()?;
        (kind == word(b"idxk") && k.get(..2)? == key.to_le_bytes()).then(|| both.next())?
    })
}
/// A moment, as a count of parts of a second.
fn moment(b: &[u8]) -> Option<f64> {
    let scale = u32_at(b, 8)?;
    (scale > 0).then_some(u64_at(b, 0)? as i64 as f64 / f64::from(scale))
}
/// How the pictures are coded, from what describes them.
fn format(b: &[u8]) -> Option<Out> {
    let hevc = u32_at(find(b, b"codc")?, 0)? == word(b"hvc1");
    let v = find(b, b"vdim")?;
    let size = (u32_at(v, 0)?, u32_at(v, 4)?);
    let atoms = under(find(b, b"extn")?, 49)?.1;
    // The one that is there is of the kind that the coding needs.
    let config = under(atoms, 105)?.1;
    let sets = if hevc { hevc_sets(config) } else { avc_sets(config) }?;
    Some(Out::Format { hevc, size, sets })
}
fn part<'a>(b: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let len = usize::from(u16::from_be_bytes(b.get(*at..*at + 2)?.try_into().ok()?));
    let one = b.get(*at + 2..*at + 2 + len)?;
    *at += 2 + len;
    Some(one)
}
/// "avcC": six bytes with the number of the one kind in the last, those, and then the other kind.
fn avc_sets(b: &[u8]) -> Option<Vec<Vec<u8>>> {
    let (mut all, mut at) = (Vec::new(), 6);
    for _ in 0..b.get(5)? & 0x1F {
        all.push(part(b, &mut at)?.to_vec());
    }
    let more = *b.get(at)?;
    at += 1;
    for _ in 0..more {
        all.push(part(b, &mut at)?.to_vec());
    }
    (!all.is_empty()).then_some(all)
}
/// "hvcC": the same in 22 bytes, and then a list of kinds with some of each.
fn hevc_sets(b: &[u8]) -> Option<Vec<Vec<u8>>> {
    let (mut all, mut at) = (Vec::new(), 23);
    for _ in 0..*b.get(22)? {
        let n = u16::from_be_bytes(b.get(at + 1..at + 3)?.try_into().ok()?);
        at += 3;
        for _ in 0..n {
            all.push(part(b, &mut at)?.to_vec());
        }
    }
    (!all.is_empty()).then_some(all)
}

/// One such talk, from its beginning to its end.
#[derive(Default)]
pub struct Talk {
    sound: u64,
    picture: u64,
    /// When the clock began that the phone asks for, and the first sound: here and there, in seconds.
    clock: Option<f64>,
    first: Option<(f64, f64)>,
    last: (f64, f64),
}
impl Talk {
    /// `now` counts seconds from any beginning. Nothing that is not understood ends it.
    pub fn hear(&mut self, b: &[u8], now: f64) -> Vec<Out> {
        self.answer(b, now).unwrap_or_default()
    }
    fn answer(&mut self, b: &[u8], now: f64) -> Option<Vec<Out>> {
        let kind = u32_at(b, 4)?;
        if kind == PING {
            return Some(vec![Out::Send(ping())]);
        }
        let (clock, what) = (u64_at(b, 8)?, u32_at(b, 16)?.to_be_bytes());
        if kind == ASYN {
            return Some(self.told(&what, b.get(20..)?, now));
        }
        if kind != SYNC {
            return None;
        }
        let to = u64_at(b, 20)?;
        let body = b.get(28..)?;
        let mut out = Vec::new();
        let mut send = |b: Vec<u8>| out.push(Out::Send(b));
        match &what {
            b"cwpa" => {
                self.sound = u64_at(body, 0)?;
                send(tell(NO_CLOCK, b"hpd1", &display()));
                send(tell(NO_CLOCK, b"hpd1", &display()));
                send(reply(to, &(self.sound + 1000).to_le_bytes()));
                send(tell(self.sound, b"hpa1", &speaker()));
            }
            b"cvrp" => {
                self.picture = u64_at(body, 0)?;
                send(tell(self.picture, b"need", &[]));
                send(reply(to, &(self.picture + 0x1000AF).to_le_bytes()));
                if let Some(f) = find(body.get(8..)?, b"dict").and_then(described) {
                    out.push(f);
                }
            }
            b"clok" => {
                self.clock = Some(now);
                send(reply(to, &(clock + 0x10000).to_le_bytes()));
            }
            b"time" => {
                let ns = ((now - self.clock.unwrap_or(now)) * 1e9) as u64;
                let time = [&ns.to_le_bytes()[..], &1_000_000_000u32.to_le_bytes(), &1u32.to_le_bytes(), &[0; 8]];
                send(reply(to, &time.concat()));
            }
            b"afmt" => send(reply(to, &dict(&[("Error", Value::Small(0))]))),
            b"skew" => send(reply(to, &self.skew().to_le_bytes())),
            b"og! " | b"go! " => send(reply(to, &[0; 4])),
            b"stop" => {
                send(reply(to, &[0; 4]));
                out.push(Out::Over);
            }
            // Whoever is not answered waits for ever.
            _ => send(reply(to, &[0; 4])),
        }
        Some(out)
    }
    fn told(&mut self, what: &[u8; 4], body: &[u8], now: f64) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(s) = find(body, b"sbuf") else { return out };
        let at = find(s, b"opts").and_then(moment).unwrap_or(now);
        match what {
            b"feed" => {
                out.extend(find(s, b"fdsc").and_then(format));
                if let Some(data) = find(s, b"sdat").filter(|d| !d.is_empty()) {
                    out.push(Out::Picture { data: data.to_vec(), at });
                }
                // The next one is only sent when it is asked for.
                out.push(Out::Send(tell(self.picture, b"need", &[])));
            }
            b"eat!" => {
                self.first.get_or_insert((now, at));
                self.last = (now, at);
                out.extend(find(s, b"sdat").map(|d| Out::Sound(d.to_vec())));
            }
            _ => {}
        }
        out
    }
    /// How many of its samples go into a second of the clock here.
    fn skew(&self) -> f64 {
        let Some(first) = self.first else { return 48000.0 };
        let (here, there) = (self.last.0 - first.0, self.last.1 - first.1);
        if here < 0.5 || there < 0.5 {
            return 48000.0;
        }
        (48000.0 * here / there).clamp(47000.0, 49000.0)
    }
    /// What is said so that the phone ends it.
    pub fn leave(&self) -> Vec<Vec<u8>> {
        vec![tell(self.sound, b"hpa0", &[]), tell(NO_CLOCK, b"hpd0", &[])]
    }
}
/// The first description comes in a dictionary, whatever it is called there.
fn described(d: &[u8]) -> Option<Out> {
    Records(d).filter(|r| r.0 == word(b"keyv")).find_map(|(_, one)| find(one, b"fdsc").and_then(format))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn ask(clock: u64, kind: &[u8; 4], id: u64, body: &[u8]) -> Vec<u8> {
        whole(&[&SYNC.to_le_bytes(), &clock.to_le_bytes(), &word(kind).to_le_bytes(), &id.to_le_bytes(), body])
    }
    fn sent(out: &[Out]) -> Vec<&[u8]> {
        out.iter().filter_map(|o| if let Out::Send(b) = o { Some(&b[..]) } else { None }).collect()
    }

    #[test]
    fn what_is_said_has_the_known_form() {
        assert_eq!(hex(&ping()), "10000000676e69700000000001000000");
        assert_eq!(
            hex(&tell(0x1_1353_8DA0, b"need", &[])),
            "140000006e7973 61a08d531301000000 6465656e".replace(' ', "")
        );
        // As long as they are known to be.
        assert_eq!((display().len(), speaker().len()), (199, 317));
        assert_eq!(reply(7, &dict(&[("Error", Value::Small(0))])).len(), 62);
    }
    #[test]
    fn it_answers_every_question_in_order() {
        let mut t = Talk::default();
        let out = t.hear(&ask(1, b"cwpa", 9, &0x500u64.to_le_bytes()), 0.0);
        let s = sent(&out);
        assert_eq!(s.iter().map(|b| b.len()).collect::<Vec<_>>(), [219, 219, 28, 337]);
        assert_eq!((u64_at(s[2], 8), u64_at(s[2], 20), u64_at(s[3], 8)), (Some(9), Some(0x500 + 1000), Some(0x500)));
        let out = t.hear(&ask(1, b"cvrp", 10, &[&0x900u64.to_le_bytes()[..], &dict(&[])].concat()), 0.1);
        assert_eq!((u64_at(sent(&out)[0], 8), sent(&out)[0].len()), (Some(0x900), 20));
        t.hear(&ask(0x33, b"clok", 11, &[]), 1.0);
        let out = t.hear(&ask(0x33, b"time", 12, &[]), 3.5);
        assert_eq!((u64_at(sent(&out)[0], 20), sent(&out)[0].len()), (Some(2_500_000_000), 44));
        assert_eq!(t.hear(&ask(1, b"stop", 13, &[]), 4.0).last(), Some(&Out::Over));
        // Nonsense is passed over.
        assert!(t.hear(&[1, 2, 3], 4.0).is_empty() && t.hear(&whole(&[&[9; 40]]), 4.0).is_empty());
    }
    #[test]
    fn a_picture_and_how_it_is_coded_are_found() {
        let avcc = [&[1, 0x64, 0, 0x33, 0xFF, 0xE1, 0, 3, 0x67, 1, 2, 1, 0, 2, 0x68, 9][..]].concat();
        let key = |n: u16, v: Vec<u8>| record(b"keyv", &[record(b"idxk", &n.to_le_bytes()), v].concat());
        let atoms = record(b"dict", &key(105, record(b"datv", &avcc)));
        let fdsc = [
            record(b"mdia", &word(b"vide").to_le_bytes()),
            record(b"vdim", &[1170u32.to_le_bytes(), 2532u32.to_le_bytes()].concat()),
            record(b"codc", &word(b"avc1").to_le_bytes()),
            record(b"extn", &key(49, atoms)),
        ]
        .concat();
        let time = [&90_000u64.to_le_bytes()[..], &60_000u32.to_le_bytes(), &[1, 0, 0, 0], &[0; 8]].concat();
        let nal = [0, 0, 0, 2, 0x65, 0xAA];
        let s = [record(b"opts", &time), record(b"sdat", &nal), record(b"fdsc", &fdsc)].concat();
        let b = tell(5, b"feed", &record(b"sbuf", &s));
        // In pieces, as a line may bring it.
        let mut line = Line::default();
        assert!(line.take(&b[..30]).unwrap().is_empty());
        let all = line.take(&[&b[30..], &ping()[..]].concat()).unwrap();
        assert_eq!(all.len(), 2);
        let out = Talk::default().hear(&all[0], 0.0);
        let sets = vec![vec![0x67, 1, 2], vec![0x68, 9]];
        assert_eq!(out[0], Out::Format { hevc: false, size: (1170, 2532), sets });
        assert_eq!(out[1], Out::Picture { data: nal.to_vec(), at: 1.5 });
        assert_eq!(sent(&out).len(), 1);
        assert!(line.take(&[0xFF; 8]).is_none());
    }
}
