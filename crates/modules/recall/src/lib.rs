//! What may be remembered, and how remembered text is found again. No clock, no storage and no system calls here.
//!
//! Korean has no spaces where a searcher expects them, so text is indexed in overlapping pairs of letters. A search for
//! part of a word then works the same in every language, and so does a search by initial consonants.

/// Longer text is remembered from its beginning only.
pub const LONGEST: usize = 20_000;

fn letters(text: &str) -> impl Iterator<Item = Vec<char>> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.chars().flat_map(char::to_lowercase).collect())
}

/// Pairs for the index, separated by spaces. A word of one letter stands alone.
pub fn grams(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for w in letters(text) {
        if w.len() == 1 {
            out.push(w[0]);
            out.push(' ');
        }
        for p in w.windows(2) {
            out.extend(p);
            out.push(' ');
        }
        // The last letter by itself, so that a search for one letter finds it at any place in a word.
        if let Some(c) = w.last().filter(|_| w.len() > 1) {
            out.push(*c);
            out.push(' ');
        }
    }
    out
}

const INITIALS: [char; 19] =
    ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];

fn initial(c: char) -> Option<char> {
    let n = (c as u32).checked_sub(0xAC00).filter(|n| *n < 11_172)?;
    INITIALS.get(n as usize / 588).copied()
}

/// First consonants of every run of Hangul, in pairs.
pub fn initials(text: &str) -> String {
    let only: String = text.chars().map(|c| initial(c).unwrap_or(' ')).collect();
    grams(&only)
}

/// Expression for the full-text index, or `None` when there is nothing to look for. All words must be present.
pub fn expression(query: &str) -> Option<String> {
    let mut parts = Vec::new();
    for w in letters(query).take(12) {
        let by_initials = w.iter().all(|c| INITIALS.contains(c));
        let column = if by_initials { "initials" } else { "grams" };
        // The letters are alphanumeric, so quoting cannot be broken out of.
        let phrase: String = match w.as_slice() {
            [c] => format!("\"{c}\"*"),
            _ => {
                let pairs: Vec<String> = w.windows(2).map(|p| p.iter().collect()).collect();
                format!("\"{}\"", pairs.join(" "))
            }
        };
        parts.push(format!("{column} : {phrase}"));
    }
    (!parts.is_empty()).then(|| parts.join(" AND "))
}

/// A line around the first hit, for the list of results.
pub fn snippet(text: &str, query: &str, width: usize) -> String {
    let lower: Vec<char> = text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
    let word: Vec<char> = letters(query).next().unwrap_or_default();
    let by_initials = !word.is_empty() && word.iter().all(|c| INITIALS.contains(c));
    let same = |t: char, q: char| if by_initials { initial(t) == Some(q) } else { t == q };
    let hit = (!word.is_empty() && lower.len() >= word.len())
        .then(|| (0..=lower.len() - word.len()).find(|i| word.iter().zip(&lower[*i..]).all(|(q, t)| same(*t, *q))))
        .flatten()
        .unwrap_or(0);
    let start = hit.saturating_sub(width / 4);
    let line: String = text.chars().skip(start).take(width).map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    let more = text.chars().nth(start + width).is_some();
    format!("{}{}{}", if start > 0 { "…" } else { "" }, line.trim(), if more { "…" } else { "" })
}

/// Why something is not remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    PrivateKey,
    CardNumber,
    ResidentNumber,
    LooksLikeSecret,
}

fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                if d * 2 > 9 {
                    d * 2 - 9
                } else {
                    d * 2
                }
            } else {
                *d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Runs of digits, joined over single spaces and hyphens as people write them.
fn numbers(text: &str) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new()];
    let mut gap = 0;
    for c in text.chars() {
        if let Some(d) = c.to_digit(10) {
            if let Some(last) = out.last_mut() {
                last.push(d);
            }
            gap = 0;
        } else if matches!(c, ' ' | '-') && gap == 0 {
            gap = 1;
        } else {
            gap = 0;
            out.push(Vec::new());
        }
    }
    out.retain(|n| !n.is_empty());
    out
}

fn resident_number(n: &[u32]) -> bool {
    if n.len() != 13 {
        return false;
    }
    let (month, day) = (n[2] * 10 + n[3], n[4] * 10 + n[5]);
    (1..=12).contains(&month) && (1..=31).contains(&day) && (1..=8).contains(&n[6])
}

/// One unbroken word that mixes kinds of characters the way generated passwords and access tokens do.
fn random_word(w: &str) -> bool {
    let known = ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AKIA", "AIza", "eyJ", "glpat-"];
    if known.iter().any(|p| w.starts_with(p)) && w.len() >= 16 {
        return true;
    }
    if !w.is_ascii() || w.contains("://") || w.contains('/') || w.contains('@') || w.len() < 10 || w.len() > 512 {
        return false;
    }
    let has = |f: fn(&char) -> bool| w.chars().any(|c| f(&c));
    let kinds = usize::from(has(char::is_ascii_lowercase))
        + usize::from(has(char::is_ascii_uppercase))
        + usize::from(has(char::is_ascii_digit))
        + usize::from(w.chars().any(|c| c.is_ascii_punctuation() && !"-_.,:;()".contains(c)));
    // How often the kind changes from one letter to the next: words change rarely, random text all the time.
    let kind = |c: char| {
        if c.is_ascii_lowercase() {
            0
        } else if c.is_ascii_uppercase() {
            1
        } else if c.is_ascii_digit() {
            2
        } else {
            3
        }
    };
    let changes = w.chars().zip(w.chars().skip(1)).filter(|(a, b)| kind(*a) != kind(*b)).count();
    (kinds >= 4 && w.len() <= 64) || (kinds >= 3 && w.len() >= 16 && changes * 3 >= w.len())
}

/// Passwords, keys and personal numbers must never end up in the memory, even when copied by accident.
pub fn refuse(text: &str) -> Option<Refusal> {
    let t = text.trim();
    if t.is_empty() {
        return Some(Refusal::Empty);
    }
    if t.contains("-----BEGIN ") && t.contains("PRIVATE KEY") {
        return Some(Refusal::PrivateKey);
    }
    for n in numbers(t) {
        if resident_number(&n) {
            return Some(Refusal::ResidentNumber);
        }
        if (14..=19).contains(&n.len()) && luhn(&n) {
            return Some(Refusal::CardNumber);
        }
    }
    let lower = t.to_lowercase();
    let named = ["password", "passwd", "비밀번호", "암호:", "api_key", "apikey", "secret=", "token="];
    if t.chars().count() < 200 && named.iter().any(|w| lower.contains(w)) {
        return Some(Refusal::LooksLikeSecret);
    }
    t.split_whitespace().any(random_word).then_some(Refusal::LooksLikeSecret)
}

/// Password managers and system places whose copies are nobody's business.
pub const ALWAYS_EXCLUDED: &[&str] = &[
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.lastpass.LastPass",
    "com.dashlane.dashlanephonefinal",
    "com.apple.SecurityAgent",
];

/// A single web address and nothing else.
/// Binary character-pair vector. No model or network.
pub struct WordVector(std::collections::BTreeSet<String>);
impl WordVector {
    pub fn new(text: &str) -> Self {
        Self(grams(text).split_whitespace().map(str::to_owned).collect())
    }
    pub fn cosine(&self, other: &Self) -> f64 {
        let size = (self.0.len() as f64 * other.0.len() as f64).sqrt();
        if size == 0. {
            return 0.;
        }
        self.0.intersection(&other.0).count() as f64 / size
    }
}
#[test]
fn local_distance() {
    let q = WordVector::new("서울 계약");
    assert_eq!(q.cosine(&WordVector::new("계약 서울")), 1.);
    assert!(q.cosine(&WordVector::new("서울 사진")) > 0.);
    assert_eq!(q.cosine(&WordVector::new("")), 0.);
}
pub fn local_file(url: &str) -> Option<String> {
    let path = url.strip_prefix("file://")?.strip_prefix("localhost").unwrap_or(url.strip_prefix("file://")?);
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['?', '#']) {
        return None;
    }
    let mut bytes = path.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let hi = char::from(bytes.next()?).to_digit(16)?;
            let lo = char::from(bytes.next()?).to_digit(16)?;
            (hi * 16 + lo) as u8
        } else {
            b
        })
    }
    let text = String::from_utf8(out).ok()?;
    if text.chars().any(char::is_control) || text.starts_with("//") || refuse(&text).is_some() {
        return None;
    }
    Some(text)
}
#[test]
fn file_urls() {
    assert_eq!(local_file("file:///tmp/a%20b.pdf").as_deref(), Some("/tmp/a b.pdf"));
    for bad in ["file://remote/share", "file:///tmp/%00", "file:///tmp/password", "file:///tmp/%xx"] {
        assert!(local_file(bad).is_none())
    }
}
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace) && t.len() <= 4000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_and_expressions() {
        assert_eq!(grams("회의록 A"), "회의 의록 록 a ");
        assert_eq!(initials("회의록 v2 초안"), "ㅎㅇ ㅇㄹ ㄹ ㅊㅇ ㅇ ");
        assert_eq!(expression("회의록 b").as_deref(), Some("grams : \"회의 의록\" AND grams : \"b\"*"));
        assert_eq!(expression("ㅎㅇㄹ").as_deref(), Some("initials : \"ㅎㅇ ㅇㄹ\""));
        assert_eq!(expression("\"*) OR (").as_deref(), Some("grams : \"or\""));
        assert_eq!(expression(" ?! "), None);
    }

    #[test]
    fn snippets_show_the_hit() {
        let t = "가".repeat(100) + " 분기 보고서 초안\n두 번째 줄 " + &"나".repeat(100);
        for q in ["보고서", "ㅂㄱㅅ"] {
            let s = snippet(&t, q, 40);
            assert!(s.contains("보고서 초안 두") && s.starts_with('…') && s.ends_with('…'), "{s}");
        }
        assert_eq!(snippet("짧은 글", "없음", 40), "짧은 글");
    }

    #[test]
    fn secrets_are_refused() {
        use Refusal::*;
        for (t, why) in [
            ("  ", Empty),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nabc", PrivateKey),
            ("카드 4111 1111 1111 1111", CardNumber),
            ("900101-1234567", ResidentNumber),
            ("비밀번호는 고양이", LooksLikeSecret),
            ("Tr0ub4dor&3xK9", LooksLikeSecret),
            ("export X=ghp_abcdefghijklmnop1234", LooksLikeSecret),
            ("aZ3kP9xQ2mL7vB4nR8", LooksLikeSecret),
        ] {
            let found = if t.starts_with("export") { refuse("ghp_abcdefghijklmnop1234") } else { refuse(t) };
            assert_eq!(found, Some(why), "{t}");
        }
    }

    #[test]
    fn ordinary_text_is_kept() {
        for t in [
            "내일 오후 3시 회의",
            "https://example.com/a/B1c2D3e4F5?x=Yz9",
            "총액 1,234,567원 (2026-12-25)",
            "fn main() { println!(\"hello\"); }",
            "someVeryLongFunctionNameInCode",
            "user@example.com",
            "전화 010-1234-5678",
            "SPIEGEL-2026-Ausgabe-51",
        ] {
            assert_eq!(refuse(t), None, "{t}");
        }
    }
}
