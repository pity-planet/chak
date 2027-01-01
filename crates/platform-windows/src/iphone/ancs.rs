//! What an iPhone says over its Notification Center Service, taken apart. Nothing here talks to a device.

/// What is asked of a notice, in the order it is answered in, and the most bytes of it.
const ASKED: [(u8, Option<u16>); 7] =
    [(0, None), (1, Some(180)), (2, Some(180)), (3, Some(900)), (5, None), (6, None), (7, None)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Added,
    Changed,
    Gone,
}
/// One line of the notification source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub event: Event,
    pub flags: u8,
    pub category: u8,
    pub uid: u32,
}
impl Line {
    pub fn read(b: &[u8]) -> Option<Self> {
        let &[event, flags, category, _, a, b, c, d] = b else { return None };
        let event = match event {
            0 => Event::Added,
            1 => Event::Changed,
            2 => Event::Gone,
            _ => return None,
        };
        Some(Self { event, flags, category, uid: u32::from_le_bytes([a, b, c, d]) })
    }
    pub fn silent(self) -> bool {
        self.flags & 1 != 0
    }
    /// It was there before this computer asked.
    pub fn old(self) -> bool {
        self.flags & 4 != 0
    }
    pub fn yes(self) -> bool {
        self.flags & 8 != 0
    }
    pub fn no(self) -> bool {
        self.flags & 16 != 0
    }
    pub fn rings(self) -> bool {
        self.category == 1
    }
}

pub fn ask_notice(uid: u32) -> Vec<u8> {
    let mut b = vec![0];
    b.extend(uid.to_le_bytes());
    for (id, most) in ASKED {
        b.push(id);
        b.extend(most.map(u16::to_le_bytes).into_iter().flatten());
    }
    b
}
pub fn ask_app(id: &str) -> Vec<u8> {
    let mut b = vec![1];
    b.extend(id.bytes().filter(|&c| c != 0));
    b.extend([0, 0]);
    b
}
pub fn act(uid: u32, yes: bool) -> Vec<u8> {
    let mut b = vec![2];
    b.extend(uid.to_le_bytes());
    b.push(u8::from(!yes));
    b
}

/// Texts are cut by the phone at a number of bytes, maybe within a letter.
fn text(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let s = s.trim_end_matches('\u{fffd}').trim();
    s.chars().filter(|c| !c.is_control() || *c == '\n').collect()
}
/// `None` while more of the answer has to come.
fn part<'a>(b: &'a [u8], at: &mut usize, id: u8) -> Option<Result<&'a [u8], ()>> {
    let head = b.get(*at..*at + 3)?;
    if head[0] != id {
        return Some(Err(()));
    }
    let len = usize::from(u16::from_le_bytes([head[1], head[2]]));
    let body = b.get(*at + 3..*at + 3 + len)?;
    *at += 3 + len;
    Some(Ok(body))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Words {
    pub app: String,
    pub title: String,
    pub subtitle: String,
    pub text: String,
    pub date: String,
    pub yes: String,
    pub no: String,
}
/// The answer to `ask_notice`. `Err` when it is none, so that nobody waits for its end.
pub fn words(b: &[u8], uid: u32) -> Option<Result<Words, ()>> {
    if b.len() < 5 {
        return None;
    }
    if b[0] != 0 || b[1..5] != uid.to_le_bytes() {
        return Some(Err(()));
    }
    let mut at = 5;
    let mut all: [String; 7] = Default::default();
    for (slot, (id, _)) in all.iter_mut().zip(ASKED) {
        match part(b, &mut at, id)? {
            Ok(v) => *slot = text(v),
            Err(()) => return Some(Err(())),
        }
    }
    let [app, title, subtitle, text, date, yes, no] = all;
    Some(Ok(Words { app, title, subtitle, text, date, yes, no }))
}
pub fn app_name(b: &[u8], id: &str) -> Option<Result<String, ()>> {
    let head = 1 + id.len() + 1;
    if b.len() < head {
        return None;
    }
    if b[0] != 1 || &b[1..=id.len()] != id.as_bytes() || b[head - 1] != 0 {
        return Some(Err(()));
    }
    let mut at = head;
    Some(part(b, &mut at, 0)?.map(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(uid: u32, texts: [&str; 7]) -> Vec<u8> {
        let mut b = vec![0];
        b.extend(uid.to_le_bytes());
        for ((id, _), t) in ASKED.iter().zip(texts) {
            b.push(*id);
            b.extend(u16::try_from(t.len()).unwrap().to_le_bytes());
            b.extend(t.bytes());
        }
        b
    }
    #[test]
    fn lines_are_read() {
        let l = Line::read(&[0, 0b1_1101, 1, 1, 7, 1, 0, 0]).unwrap();
        assert_eq!((l.event, l.uid, l.category), (Event::Added, 263, 1));
        assert!(l.silent() && l.old() && l.yes() && l.no() && l.rings());
        assert_eq!(Line::read(&[2, 0, 4, 0, 1, 0, 0, 0]).unwrap().event, Event::Gone);
        assert!(Line::read(&[0, 0, 0]).is_none() && Line::read(&[9, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }
    #[test]
    fn questions_have_the_form_the_phone_wants() {
        assert_eq!(ask_notice(1)[..10], [0, 1, 0, 0, 0, 0, 1, 180, 0, 2]);
        assert_eq!(ask_app("a.b"), [1, b'a', b'.', b'b', 0, 0]);
        assert_eq!((act(2, true), act(2, false)), (vec![2, 2, 0, 0, 0, 0], vec![2, 2, 0, 0, 0, 1]));
    }
    #[test]
    fn an_answer_that_comes_in_pieces_is_waited_for() {
        let whole = answer(5, ["com.example.chat", "지민", "", "내일 봐요\n꼭", "20261228T230000", "", "지우기"]);
        for n in 0..whole.len() {
            assert!(words(&whole[..n], 5).is_none(), "{n}");
        }
        let w = words(&whole, 5).unwrap().unwrap();
        assert_eq!((w.title.as_str(), w.text.as_str(), w.no.as_str()), ("지민", "내일 봐요\n꼭", "지우기"));
        assert!(w.yes.is_empty() && words(&whole, 6).unwrap().is_err());
    }
    #[test]
    fn a_text_cut_within_a_letter_loses_only_that() {
        assert_eq!(text(&"가나".as_bytes()[..5]), "가");
    }
    #[test]
    fn names_of_apps() {
        let mut b = vec![1];
        b.extend(b"a.b\0\0\x06\0");
        assert!(app_name(&b, "a.b").is_none());
        b.extend("메모".bytes());
        assert_eq!(app_name(&b, "a.b"), Some(Ok("메모".into())));
        assert_eq!(app_name(&b, "a.c"), Some(Err(())));
    }
}
