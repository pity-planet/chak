fn initials(s: &str) -> String {
    s.chars()
        .map(|c| {
            if ('가'..='힣').contains(&c) {
                "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ".chars().nth((c as usize - '가' as usize) / 588).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}
pub fn search(notes: &[(String, String)], query: &str) -> Vec<String> {
    let terms: Vec<_> = query.split_whitespace().collect();
    let matches = |s: &str| {
        let keys = initials(s);
        terms.iter().all(|q| s.contains(q) || keys.contains(q))
    };
    let (mut first, mut rest) = (vec![], vec![]);
    for (id, text) in notes {
        if matches(text.lines().next().unwrap_or_default()) {
            first.push(id.clone())
        } else if matches(text) {
            rest.push(id.clone())
        }
    }
    first.extend(rest);
    first
}
