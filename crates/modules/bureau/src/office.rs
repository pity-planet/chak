use super::*;
use quick_xml::{Reader, escape::unescape, events::Event};
#[derive(Default)]
struct Node {
    tag: String,
    original: Vec<(String, String)>,
    name: String,
    attrs: Map<String, String>,
    text: String,
    kids: Vec<Node>,
}
fn utf(b: &[u8]) -> AppResult<&str> {
    check(std::str::from_utf8(b))
}
fn tree(b: &[u8]) -> AppResult<Node> {
    parse_tree(b, &mut { LIMIT })
}
fn parse_tree(b: &[u8], remaining: &mut u64) -> AppResult<Node> {
    *remaining = remaining.checked_sub(b.len() as u64).ok_or_else(bad)?;
    let mut r = Reader::from_str(utf(b)?);
    r.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let mut count = 0;
    loop {
        let n = stack.last_mut().ok_or_else(bad)?;
        match check(r.read_event())? {
            Event::Start(e) => {
                *remaining = remaining.checked_sub(200).ok_or_else(bad)?;
                count += 1;
                if count > 500000 || stack.len() > 200 {
                    return Err(bad());
                }
                let mut node =
                    Node { tag: e.name().as_ref().into(), name: e.local_name().as_ref().into(), ..Node::default() };
                if matches!(node.name.as_str(), "del" | "ins" | "moveFrom" | "moveTo") {
                    node.attrs.insert("tracked".into(), "1".into());
                }
                for (i, a) in e.attributes().enumerate() {
                    *remaining = remaining
                        .checked_sub(180 + a.as_ref().map_or(0, |x| x.value.len() as u64 * 2))
                        .ok_or_else(bad)?;
                    count += 1;
                    if i >= 256 || count > 500_000 {
                        return Err(bad());
                    }
                    let a = check(a)?;
                    let value = composed(&check(unescape(&a.value))?);
                    node.original.push((a.key.as_ref().into(), value.clone()));
                    node.attrs.insert(a.key.local_name().as_ref().into(), value);
                }
                stack.push(node)
            }
            Event::End(_) => {
                let mut node = stack.pop().ok_or_else(bad)?;
                node.text = composed(&node.text);
                stack.last_mut().ok_or_else(bad)?.kids.push(node)
            }
            Event::Text(t) => n.text.push_str(t.as_ref()),
            Event::CData(t) => n.text.push_str(t.as_ref()),
            Event::GeneralRef(t) => n.text.push_str(&check(unescape(&format!("&{};", t.as_ref())))?),
            Event::DocType(_) => return Err(bad()),
            Event::Eof => break,
            _ => {}
        }
    }
    let mut root = stack.pop().ok_or_else(bad)?;
    if !stack.is_empty() || root.kids.len() != 1 || !root.text.trim().is_empty() {
        return Err(bad());
    }
    root.kids.pop().ok_or_else(bad)
}
impl Node {
    fn a(&self, key: &str) -> &str {
        self.attrs.get(key).map_or("", String::as_str)
    }
    fn all<'a>(&'a self, key: &str) -> Vec<&'a Node> {
        fn walk<'a>(n: &'a Node, k: &str, v: &mut Vec<&'a Node>) {
            if n.name == k {
                v.push(n)
            } else {
                for c in &n.kids {
                    walk(c, k, v)
                }
            }
        }
        let mut v = vec![];
        walk(self, key, &mut v);
        v
    }
    fn value(&self, key: &str) -> String {
        self.all(key).iter().map(|n| n.text.as_str()).collect()
    }
    /// The words of a paragraph, with its tabs and line breaks.
    fn said(&self) -> String {
        fn walk(n: &Node, s: &mut String) {
            match n.name.as_str() {
                "t" => s.push_str(&n.text),
                "tab" if n.kids.is_empty() && n.a("val").is_empty() => s.push('\t'),
                "br" | "lineBreak" => s.push('\n'),
                _ => {}
            }
            n.kids.iter().for_each(|k| walk(k, s))
        }
        let mut s = String::new();
        walk(self, &mut s);
        s
    }
    fn tracked(&self) -> bool {
        self.a("tracked") == "1" || self.kids.iter().any(Node::tracked)
    }
}
pub(super) fn inspect(parts: &Parts) -> AppResult<()> {
    for (k, b) in parts {
        if (k.ends_with(".xml") || k.ends_with(".hpf") || k.ends_with(".rels")) && tree(b)?.tracked() {
            return Err(AppError::invalid(
                "변경 내용 추적이 있는 문서입니다. Word에서 변경 내용을 적용하거나 취소한 뒤 다시 추가하세요.",
            ));
        }
    }
    Ok(())
}
fn word(n: &Node, at: &Place, d: &mut Document, remaining: &mut u64) -> AppResult<()> {
    if n.name == "tbl" {
        let mut place = at.clone();
        let mut rows = vec![];
        let mut ranges: Map<(usize, usize), (usize, usize)> = Map::new();
        let mut active = Map::new();
        for (i, r) in n.all("tr").iter().enumerate() {
            let mut row = vec![];
            for c in r.all("tc") {
                let attr = |tag: &str, key: &str| {
                    c.all(tag).first().and_then(|t| t.a(key).parse::<usize>().ok()).filter(|v| *v <= 16384)
                };
                let col = attr("cellAddr", "colAddr").unwrap_or(row.len()).max(row.len());
                let width = attr("gridSpan", "val").or_else(|| attr("cellSpan", "colSpan")).unwrap_or(1).max(1);
                let height = attr("cellSpan", "rowSpan").unwrap_or(1).max(1);
                let vertical = c.all("vMerge");
                let mut start = (i, col);
                if let Some(v) = vertical.first() {
                    if v.a("val") == "restart" {
                        active.insert(col, i);
                    } else if let Some(top) = active.get(&col) {
                        start = (*top, col);
                    }
                } else {
                    active.remove(&col);
                }
                if width > 1 || height > 1 || start.0 != i {
                    ranges.insert(start, (i + height, col + width));
                }
                *remaining = remaining.checked_sub(((col + width - row.len()) * 24) as u64).ok_or_else(bad)?;
                row.resize(col, String::new());
                row.push(c.all("p").iter().map(|p| p.said()).collect::<Vec<_>>().join("\n"));
                row.resize(col + width, String::new());
            }
            rows.push(row);
        }
        for ((r, c), (end, right)) in ranges {
            place.merges.push(format!("{}{}:{}{}", column(c + 1), r + 1, column(right), end));
        }
        d.blocks.push(Block::Table { rows, at: place });
        return Ok(());
    }
    if n.name == "p" && n.all("tbl").is_empty() {
        d.blocks.push(Block::Paragraph { text: n.said(), at: at.clone() });
        return Ok(());
    }
    if n.name == "t" {
        d.blocks.push(Block::Paragraph { text: n.text.clone(), at: at.clone() });
        return Ok(());
    }
    for c in &n.kids {
        word(c, at, d, remaining)?;
    }
    Ok(())
}
pub(super) fn parse(parts: &Parts, d: &mut Document) -> AppResult<()> {
    let mut xml = Map::new();
    let mut budget = LIMIT;
    for (k, b) in parts {
        if k.ends_with(".xml") || k.ends_with(".rels") || k.ends_with(".hpf") {
            if k.len() > 512 {
                return Err(bad());
            }
            let n = parse_tree(b, &mut budget)?;
            if (k == "word/document.xml" && n.name != "document")
                || (k.starts_with("Contents/section") && !matches!(n.name.as_str(), "sec" | "section"))
                || (k == "xl/workbook.xml" && n.name != "workbook")
            {
                return Err(bad());
            }
            if n.tracked() {
                d.warnings.push("변경 내용 추적이 남아 있습니다.".into())
            }
            xml.insert(k.as_str(), n);
        }
    }
    if d.format != Xlsx {
        let mut found = false;
        for (k, n) in xml {
            if (d.format == Docx && k.starts_with("word/") && k.ends_with(".xml"))
                || (d.format == Hwpx && k.starts_with("Contents/section"))
            {
                if k == "word/document.xml" || d.format == Hwpx {
                    found = true
                }
                word(&n, &Place { section: Some(k.into()), ..Place::default() }, d, &mut budget)?;
            }
        }
        return if found { Ok(()) } else { Err(bad()) };
    }
    let shared: Vec<_> =
        xml.get("xl/sharedStrings.xml").into_iter().flat_map(|n| n.all("si")).map(|n| n.value("t")).collect();
    let book = xml.get("xl/workbook.xml").ok_or_else(bad)?;
    let links: Map<_, _> = xml
        .get("xl/_rels/workbook.xml.rels")
        .into_iter()
        .flat_map(|n| n.all("Relationship"))
        .map(|n| (n.a("Id"), n.a("Target")))
        .collect();
    let sheets = book.all("sheet");
    if sheets.is_empty() {
        return Err(bad());
    }
    let dates = date_styles(xml.get("xl/styles.xml"));
    let late = book.all("workbookPr").first().is_some_and(|w| matches!(w.a("date1904"), "1" | "true"));
    let mut formulas = vec![];
    let mut seen = Set::new();
    let mut comments = Map::new();
    for (i, s) in sheets.iter().enumerate() {
        let path = links
            .get(s.a("id"))
            .map(|t| if t.starts_with('/') { t.trim_start_matches('/').to_owned() } else { format!("xl/{t}") })
            .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", i + 1));
        let sheet = xml.get(path.as_str()).ok_or_else(bad)?;
        if let Some((dir, file)) = path.rsplit_once('/')
            && let Some(rels) = xml.get(format!("{dir}/_rels/{file}.rels").as_str())
        {
            for link in rels.all("Relationship") {
                if let Some(target) = link.a("Target").rsplit('/').next()
                    && target.to_lowercase().contains("comment")
                {
                    comments.insert(target, s.a("name").to_owned());
                }
            }
        }
        if sheet.name != "worksheet" || !seen.insert(path) || s.a("name").len() > 256 {
            return Err(bad());
        }
        let hidden = |n: &Node| matches!(n.a("hidden"), "1" | "true");
        let cols: Vec<_> = sheet
            .all("col")
            .into_iter()
            .filter(|c| hidden(c))
            .map(|c| Ok((check(c.a("min").parse())?, check(c.a("max").parse())?)))
            .collect::<AppResult<_>>()?;
        let hide = matches!(s.a("state"), "hidden" | "veryHidden");
        if hide || !cols.is_empty() {
            d.warnings.push(format!("“{}” 시트에 숨긴 시트나 열이 있습니다.", s.a("name")))
        }
        let mut merges: Vec<_> =
            sheet.all("mergeCell").iter().map(|n| n.a("ref").to_owned()).filter(|s| s.contains(':')).collect();
        for (j, r) in sheet.all("row").iter().enumerate() {
            budget = budget.checked_sub(256 + cols.len() as u64 * 16).ok_or_else(bad)?;
            let row = r.a("r").parse().unwrap_or(j + 1);
            if row > 1048576 {
                return Err(bad());
            }
            let mut cells = vec![];
            for c in r.all("c") {
                let col = c
                    .a("r")
                    .bytes()
                    .take_while(u8::is_ascii_uppercase)
                    .fold(0usize, |a, b| a.saturating_mul(26).saturating_add((b - 64) as usize));
                if col > 16384 {
                    return Err(bad());
                }
                let gap = col.saturating_sub(1).saturating_sub(cells.len());
                let v = c.value("v");
                let f = c.value("f");
                let val = match c.a("t") {
                    "s" => shared.get(check(v.parse::<usize>())?).ok_or_else(bad)?.clone(),
                    "inlineStr" => c.value("t"),
                    "" | "n" if c.a("s").parse().is_ok_and(|s: usize| dates.contains(&s)) => date_text(&v, late),
                    _ => v,
                };
                if !f.is_empty() {
                    let at = Place {
                        sheet: Some(s.a("name").into()),
                        row: Some(row),
                        cell: Some(c.a("r").into()),
                        hidden: hide || hidden(r),
                        ..Place::default()
                    };
                    if val.is_empty() {
                        d.warnings.push(format!("{}: 수식의 계산 결과가 없습니다.", at.label()))
                    }
                    formulas.push(Block::Paragraph { text: format!("={f}"), at })
                }
                budget = budget.checked_sub(((gap + 1) * 24 + val.len() + f.len()) as u64).ok_or_else(bad)?;
                cells.resize(cells.len() + gap, String::new());
                cells.push(val);
            }
            d.blocks.push(Block::Table {
                rows: vec![cells],
                at: Place {
                    sheet: Some(s.a("name").into()),
                    row: Some(row),
                    hidden: hide || hidden(r),
                    hidden_columns: cols.clone(),
                    merges: std::mem::take(&mut merges),
                    ..Place::default()
                },
            })
        }
    }
    d.blocks.extend(formulas);
    for (k, n) in &xml {
        let k = *k;
        if k.to_lowercase().contains("comment") {
            for c in n.all("comment").into_iter().chain(n.all("ThreadedComment")) {
                d.blocks.push(Block::Paragraph {
                    text: if c.name == "comment" { c.value("t") } else { c.value("text") },
                    at: Place {
                        sheet: k.rsplit('/').next().and_then(|base| comments.get(base)).cloned(),
                        section: Some(k.into()),
                        cell: Some(c.a("ref").into()),
                        ..Place::default()
                    },
                })
            }
        }
    }
    Ok(())
}
/// Which cell styles show a number as a date or time.
fn date_styles(styles: Option<&Node>) -> Set<usize> {
    let Some(styles) = styles else { return Set::new() };
    let own: Set<&str> = styles
        .all("numFmt")
        .into_iter()
        .filter(|n| {
            let (mut quoted, mut bracket, mut skip) = (false, false, false);
            n.a("formatCode").chars().any(|c| {
                if std::mem::take(&mut skip) {
                    return false;
                }
                match c {
                    '"' => quoted = !quoted,
                    '[' if !quoted => bracket = true,
                    ']' if !quoted => bracket = false,
                    '\\' | '_' if !quoted => skip = true,
                    'y' | 'Y' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => return !quoted && !bracket,
                    _ => {}
                }
                false
            })
        })
        .map(|n| n.a("numFmtId"))
        .collect();
    let shown = |n: &&Node| {
        let id = n.a("numFmtId");
        own.contains(id) || id.parse().is_ok_and(|i: u32| matches!(i, 14..=22 | 27..=36 | 45..=47 | 50..=58))
    };
    let list = styles.all("cellXfs").first().map(|x| x.all("xf")).unwrap_or_default();
    list.iter().enumerate().filter(|(_, n)| shown(n)).map(|(i, _)| i).collect()
}
/// A spreadsheet's day number as a date. Anything that is not one stays as it is.
fn date_text(v: &str, late: bool) -> String {
    let Some(n) = v.parse::<f64>().ok().filter(|n| (0.0..2_958_466.0).contains(n)) else { return v.into() };
    let minutes = ((n + if late { 1462.0 } else { 0.0 }) * 1440.0).round() as i64;
    let (day, m) = (minutes / 1440, minutes % 1440);
    let time = format!("{:02}:{:02}", m / 60, m % 60);
    if day == 0 {
        return time;
    }
    // Days since 0000-03-01; day 0 of a spreadsheet is 1899-12-30.
    let z = day + 693_899;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let date = format!("{:04}-{month:02}-{:02}", yoe + era * 400 + i64::from(month <= 2), doy - (153 * mp + 2) / 5 + 1);
    if m == 0 { date } else { format!("{date} {time}") }
}
use pii::{Kind, Rules};
type Counts = Map<Kind, usize>;
pub(super) fn clean(s: &str, chosen: &Rules, counts: &mut Counts) -> String {
    let hits = chosen.find(s);
    for h in &hits {
        *counts.entry(h.kind).or_default() += 1
    }
    pii::mask(s, &hits)
}
impl Node {
    fn text_runs<'a>(&'a mut self, out: &mut Vec<&'a mut String>) {
        if self.name == "t" {
            out.push(&mut self.text)
        } else {
            for c in &mut self.kids {
                c.text_runs(out)
            }
        }
    }
    fn verify(&self, chosen: &Rules) -> AppResult<()> {
        let found = |s: &str| !chosen.find(s).is_empty();
        if found(&self.text)
            || self.original.iter().any(|(_, v)| found(v))
            || matches!(self.name.as_str(), "p" | "si" | "is" | "comment") && found(&self.value("t"))
        {
            return Err(AppError::invalid("가린 파일에 개인정보가 남아 있어 저장하지 않았습니다."));
        }
        for c in &self.kids {
            c.verify(chosen)?
        }
        Ok(())
    }
    fn scrub(&mut self, chosen: &Rules, counts: &mut Counts) {
        self.kids.retain(|n| {
            !matches!(
                n.name.as_str(),
                "definedNames" | "externalReferences" | "oleObject" | "object" | "drawing" | "pict" | "hyperlinkBase"
            )
        });
        if matches!(self.name.as_str(), "p" | "si" | "is" | "comment") && self.all("tbl").is_empty() {
            let mut runs = vec![];
            self.text_runs(&mut runs);
            let joined: String = runs.iter().map(|s| s.as_str()).collect();
            let hits = chosen.find(&joined);
            let mut selected = hits.iter().peekable();
            if selected.peek().is_some() {
                let mut pos = 0;
                for run in runs {
                    let mut replacement = String::new();
                    for c in run.chars() {
                        while selected.peek().is_some_and(|h| h.end <= pos) {
                            selected.next();
                        }
                        if let Some(h) = selected.peek().filter(|h| h.start <= pos) {
                            if h.start == pos {
                                *counts.entry(h.kind).or_default() += 1;
                                replacement.push_str(&format!("[{}]", h.kind.label()));
                            }
                        } else {
                            replacement.push(c)
                        }
                        pos += 1;
                    }
                    *run = replacement;
                }
            }
        }
        for (k, v) in &mut self.original {
            if matches!(k.rsplit(':').next(), Some("author" | "initials" | "lastModifiedBy" | "creator")) {
                v.clear()
            } else if !k.starts_with("xmlns") {
                *v = clean(v, chosen, counts)
            }
        }
        if matches!(self.name.as_str(), "author" | "creator" | "lastModifiedBy" | "Author" | "LastSavedBy") {
            self.text.clear()
        }
        if self.name == "c" && self.a("t") != "s" {
            let old = self.value("v");
            let new = clean(&old, chosen, counts);
            let formula = self.value("f");
            let safe = clean(&formula, chosen, counts);
            if old != new || formula != safe {
                self.kids.clear();
                self.original.retain(|(k, _)| k != "t");
                self.original.push(("t".into(), "str".into()));
                self.kids.push(Node {
                    tag: "v".into(),
                    name: "v".into(),
                    text: if formula != safe { format!("{new} [={safe}]") } else { new },
                    ..Node::default()
                });
            }
        }
        self.text = clean(&self.text, chosen, counts);
        for c in &mut self.kids {
            c.scrub(chosen, counts)
        }
    }
    fn render(&self, s: &mut String) {
        s.push('<');
        s.push_str(&self.tag);
        for (k, v) in &self.original {
            s.push_str(&format!(" {k}=\"{}\"", esc(v)))
        }
        s.push('>');
        s.push_str(&esc(&self.text));
        for c in &self.kids {
            c.render(s)
        }
        s.push_str("</");
        s.push_str(&self.tag);
        s.push('>')
    }
}
fn sanitize(parts: &mut Parts, chosen: &Rules, counts: &mut Counts) -> AppResult<()> {
    inspect(parts)?;
    parts.retain(|k, _| {
        !k.starts_with("docProps/")
            && !k.contains("/embeddings/")
            && !k.contains("/media/")
            && !k.starts_with("BinData/")
            && !k.starts_with("Preview/")
            && !k.starts_with("customXml/")
            && (k.ends_with(".xml") || k.ends_with(".rels") || k.ends_with(".hpf") || k == "mimetype")
    });
    for (k, b) in parts {
        if k == "mimetype" {
            if b != b"application/hwp+zip" {
                return Err(bad());
            }
            continue;
        }
        if !chosen.find(k).is_empty() {
            return Err(bad());
        }
        let mut n = tree(b)?;
        if n.name == "package" {
            for child in &mut n.kids {
                if child.name == "metadata" {
                    child.kids.retain(|m| {
                        !matches!(m.a("name"), "creator" | "lastsaveby" | "author" | "Creator" | "LastSavedBy")
                    });
                }
                if child.name == "manifest" {
                    child.kids.retain(|m| !m.a("href").contains("Preview/") && !m.a("href").contains("BinData/"));
                }
            }
        }
        n.kids.retain(|c| {
            c.a("TargetMode") != "External"
                && ![c.a("Target"), c.a("PartName"), c.a("href"), c.a("full-path")].iter().any(|v| {
                    ["docProps/", "Preview/", "thumbnail", "media/", "embeddings/", "customXml/", "vbaProject"]
                        .iter()
                        .any(|p| v.contains(p))
                })
        });
        n.scrub(chosen, counts);
        let mut s = String::new();
        n.render(&mut s);
        *b = s.into_bytes()
    }
    Ok(())
}
/// File names often hold a person's name too.
fn masked_name(path: &Path, rules: &Rules) -> String {
    let stem = path.file_stem().map(|s| composed(&s.to_string_lossy())).unwrap_or_default();
    format!("{} (가림)", pii::mask(&stem, &rules.find(&stem)))
}
/// For formats that cannot be written back: the words and tables alone, masked, as a new DOCX.
pub fn redact_as_text(d: &Document, path: &Path, out_dir: &Path, rules: &Rules) -> AppResult<Redacted> {
    let mut counts = Map::new();
    let mut d = d.clone();
    for b in &mut d.blocks {
        match b {
            Block::Paragraph { text, .. } => *text = clean(text, rules, &mut counts),
            Block::Table { rows, .. } => rows.iter_mut().flatten().for_each(|c| *c = clean(c, rules, &mut counts)),
        }
    }
    let name = masked_name(path, rules);
    let dir = check(tempfile::tempdir_in(out_dir))?;
    let draft = dir.path().join("draft.docx");
    write_docx(&draft, &name, &d.blocks)?;
    for (k, v) in unpack(&read(&draft)?)?.ok_or_else(bad)? {
        if k.starts_with("word/") {
            tree(&v)?.verify(rules)?
        }
    }
    let mut t = output::temp_in(out_dir, "docx")?;
    check(t.write_all(&read(&draft)?))?;
    Ok(Redacted { path: output::keep(t, out_dir, &name, "docx")?, counts, dropped: 0 })
}
#[derive(Debug)]
pub struct Redacted {
    pub path: PathBuf,
    pub counts: Counts,
    /// Pictures and other attachments that the copy no longer has.
    pub dropped: usize,
}
pub fn redact(path: &Path, out_dir: &Path, chosen: &Rules) -> AppResult<Redacted> {
    redact_encoded(path, out_dir, chosen, Encoding::Auto)
}
pub fn redact_encoded(path: &Path, out_dir: &Path, chosen: &Rules, encoding: Encoding) -> AppResult<Redacted> {
    validate_path(path)?;
    validate_path(out_dir)?;
    if !check(path.symlink_metadata())?.is_file() {
        return Err(bad());
    }
    let hash = output::sha256(path)?;
    let (f, s, mut parts) = load_as(path, encoding)?;
    let mut counts = Map::new();
    let mut dropped = 0;
    let ext = match f {
        Txt => "txt",
        Csv => "csv",
        Docx => "docx",
        Xlsx => "xlsx",
        Hwpx => "hwpx",
        _ => return Err(AppError::invalid(capability(f).why.unwrap_or("지원하지 않습니다."))),
    };
    let mut t = output::temp_in(out_dir, ext)?;
    if matches!(f, Txt | Csv) {
        let data = if f == Csv {
            let mut rows = csv(&s)?;
            for c in rows.iter_mut().flatten() {
                *c = clean(c, chosen, &mut counts)
            }
            super::export::csv_bytes(&rows)
        } else {
            clean(&s, chosen, &mut counts).into_bytes()
        };
        check(t.write_all(&data))?
    } else {
        let extra = |k: &&String| ["media/", "embeddings/", "BinData/"].iter().any(|d| k.contains(d));
        dropped = parts.keys().filter(extra).count();
        sanitize(&mut parts, chosen, &mut counts)?;
        pack(&mut t, &parts)?
    }
    drop(parts);
    check(t.flush())?;
    let (format, text, reopened) = load(t.path())?;
    let mut residual = Map::new();
    if format != f {
        return Err(bad());
    }
    if matches!(f, Txt | Csv) {
        clean(&text, chosen, &mut residual);
    } else {
        for (k, v) in &reopened {
            if k != "mimetype" {
                tree(v)?.verify(chosen)?
            }
        }
    }
    drop(reopened);
    for b in extract(t.path())?.blocks {
        match b {
            Block::Paragraph { text, .. } => {
                clean(&text, chosen, &mut residual);
            }
            Block::Table { rows, .. } => {
                for c in rows.iter().flatten() {
                    clean(c, chosen, &mut residual);
                }
            }
        }
    }
    if !residual.is_empty() || hash != output::sha256(path)? {
        return Err(AppError::invalid("개인정보가 남았거나 원본이 바뀌어 저장하지 않았습니다. 다시 시도하세요."));
    }
    Ok(Redacted { path: output::keep(t, out_dir, &masked_name(path, chosen), ext)?, counts, dropped })
}

pub fn selective(mut d: Document, dir: &Path, rules: &Rules, choices: &[(String, bool)]) -> AppResult<Redacted> {
    let mut counts = Map::new();
    let mut choices = choices.iter();
    let changed = || AppError::invalid("문서가 바뀌었습니다. 가릴 곳을 다시 확인하세요.");
    let mut keep = vec![];
    let mut edit = |s: &mut String| -> AppResult<()> {
        let mut selected = vec![];
        for h in rules.find(s) {
            let (value, yes) = choices.next().ok_or_else(changed)?;
            if value != &h.text {
                return Err(changed());
            }
            if *yes {
                *counts.entry(h.kind).or_default() += 1;
                selected.push(h)
            } else {
                keep.push(h.text)
            }
        }
        *s = pii::mask(s, &selected);
        Ok(())
    };
    for b in &mut d.blocks {
        match b {
            Block::Paragraph { text, .. } => edit(text)?,
            Block::Table { rows, .. } => {
                for value in rows.iter_mut().flatten() {
                    edit(value)?
                }
            }
        }
    }
    if choices.next().is_some() || counts.is_empty() {
        return Err(changed());
    }
    let dir_tmp = check(tempfile::tempdir_in(dir))?;
    let path = dir_tmp.path().join("draft.docx");
    write_docx(&path, "가린 문서", &d.blocks)?;
    let saved = extract(&path)?;
    let mut left = vec![];
    for block in saved.blocks {
        let mut scan = |s: &str| left.extend(rules.find(s).into_iter().map(|h| h.text));
        match block {
            Block::Paragraph { text, .. } => scan(&text),
            Block::Table { rows, .. } => {
                for s in rows.iter().flatten() {
                    scan(s)
                }
            }
        }
    }
    if left != keep {
        return Err(AppError::invalid("선택한 대로 가려지지 않아 저장하지 않았습니다."));
    }
    let mut tmp = output::temp_in(dir, "docx")?;
    check(tmp.write_all(&read(&path)?))?;
    Ok(Redacted { path: output::keep(tmp, dir, "가린 문서", "docx")?, counts, dropped: 0 })
}
