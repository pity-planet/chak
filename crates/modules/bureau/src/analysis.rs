use super::*;
#[derive(Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}
#[derive(Debug)]
pub struct Change {
    pub kind: ChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
    pub at_before: Option<Place>,
    pub at_after: Option<Place>,
}
type Line = (bool, Vec<String>, Place);
fn lines(d: &Document) -> Vec<Line> {
    let mut out = vec![];
    for b in &d.blocks {
        let (table, rows, at) = match b {
            Block::Paragraph { text, at } => (false, text.split('\n').map(|s| vec![s.into()]).collect(), at),
            Block::Table { rows, at } => (true, rows.clone(), at),
        };
        for (i, r) in rows.into_iter().enumerate() {
            let mut p = at.clone();
            p.row = Some(p.row.unwrap_or(1).saturating_add(i));
            out.push((table, r, p))
        }
    }
    out
}
pub(crate) fn column(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (65 + (n % 26) as u8) as char);
        n /= 26
    }
    s
}
fn emit(a: Option<&Line>, b: Option<&Line>, out: &mut Vec<Change>) {
    let width = |l: Option<&Line>| l.map_or(0, |x| x.1.len());
    for i in 0..width(a).max(width(b)) {
        let cell = |l: Option<&Line>| {
            l.and_then(|(table, v, p)| {
                let mut at = p.clone();
                if *table {
                    at.cell = Some(format!("{}{}", column(i + 1), p.row.unwrap_or(1)))
                }
                Some((v.get(i)?.clone(), at))
            })
        };
        let (before, at_before) = cell(a).unzip();
        let (after, at_after) = cell(b).unzip();
        if before != after {
            out.push(Change {
                kind: if before.is_none() {
                    ChangeKind::Added
                } else if after.is_none() {
                    ChangeKind::Removed
                } else {
                    ChangeKind::Changed
                },
                before,
                after,
                at_before,
                at_after,
            })
        }
    }
}
/// Bit-parallel LCS. Each stored bit marks an increase across one DP row.
pub fn compare(a: &Document, b: &Document) -> Vec<Change> {
    let a = lines(a);
    let b = lines(b);
    let mut out = vec![];
    let mut matches = vec![(a.len(), b.len())];
    if a.len().max(b.len()) <= 20000 {
        let words = b.len().div_ceil(64);
        let mut masks = Map::new();
        for (j, (t, v, _)) in b.iter().enumerate() {
            if let Some(w) = masks.entry((t, v)).or_insert_with(|| vec![0u64; words]).get_mut(j / 64) {
                *w |= 1 << (j % 64)
            }
        }
        let mut dp = vec![];
        let mut row = vec![0u64; words];
        for (t, v, _) in &a {
            if let Some(mask) = masks.get(&(t, v)) {
                let mut carry = 1;
                let mut borrow = false;
                for (w, m) in row.iter_mut().zip(mask) {
                    let x = *w | m;
                    let y = (*w << 1) | carry;
                    carry = *w >> 63;
                    let (z, u) = x.overflowing_sub(y);
                    let (z, k) = z.overflowing_sub(borrow as u64);
                    borrow = u || k;
                    *w = x & !z
                }
            }
            dp.push(row.clone())
        }
        let (mut i, mut j) = (a.len(), b.len());
        while i > 0 && j > 0 {
            let k = j - 1;
            if dp.get(i - 1).and_then(|r| r.get(k / 64)).is_none_or(|w| w & (1 << (k % 64)) == 0) {
                j -= 1
            } else {
                if a.get(i - 1).zip(b.get(k)).is_some_and(|(x, y)| x.0 == y.0 && x.1 == y.1) {
                    matches.push((i - 1, k));
                    j -= 1
                }
                i -= 1
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    for (x, y) in matches.into_iter().rev() {
        while i < x || j < y {
            emit(a.get(i).filter(|_| i < x), b.get(j).filter(|_| j < y), &mut out);
            i += usize::from(i < x);
            j += usize::from(j < y)
        }
        i = x + 1;
        j = y + 1
    }
    out
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataType {
    Number,
    Date,
    Text,
}
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub required: bool,
    pub kind: DataType,
}
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub columns: Vec<Column>,
    /// Together these name one person or thing.
    pub keys: Vec<String>,
}
#[derive(Debug, Clone)]
pub struct Cell {
    pub original: String,
    pub value: String,
    pub file: String,
    pub at: Place,
}
#[derive(Debug)]
pub enum Issue {
    Missing(Cell, String),
    Duplicate(Cell),
    Invalid(Cell, String),
    NoColumn(String, String),
    /// Rows above the heading, or of a table that has none of the columns. Nothing is left out in silence.
    Outside(Cell),
}
#[derive(Debug, Default)]
pub struct Merged {
    pub rows: Vec<Map<String, Cell>>,
    pub issues: Vec<Issue>,
    pub unique_keys: usize,
    pub read: Map<String, usize>,
}
fn date(s: &str) -> bool {
    let day = s.split(' ').next().unwrap_or(s);
    let v: Vec<_> = day.trim_end_matches('.').split(['-', '.', '/']).map(str::parse::<u32>).collect();
    let [Ok(y), Ok(m), Ok(d)] = v.as_slice() else { return false };
    *y >= 1000
        && *d > 0
        && *d
            <= match m {
                2 => 28 + u32::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)),
                4 | 6 | 9 | 11 => 30,
                1..=12 => 31,
                _ => 0,
            }
}
/// "1,234", "85점" and "90%" are numbers to a person.
pub fn amount(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches(['점', '원', '명', '건', '개', '%']).trim_end().replace(',', "");
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}
fn squeeze(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
type TableRows<'a> = Vec<(usize, &'a Vec<String>, &'a Place)>;
/// A sheet comes as one block per row; here its rows are together again.
fn tables(d: &Document) -> Vec<TableRows<'_>> {
    let mut out: Vec<(Option<&String>, TableRows)> = vec![];
    for b in &d.blocks {
        let Block::Table { rows, at } = b else { continue };
        if at.sheet.is_none() || out.last().is_none_or(|(s, _)| *s != at.sheet.as_ref()) {
            out.push((at.sheet.as_ref(), vec![]))
        }
        if let Some((_, t)) = out.last_mut() {
            t.extend(rows.iter().enumerate().map(|(i, r)| (at.row.unwrap_or(1).saturating_add(i), r, at)))
        }
    }
    out.into_iter().map(|(_, t)| t).collect()
}
/// Headings a person could choose from: the first row of each table with at least two filled, distinct, wordy cells.
pub fn headings(d: &Document) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    for t in tables(d) {
        let head = t.iter().take(20).find(|(_, r, _)| {
            let v: Vec<String> = r.iter().map(|s| squeeze(s)).filter(|s| !s.is_empty()).collect();
            v.len() >= 2
                && v.len() == v.iter().collect::<Set<_>>().len()
                && v.iter().all(|s| amount(s).is_none() && s.chars().count() <= 30)
        });
        for name in head.into_iter().flat_map(|(_, r, _)| r.iter()).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if !found.iter().any(|f| f == name) {
                found.push(name.into())
            }
        }
    }
    found
}
pub fn merge(docs: &[(String, Document)], schema: &Schema) -> Merged {
    merge_local(docs, schema, Locale::Ko)
}
pub fn merge_local(docs: &[(String, Document)], schema: &Schema, locale: Locale) -> Merged {
    let mut m = Merged::default();
    let mut seen = Set::new();
    let names: Vec<Vec<String>> = schema
        .columns
        .iter()
        .map(|c| std::iter::once(&c.name).chain(&c.aliases).map(|s| squeeze(s)).collect())
        .collect();
    let places = |r: &[String]| -> Vec<Option<usize>> {
        let r: Vec<String> = r.iter().map(|s| squeeze(s)).collect();
        names.iter().map(|n| r.iter().position(|s| n.contains(s))).collect()
    };
    for (file, d) in docs {
        m.read.entry(file.clone()).or_default();
        let mut any = false;
        for t in tables(d) {
            let at_least = names.len().div_ceil(2);
            let head = t.iter().position(|(_, r, _)| places(r).iter().flatten().count() >= at_least);
            let from = head.map_or(t.len(), |h| h + 1);
            for (n, r, at) in t.iter().take(head.unwrap_or(t.len())) {
                let value = r.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                if !value.is_empty() {
                    let at = Place { row: Some(*n), ..(*at).clone() };
                    m.issues.push(Issue::Outside(Cell { original: value.clone(), value, file: file.clone(), at }))
                }
            }
            let Some((_, r, _)) = head.and_then(|h| t.get(h)) else { continue };
            any = true;
            let h = places(r);
            for (c, _) in schema.columns.iter().zip(&h).filter(|(_, j)| j.is_none()) {
                m.issues.push(Issue::NoColumn(file.clone(), c.name.clone()))
            }
            for (num, r, at) in t.iter().skip(from) {
                // A heading repeated on a later page, or an empty line, is no person.
                if r.iter().all(|s| s.trim().is_empty()) || places(r) == h {
                    continue;
                }
                *m.read.entry(file.clone()).or_default() += 1;
                let mut row = Map::new();
                for (c, j) in schema.columns.iter().zip(&h) {
                    let value = j.and_then(|j| r.get(j)).map_or("", |s| s.trim());
                    let p =
                        Place { row: Some(*num), cell: j.map(|j| format!("{}{num}", column(j + 1))), ..(*at).clone() };
                    let converted = local(
                        value,
                        c.kind,
                        if d.format == Xlsx && c.kind == DataType::Number && !value.contains(',') {
                            Locale::Ko
                        } else {
                            locale
                        },
                    );
                    let original = j.and_then(|j| r.get(j)).cloned().unwrap_or_default();
                    let value = converted.as_str();
                    let cell = Cell { original, value: value.into(), file: file.clone(), at: p };
                    if value.is_empty() {
                        if c.required && j.is_some() {
                            m.issues.push(Issue::Missing(cell.clone(), c.name.clone()))
                        }
                    } else if !match c.kind {
                        DataType::Text => true,
                        DataType::Number => amount(value).is_some(),
                        DataType::Date => date(value),
                    } {
                        m.issues.push(Issue::Invalid(cell.clone(), c.name.clone()))
                    }
                    row.insert(c.name.clone(), cell);
                }
                let id: Vec<_> = schema
                    .keys
                    .iter()
                    .filter_map(|k| row.get(k))
                    .filter(|c| !c.value.is_empty())
                    .map(|c| squeeze(&c.value))
                    .collect();
                if !id.is_empty()
                    && id.len() == schema.keys.len()
                    && !seen.insert(id)
                    && let Some(c) = schema.keys.first().and_then(|k| row.get(k))
                {
                    m.issues.push(Issue::Duplicate(c.clone()))
                }
                m.rows.push(row)
            }
        }
        if !any {
            m.issues.push(Issue::NoColumn(file.clone(), "제목 행이 맞는 표".into()))
        }
    }
    m.unique_keys = seen.len();
    m
}
#[derive(Default, Debug)]
pub struct Reconciliation {
    /// Rows read and rows in the result, per file.
    pub files: Map<String, (usize, usize)>,
    pub counts: Map<String, usize>,
    pub balanced: bool,
}
pub fn reconcile(m: &Merged) -> Reconciliation {
    let mut r = Reconciliation::default();
    for (f, n) in &m.read {
        r.files.insert(f.clone(), (*n, 0));
    }
    for row in &m.rows {
        if let Some(c) = row.values().next() {
            r.files.entry(c.file.clone()).or_default().1 += 1
        }
        for (k, c) in row {
            *r.counts.entry(k.clone()).or_default() += usize::from(!c.value.is_empty())
        }
    }
    r.balanced = r.files.values().all(|(a, b)| a == b);
    r
}
fn issue_row(i: &Issue) -> Vec<String> {
    let cell = |kind: &str, what: &str, c: &Cell| {
        vec![kind.into(), what.into(), c.value.clone(), c.file.clone(), c.at.label()]
    };
    match i {
        Issue::Missing(c, k) => cell("빈 값", k, c),
        Issue::Duplicate(c) => cell("중복", "", c),
        Issue::Invalid(c, k) => cell("형식 오류", k, c),
        Issue::Outside(c) => cell("표에 넣지 않은 줄", "", c),
        Issue::NoColumn(f, k) => vec!["없는 항목".into(), k.clone(), String::new(), f.clone(), String::new()],
    }
}
fn heads(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).into()).collect()
}
/// How the numbers add up: every file's rows in and out, and how many values each column has.
fn balance(m: &Merged) -> Vec<Vec<String>> {
    let r = reconcile(m);
    let mut v = vec![heads(&["파일", "읽은 행", "결과 행"])];
    v.extend(r.files.iter().map(|(f, (a, b))| vec![f.clone(), a.to_string(), b.to_string()]));
    v
}
fn figures(m: &Merged, schema: &Schema) -> Vec<Vec<String>> {
    let mut v = vec![heads(&["항목", "값이 있는 행", "평균", "최솟값", "최댓값"])];
    for c in &schema.columns {
        let filled = m.rows.iter().filter_map(|r| r.get(&c.name)).filter(|x| !x.value.is_empty());
        let mut line = vec![c.name.clone(), filled.clone().count().to_string()];
        let n: Vec<f64> = filled.filter_map(|x| amount(&x.value)).collect();
        if c.kind == DataType::Number && !n.is_empty() && !schema.keys.contains(&c.name) {
            let show = |x: f64| format!("{:.2}", x).trim_end_matches('0').trim_end_matches('.').to_owned();
            line.push(show(n.iter().sum::<f64>() / n.len() as f64));
            line.push(show(n.iter().copied().fold(f64::INFINITY, f64::min)));
            line.push(show(n.iter().copied().fold(f64::NEG_INFINITY, f64::max)))
        }
        line.resize(5, String::new());
        v.push(line)
    }
    v
}
/// Longer writing by column, each with who it is about and where it stands.
fn remarks(m: &Merged, schema: &Schema) -> Vec<Vec<String>> {
    let mut v = vec![heads(&["항목", "대상", "내용", "파일", "원본 위치"])];
    for c in schema.columns.iter().filter(|c| c.kind == DataType::Text && !schema.keys.contains(&c.name)) {
        for r in &m.rows {
            let Some(x) = r.get(&c.name).filter(|x| !x.value.is_empty()) else { continue };
            let who =
                schema.keys.iter().filter_map(|k| r.get(k)).map(|k| k.value.as_str()).collect::<Vec<_>>().join(" ");
            v.push(vec![c.name.clone(), who, x.value.clone(), x.file.clone(), x.at.label()])
        }
    }
    v
}
fn issues(m: &Merged) -> Vec<Vec<String>> {
    std::iter::once(heads(&["구분", "항목", "값", "파일", "원본 위치"])).chain(m.issues.iter().map(issue_row)).collect()
}
/// The whole result as a workbook: the table, what needs a look, the writing, the reckoning.
pub fn merged_sheets(m: &Merged, schema: &Schema) -> Vec<Sheet> {
    let mut all =
        vec![schema.columns.iter().map(|c| c.name.clone()).chain(heads(&["파일", "원본 위치"])).collect::<Vec<_>>()];
    for r in &m.rows {
        let mut line: Vec<String> =
            schema.columns.iter().map(|c| r.get(&c.name).map_or(String::new(), |x| x.value.clone())).collect();
        let first = r.values().next();
        line.push(first.map_or(String::new(), |x| x.file.clone()));
        line.push(first.map_or(String::new(), |x| Place { cell: None, ..x.at.clone() }.label()));
        all.push(line)
    }
    let mut count = balance(m);
    count.push(vec![]);
    count.extend(figures(m, schema));
    vec![
        ("취합".into(), all),
        ("확인할 것".into(), issues(m)),
        ("의견".into(), remarks(m, schema)),
        ("행 수 확인".into(), count),
    ]
}
/// A first draft of a report. Every sentence is a count from the tables; nothing is made up.
pub fn report(m: &Merged, schema: &Schema) -> Vec<Block> {
    let r = reconcile(m);
    let p = |text: String| Block::Paragraph { text, at: Place::default() };
    let t = |rows: Vec<Vec<String>>| Block::Table { rows, at: Place::default() };
    let mut v = vec![p(format!("파일 {}개에서 {}행을 모았습니다.", m.read.len(), m.rows.len()))];
    if m.unique_keys > 0 {
        v.push(p(format!("{} 기준으로 중복을 뺀 대상은 {}명(건)입니다.", schema.keys.join("·"), m.unique_keys)))
    }
    v.push(p(if r.balanced {
        "읽은 행과 결과 행의 수가 모든 파일에서 같습니다.".into()
    } else {
        "읽은 행과 결과 행의 수가 다른 파일이 있습니다.".into()
    }));
    v.push(t(balance(m)));
    v.push(p("항목별 집계".into()));
    v.push(t(figures(m, schema)));
    if m.issues.is_empty() {
        v.push(p("확인할 것은 없습니다.".into()))
    } else {
        v.push(p(format!("확인할 것 {}건", m.issues.len())));
        v.push(t(issues(m)))
    }
    let said = remarks(m, schema);
    if said.len() > 1 {
        v.push(p(format!("의견 {}건", said.len() - 1)));
        v.push(t(said))
    }
    v
}
pub fn changes_sheet(changes: &[Change]) -> Sheet {
    let mut v = vec![heads(&["구분", "이전", "이후", "이전 위치", "이후 위치"])];
    for c in changes {
        let kind = match c.kind {
            ChangeKind::Added => "추가",
            ChangeKind::Removed => "삭제",
            ChangeKind::Changed => "변경",
        };
        let place = |p: &Option<Place>| p.as_ref().map_or(String::new(), Place::label);
        v.push(vec![
            kind.into(),
            c.before.clone().unwrap_or_default(),
            c.after.clone().unwrap_or_default(),
            place(&c.at_before),
            place(&c.at_after),
        ])
    }
    ("바뀐 곳".into(), v)
}
/// A document as a workbook: its writing with places, and each table on a sheet of its own.
pub fn document_sheets(d: &Document) -> Vec<Sheet> {
    let mut words = vec![heads(&["원본 위치", "내용"])];
    let mut out = vec![];
    let mut taken = Set::from(["글".to_owned(), "병합".to_owned()]);
    let mut merged = vec![heads(&["위치", "기준 셀", "병합 범위"])];
    for b in &d.blocks {
        if let Block::Table { at, .. } = b {
            for range in &at.merges {
                if let Some((start, _)) = range.split_once(':') {
                    merged.push(vec![Place { row: None, ..at.clone() }.label(), start.into(), range.clone()])
                }
            }
        }
    }
    if merged.len() > 1 {
        out.push(("병합".into(), merged))
    }
    for b in &d.blocks {
        if let Block::Paragraph { text, at } = b {
            words.push(vec![at.label(), text.clone()])
        }
    }
    for (i, t) in tables(d).into_iter().enumerate() {
        let mut rows: Vec<Vec<String>> = vec![];
        for (n, r, at) in &t {
            // A sheet keeps its row numbers, so that places in the original still hold.
            if at.sheet.is_some() && rows.len() < n - 1 && *n < 1_000_000 {
                rows.resize(n - 1, vec![])
            }
            rows.push((*r).clone())
        }
        let own: Option<String> = t.first().and_then(|(_, _, at)| at.sheet.clone());
        let mut name: String = own
            .unwrap_or_else(|| format!("표 {}", i + 1))
            .replace(['[', ']', '*', '?', ':', '/', '\\'], "_")
            .chars()
            .take(26)
            .collect();
        if !taken.insert(name.to_lowercase()) {
            name = format!("{name} {}", i + 1);
            taken.insert(name.to_lowercase());
        }
        out.push((name, rows))
    }
    if words.len() > 1 || out.is_empty() {
        out.insert(0, ("글".into(), words))
    }
    out
}
pub fn markdown(title: &str, blocks: &[Block]) -> String {
    let mut s = format!("# {title}\n");
    for b in blocks {
        s.push('\n');
        match b {
            Block::Paragraph { text, .. } => s.push_str(&format!("{text}\n")),
            Block::Table { rows, .. } => {
                let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
                for (i, r) in rows.iter().enumerate() {
                    let cells = (0..wide)
                        .map(|j| r.get(j).map_or(String::new(), |c| c.replace('|', "\\|").replace('\n', "<br>")));
                    s.push_str(&format!("| {} |\n", cells.collect::<Vec<_>>().join(" | ")));
                    if i == 0 {
                        s.push_str(&format!("|{}\n", " --- |".repeat(wide)))
                    }
                }
            }
        }
    }
    s
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Normalize {
    pub spaces: bool,
    pub breaks: bool,
    pub characters: bool,
}
pub fn compare_with(a: &Document, b: &Document, opt: Normalize) -> Vec<Change> {
    use unicode_normalization::UnicodeNormalization;
    let normalize = |d: &Document| {
        let mut out = Document { format: d.format, blocks: vec![], warnings: vec![] };
        let clean = |s: &str| {
            let t = if opt.characters { s.nfkc().collect() } else { s.to_owned() };
            t.chars()
                .filter(|c| if matches!(c, '\n' | '\r') { !opt.breaks } else { !opt.spaces || !c.is_whitespace() })
                .collect::<String>()
        };
        for block in &d.blocks {
            match block {
                Block::Paragraph { text, at } => {
                    if opt.breaks
                        && let Some(Block::Paragraph { text: last, at: loc }) = out.blocks.last_mut()
                        && loc.page == at.page
                        && loc.section == at.section
                        && at.cell.is_none()
                        && loc.cell.is_none()
                    {
                        last.push_str(&clean(text));
                        continue;
                    }
                    out.blocks.push(Block::Paragraph { text: clean(text), at: at.clone() });
                }
                Block::Table { rows, at } => out.blocks.push(Block::Table {
                    rows: rows.iter().map(|r| r.iter().map(|s| clean(s)).collect()).collect(),
                    at: at.clone(),
                }),
            }
        }
        out
    };
    compare(&normalize(a), &normalize(b))
}
pub fn summaries(changes: &[Change]) -> Vec<Sheet> {
    [false, true]
        .into_iter()
        .map(|table| {
            let mut counts: Map<String, [usize; 3]> = Map::new();
            for c in changes {
                let Some(p) = c.at_after.as_ref().or(c.at_before.as_ref()) else { continue };
                let key = if table {
                    if p.table.is_none() && p.sheet.is_none() && p.cell.is_none() {
                        continue;
                    }
                    let label = Place {
                        section: p.section.clone(),
                        table: p.table,
                        sheet: p.sheet.clone(),
                        ..Place::default()
                    }
                    .label();
                    if label.is_empty() { "표 1".into() } else { label }
                } else {
                    p.page.map_or("쪽 정보 없음".to_owned(), |n| format!("{n}쪽"))
                };
                let i = match c.kind {
                    ChangeKind::Added => 0,
                    ChangeKind::Removed => 1,
                    ChangeKind::Changed => 2,
                };
                counts.entry(key).or_default()[i] += 1;
            }
            let mut rows = vec![heads(&["위치", "추가", "삭제", "변경"])];
            for (k, [a, b, c]) in counts {
                rows.push(vec![k, a.to_string(), b.to_string(), c.to_string()])
            }
            (if table { "표별 요약" } else { "쪽별 요약" }.into(), rows)
        })
        .collect()
}
pub fn report_sheet(blocks: &[Block]) -> Sheet {
    let mut rows = vec![];
    for b in blocks {
        match b {
            Block::Paragraph { text, .. } => rows.push(vec![text.clone()]),
            Block::Table { rows: r, .. } => rows.extend(r.clone()),
        }
    }
    ("보고서".into(), rows)
}

#[derive(Default, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    #[default]
    Ko,
    Us,
    De,
}
fn local(s: &str, kind: DataType, locale: Locale) -> String {
    match (kind, locale) {
        (DataType::Number, Locale::De) => s.replace('.', "").replace(',', "."),
        (DataType::Date, Locale::Us | Locale::De) => {
            let v: Vec<_> = s.split(['/', '.']).collect();
            if let [a, b, y] = v.as_slice()
                && y.len() == 4
            {
                return if matches!(locale, Locale::Us) { format!("{y}-{a}-{b}") } else { format!("{y}-{b}-{a}") };
            }
            s.into()
        }
        _ => s.into(),
    }
}
pub fn sources(m: &Merged) -> Sheet {
    let mut rows = vec![heads(&["항목", "해석한 값", "원문", "파일", "원본 위치"])];
    for row in &m.rows {
        for (k, c) in row {
            rows.push(vec![k.clone(), c.value.clone(), c.original.clone(), c.file.clone(), c.at.label()])
        }
    }
    ("항목별 출처".into(), rows)
}
pub fn candidate(name: &str, term: &str, date: &str, project: &str) -> bool {
    let name = name.to_lowercase();
    [term, project].iter().all(|s| name.contains(&s.trim().to_lowercase()))
        && name.replace(['.', '-', '_'], "").contains(&date.replace('-', ""))
}
