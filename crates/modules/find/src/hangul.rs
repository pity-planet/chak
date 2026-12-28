//! Korean as it is typed: whole syllables, first consonants alone, and a last syllable that is not finished yet.

const FIRST: [char; 19] =
    ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
const LAST: [&str; 28] = [
    "", "ㄱ", "ㄲ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ", "ㄹㅌ", "ㄹㅍ", "ㄹㅎ",
    "ㅁ", "ㅂ", "ㅂㅅ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];

fn syllable(c: char) -> Option<u32> {
    (c as u32).checked_sub(0xAC00).filter(|n| *n < 11172)
}

/// Syllables that macOS has stored in pieces are put together; everything else stays as it is.
pub fn whole(text: &str) -> String {
    let mut out: Vec<char> = Vec::with_capacity(text.len() / 3);
    for c in text.chars() {
        let v = c as u32;
        let before = out.last().copied();
        let joined = match (before.map(|b| b as u32), v) {
            (Some(b @ 0x1100..=0x1112), 0x1161..=0x1175) => {
                char::from_u32(0xAC00 + ((b - 0x1100) * 21 + v - 0x1161) * 28)
            }
            (Some(b), 0x11A8..=0x11C2) if before.and_then(syllable).is_some_and(|n| n % 28 == 0) => {
                char::from_u32(b + v - 0x11A7)
            }
            _ => None,
        };
        match joined {
            Some(j) => {
                out.pop();
                out.push(j);
            }
            None => out.push(c),
        }
    }
    out.into_iter().collect()
}
pub fn in_pieces(text: &str) -> bool {
    text.chars().any(|c| (0x1100..=0x11FF).contains(&(c as u32)))
}
pub fn has(text: &str) -> bool {
    text.chars().any(|c| syllable(c).is_some() || (0x1100..=0x11FF).contains(&(c as u32)) || FIRST.contains(&c))
}

/// Whether a typed letter fits one in a name. `end` is the last one typed, which may still be growing: 계야 is on its
/// way to 계약.
pub fn fits(typed: char, there: char, after: Option<char>, end: bool) -> bool {
    if typed == there {
        return true;
    }
    let Some(n) = syllable(there) else { return false };
    if let Some(f) = FIRST.iter().position(|f| *f == typed) {
        return n / 588 == f as u32;
    }
    let (Some(t), true) = (syllable(typed), end) else { return false };
    if t / 28 != n / 28 {
        return false;
    }
    let (typed_last, there_last) = (LAST[(t % 28) as usize], LAST[(n % 28) as usize]);
    if there_last.starts_with(typed_last) {
        return true;
    }
    // 각 while 가구 is being typed: the ending belongs to the next syllable.
    let mut rest = typed_last.chars();
    let moved = rest.next_back();
    rest.as_str() == there_last
        && moved.zip(after.and_then(syllable)).is_some_and(|(c, a)| FIRST[(a / 588) as usize] == c)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces_become_syllables() {
        assert_eq!(whole("\u{1100}\u{1168}\u{110B}\u{1163}\u{11A8} a.pdf"), "계약 a.pdf");
        assert!(in_pieces("\u{1100}\u{1168}") && !in_pieces("계약"));
        assert_eq!(whole("계약"), "계약");
    }
    #[test]
    fn a_syllable_still_being_typed_fits() {
        assert!(fits('야', '약', None, true) && !fits('야', '약', None, false));
        assert!(fits('ㄱ', '계', None, false) && !fits('ㄴ', '계', None, true));
        assert!(fits('각', '가', Some('구'), true) && !fits('각', '가', Some('나'), true));
        assert!(fits('달', '닭', None, true) && !fits('닭', '달', None, true));
        assert!(!fits('게', '계', None, true));
    }
}
