#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Resident,
    Foreign,
    Phone,
    Email,
    Card,
    Account,
    Passport,
    License,
    Address,
    Business,
    /// Words the user gave, such as names, which no rule can recognise.
    Word,
}
use Kind::*;
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Resident => "주민등록번호",
            Foreign => "외국인등록번호",
            Phone => "전화번호",
            Email => "이메일",
            Card => "카드번호",
            Account => "계좌번호",
            Passport => "여권번호",
            License => "운전면허번호",
            Address => "주소",
            Business => "사업자등록번호",
            Word => "가림",
        }
    }
}
#[derive(Debug, Clone)]
pub struct Hit {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    pub text: String,
}
fn classify(s: &str, context: &str) -> Option<Kind> {
    let n: Vec<_> = s.chars().filter_map(|c| c.to_digit(10)).collect();
    let groups: Vec<_> = s.split(['-', ' ', '.']).map(str::len).collect();
    if let [_, _, a, b, c, d, k, ..] = n.as_slice()
        && n.len() == 13
        && (1..=12).contains(&(10 * a + b))
        && (1..=31).contains(&(10 * c + d))
        && (1..=8).contains(k)
    {
        return Some(if *k <= 4 { Resident } else { Foreign });
    }
    if n.len() == 10
        && n.iter()
            .zip([1, 3, 7, 1, 3, 7, 1, 3, 5, 1])
            .map(|(a, b)| a * b)
            .sum::<u32>()
            .wrapping_add(n.get(8)? * 5 / 10)
            .is_multiple_of(10)
        && matches!(groups.as_slice(), [3, 2, 5] | [10])
    {
        return Some(Business);
    }
    if (9..=11).contains(&n.len())
        && [
            "010", "011", "016", "017", "018", "019", "02", "031", "032", "033", "041", "042", "043", "044", "051",
            "052", "053", "054", "055", "061", "062", "063", "064", "070", "050",
        ]
        .iter()
        .any(|p| s.starts_with(p) && n.len() - p.len() >= 7 && n.len() - p.len() <= 8)
    {
        return Some(Phone);
    }
    if (14..=19).contains(&n.len())
        && n.iter()
            .rev()
            .enumerate()
            .map(|(i, d)| {
                if i % 2 == 0 {
                    *d
                } else if *d > 4 {
                    2 * d - 9
                } else {
                    2 * d
                }
            })
            .sum::<u32>()
            .is_multiple_of(10)
    {
        return Some(Card);
    }
    if groups == [2, 2, 6, 2] {
        return Some(License);
    }
    if (10..=16).contains(&n.len())
        && !matches!(groups.as_slice(), [4, 4, 4, 4] | [3, 2, 5])
        && !context.contains("카드")
        && !context.contains("문서")
        && !context.contains("금액")
        && (context.contains("계좌")
            || context.contains("은행")
            || s.contains('-') && groups.len() >= 3 && !matches!(groups.first(), Some(4)) && !s.contains(' '))
    {
        return Some(Account);
    }
    None
}
pub fn find(text: &str) -> Vec<Hit> {
    let v: Vec<_> = text.chars().collect();
    let mut hits = vec![];
    let mut i = 0;
    while let Some(&c) = v.get(i) {
        let mut candidate = None;
        let ascii = |c: &char| c.is_ascii_alphanumeric() || "._+-".contains(*c);
        if ascii(&c) && (i == 0 || !v.get(i.saturating_sub(1)).is_some_and(ascii)) {
            let end = i + v.iter().skip(i).take_while(|x| ascii(x)).count();
            if v.get(end) == Some(&'@') {
                let domain: String =
                    v.iter().skip(end + 1).take_while(|x| x.is_ascii_alphanumeric() || ".-".contains(**x)).collect();
                let d = domain.trim_end_matches('.');
                if d.split_once('.').is_some_and(|(a, b)| !a.is_empty() && b.len() >= 2) {
                    candidate = Some((Email, end + 1 + d.len()))
                }
            }
        }
        // Written for calls from abroad: +82 10-1234-5678, +82 (0)2 123 4567.
        if candidate.is_none() && c == '+' && v.get(i + 1).is_some_and(char::is_ascii_digit) {
            let (mut digits, mut end) = (0, i + 1);
            for (j, x) in v.iter().enumerate().skip(i + 1).take(26) {
                if x.is_ascii_digit() {
                    digits += 1;
                    end = j + 1
                } else if !"- .()".contains(*x) {
                    break;
                }
            }
            if (9..=15).contains(&digits) {
                candidate = Some((Phone, end))
            }
        }
        if candidate.is_none()
            && "MRSOD".contains(c)
            && let Some(body) = v.get(i + 1..i + 9)
            && body.iter().enumerate().all(|(j, x)| x.is_ascii_digit() || j == 3 && x.is_ascii_uppercase())
        {
            candidate = Some((Passport, i + 9))
        }
        if candidate.is_none()
            && c.is_ascii_digit()
            && (i == 0 || !v.get(i.saturating_sub(1)).is_some_and(char::is_ascii_digit))
        {
            let context: String = v.get(i.saturating_sub(10)..i).unwrap_or_default().iter().collect();
            let mut number = String::new();
            for (j, &x) in v.iter().enumerate().skip(i).take(32) {
                if x.is_ascii_digit() {
                    number.push(x);
                    if !v.get(j + 1).is_some_and(char::is_ascii_digit)
                        && let Some(k) = classify(&number, &context)
                    {
                        candidate = Some((k, j + 1));
                        if matches!(k, Resident | Foreign | Phone | Business) {
                            break;
                        }
                    }
                } else if "- .)".contains(x) && v.get(j + 1).is_some_and(char::is_ascii_digit) {
                    number.push(if x == ')' { '-' } else { x })
                } else if x == ')' && v.get(j + 1) == Some(&' ') && v.get(j + 2).is_some_and(char::is_ascii_digit) {
                    // (02) 123-4567: the space that follows does the dividing.
                } else {
                    break;
                }
            }
        }
        if candidate.is_none()
            && c.is_alphanumeric()
            && (i == 0 || !v.get(i.saturating_sub(1)).is_some_and(|x| x.is_alphanumeric()))
        {
            let end = i + v.iter().skip(i).take_while(|x| x.is_alphanumeric()).count();
            if end > i + 1
                && matches!(v.get(end - 1), Some('로' | '길'))
                && v.get(end) == Some(&' ')
                && v.get(end + 1).is_some_and(char::is_ascii_digit)
            {
                candidate = Some((
                    Address,
                    end + 1 + v.iter().skip(end + 1).take_while(|x| x.is_ascii_digit() || **x == '-').count(),
                ))
            }
        }
        if let Some((kind, end)) = candidate {
            hits.push(Hit { kind, start: i, end, text: v.get(i..end).unwrap_or_default().iter().collect() });
            i = end
        } else {
            i += 1
        }
    }
    hits
}
/// What to look for.
#[derive(Debug, Default, Clone)]
pub struct Rules {
    pub kinds: Vec<Kind>,
    pub words: Vec<String>,
}
impl Rules {
    pub fn find(&self, text: &str) -> Vec<Hit> {
        let mut hits: Vec<Hit> = find(text).into_iter().filter(|h| self.kinds.contains(&h.kind)).collect();
        for w in self.words.iter().map(|w| super::composed(w.trim())).filter(|w| !w.is_empty()) {
            for (at, found) in text.match_indices(w.as_str()) {
                let start = text.get(..at).map_or(0, |s| s.chars().count());
                hits.push(Hit { kind: Word, start, end: start + found.chars().count(), text: found.into() })
            }
        }
        hits.sort_by_key(|h| (h.start, h.end));
        // Overlapping finds become one, so that no tail of the second is left standing.
        let mut out: Vec<Hit> = vec![];
        for h in hits {
            match out.last_mut().filter(|l| h.start < l.end) {
                Some(l) => l.end = l.end.max(h.end),
                None => out.push(h),
            }
        }
        out
    }
}
pub fn mask(text: &str, hits: &[Hit]) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    let mut pos = 0;
    for h in hits.iter().filter(|h| h.end > h.start) {
        if h.start < pos {
            continue;
        }
        out.extend(chars.by_ref().take(h.start - pos));
        chars.by_ref().take(h.end - h.start).for_each(drop);
        out.push_str(&format!("[{}]", h.kind.label()));
        pos = h.end
    }
    out.extend(chars);
    out
}
