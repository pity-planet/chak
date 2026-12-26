use super::*;
#[derive(Default, Clone, Copy)]
pub enum Sort {
    #[default]
    Input,
    Title,
    Rating,
    Newest,
}
#[derive(Default)]
pub struct Query {
    pub text: String,
    pub kinds: BTreeSet<Kind>,
    pub tags: BTreeSet<String>,
    pub collection: Option<String>,
    pub project: Option<String>,
    pub min_rating: u8,
    pub sort: Sort,
}
fn initials(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '가'..='힣' => {
                "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ".chars().nth((c as usize - 0xac00) / 588).unwrap_or(c)
            }
            _ => c,
        })
        .collect()
}
pub fn search(assets: &[Asset], q: &Query) -> Vec<usize> {
    let term = q.text.trim().to_lowercase();
    let mut hits: Vec<_> = assets
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            a.rating >= q.min_rating
                && (q.kinds.is_empty() || q.kinds.contains(&a.kind))
                && q.tags.is_subset(&a.tags)
                && q.project.as_ref().is_none_or(|s| a.project_ids.contains(s))
                && q.collection.as_ref().is_none_or(|s| a.collections.contains(s))
                && (term.is_empty()
                    || [&a.title, &a.note].into_iter().chain(&a.tags).chain(&a.collections).any(|s| {
                        let s = s.to_lowercase();
                        s.contains(&term) || initials(&s).contains(&term)
                    }))
        })
        .map(|(i, _)| i)
        .collect();
    match q.sort {
        Sort::Input => (),
        Sort::Title => hits.sort_by_key(|&i| &assets[i].title),
        Sort::Newest => hits.sort_by_key(|&i| std::cmp::Reverse(&assets[i].added_at)),
        Sort::Rating => hits.sort_by_key(|&i| std::cmp::Reverse(assets[i].rating)),
    }
    hits
}
fn quote(s: &str) -> String {
    let prefix = if s.trim_start().starts_with(['=', '+', '-', '@']) { "'" } else { "" };
    format!("\"{prefix}{}\"", s.replace('"', "\"\""))
}
pub fn manifest_csv(assets: &[&Asset]) -> String {
    let mut csv=String::from("id,title,target,kind,tags,collections,rating,note,project_ids,added_at,bytes,width,height,pages,seconds,codec,characters\r\n");
    fn join(set: &BTreeSet<String>) -> String {
        set.iter().cloned().collect::<Vec<_>>().join("|")
    }
    fn value<T: ToString>(x: Option<T>) -> String {
        x.map(|v| v.to_string()).unwrap_or_default()
    }
    for a in assets {
        let target = match &a.target {
            Target::File(p) => p.to_string_lossy(),
            Target::Link(s) => s.as_str().into(),
        };
        let f = &a.facts;
        let row = [
            a.id.clone(),
            a.title.clone(),
            target.into_owned(),
            format!("{:?}", a.kind),
            join(&a.tags),
            join(&a.collections),
            a.rating.to_string(),
            a.note.clone(),
            join(&a.project_ids),
            a.added_at.clone(),
            f.bytes.to_string(),
            value(f.width),
            value(f.height),
            value(f.pages),
            value(f.seconds),
            f.codec.clone().unwrap_or_default(),
            value(f.characters),
        ];
        csv.push_str(&row.iter().map(|s| quote(s)).collect::<Vec<_>>().join(","));
        csv.push_str("\r\n");
    }
    csv
}
