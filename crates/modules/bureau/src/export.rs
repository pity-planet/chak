use super::*;
use sha2::{Digest, Sha256};
pub(super) fn esc(s: &str) -> String {
    // XML has no way to write most control characters.
    let s: String = s.chars().filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')).collect();
    quick_xml::escape::escape(s).into_owned()
}
pub(super) fn pack(t: &mut tempfile::NamedTempFile, parts: &Parts) -> AppResult<()> {
    let mut z = ZipWriter::new(t.as_file_mut());
    for (k, v) in parts.iter().filter(|(k, _)| *k == "mimetype").chain(parts.iter().filter(|(k, _)| *k != "mimetype")) {
        check(
            z.start_file(k.as_str(), SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)),
        )?;
        check(z.write_all(v))?;
    }
    check(z.finish())?;
    Ok(())
}
fn temp(path: &Path) -> AppResult<tempfile::NamedTempFile> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    validate_path(dir)?;
    output::temp_in(dir, "tmp")
}
fn save(t: tempfile::NamedTempFile, path: &Path) -> AppResult<()> {
    check(t.as_file().sync_all())?;
    t.persist_noclobber(path).map_err(|e| output::io(&e.error))?;
    Ok(())
}
pub(super) fn csv_bytes(rows: &[Vec<String>]) -> Vec<u8> {
    let mut s = String::from("\u{feff}");
    for row in rows {
        for (i, c) in row.iter().enumerate() {
            if i > 0 {
                s.push(',')
            }
            s.push('"');
            if c.trim_start().starts_with(['=', '+', '-', '@']) && amount(c).is_none()
                || c.starts_with(['\t', '\r', '\n'])
            {
                s.push('\'')
            }
            s.push_str(&c.replace('"', "\"\""));
            s.push('"')
        }
        s.push_str("\r\n")
    }
    s.into_bytes()
}
pub fn write_csv(path: &Path, rows: &[Vec<String>]) -> AppResult<()> {
    let mut t = temp(path)?;
    check(t.write_all(&csv_bytes(rows)))?;
    save(t, path)
}
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
fn office_file(path: &Path, mut parts: Parts, main: &str, ty: &str, extra: String) -> AppResult<()> {
    parts.insert("_rels/.rels".into(),format!(r#"<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="{main}"/></Relationships>"#).into_bytes());
    parts.insert("[Content_Types].xml".into(),format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{main}" ContentType="application/vnd.openxmlformats-officedocument.{ty}.main+xml"/>{extra}</Types>"#).into_bytes());
    let mut t = temp(path)?;
    pack(&mut t, &parts)?;
    extract(t.path())?;
    save(t, path)
}
pub type Sheet = (String, Vec<Vec<String>>);
pub fn write_xlsx(path: &Path, sheets: &[Sheet]) -> AppResult<()> {
    let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut parts = Map::new();
    let mut names = Set::new();
    let mut types = String::new();
    let mut book = format!(r#"<workbook xmlns="{ns}" xmlns:r="{REL}"><sheets>"#);
    let mut rel = format!(r#"<Relationships xmlns="{PKG}">"#);
    for (i, (name, rows)) in sheets.iter().enumerate() {
        if name.is_empty()
            || name.contains(['[', ']', '*', '?', ':', '/', '\\'])
            || name.chars().count() > 31
            || !names.insert(name.to_lowercase())
            || rows.len() > 1048576
        {
            return Err(bad());
        }
        let id = i + 1;
        let target = format!("worksheets/sheet{id}.xml");
        book.push_str(&format!(r#"<sheet name="{}" sheetId="{id}" r:id="rId{id}"/>"#, esc(name)));
        rel.push_str(&format!(r#"<Relationship Id="rId{id}" Type="{REL}/worksheet" Target="{target}"/>"#));
        types.push_str(&format!(r#"<Override PartName="/xl/{target}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        let mut xml = format!(r#"<worksheet xmlns="{ns}"><sheetData>"#);
        for (j, row) in rows.iter().enumerate() {
            let num = j + 1;
            xml.push_str(&format!(r#"<row r="{num}">"#));
            if row.len() > 16384 {
                return Err(bad());
            }
            for (k, v) in row.iter().enumerate() {
                let pos = format!("{}{num}", column(k + 1));
                if v.parse::<f64>().is_ok_and(f64::is_finite)
                    && !v.starts_with('+')
                    && !(v.starts_with('0') && v.len() > 1 && !v.starts_with("0."))
                    && v.len() <= 15
                {
                    xml.push_str(&format!(r#"<c r="{pos}"><v>{v}</v></c>"#))
                } else {
                    xml.push_str(&format!(
                        r#"<c r="{pos}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                        esc(v)
                    ))
                }
            }
            xml.push_str("</row>")
        }
        xml.push_str("</sheetData></worksheet>");
        parts.insert(format!("xl/{target}"), xml.into_bytes());
    }
    book.push_str("</sheets></workbook>");
    rel.push_str("</Relationships>");
    parts.insert("xl/workbook.xml".into(), book.into_bytes());
    parts.insert("xl/_rels/workbook.xml.rels".into(), rel.into_bytes());
    office_file(path, parts, "xl/workbook.xml", "spreadsheetml.sheet", types)
}
pub fn write_docx(path: &Path, title: &str, blocks: &[Block]) -> AppResult<()> {
    let para = |s: &str| {
        let lines: Vec<String> =
            s.split('\n').map(|l| format!(r#"<w:t xml:space="preserve">{}</w:t>"#, esc(l))).collect();
        format!("<w:p><w:r>{}</w:r></w:p>", lines.join("<w:br/>"))
    };
    let mut xml = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        esc(title)
    );
    for b in blocks {
        match b {
            Block::Paragraph { text, .. } => xml.push_str(&para(text)),
            Block::Table { rows, .. } => {
                let line = |side: &str| format!(r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="808080"/>"#);
                let lines: String = ["top", "left", "bottom", "right", "insideH", "insideV"].map(line).concat();
                let grid = "<w:gridCol/>".repeat(rows.iter().map(Vec::len).max().unwrap_or(0));
                xml.push_str(&format!(r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>{lines}</w:tblBorders></w:tblPr><w:tblGrid>{grid}</w:tblGrid>"#));
                for row in rows {
                    xml.push_str("<w:tr>");
                    for v in row {
                        xml.push_str(&format!("<w:tc>{}</w:tc>", para(v)))
                    }
                    xml.push_str("</w:tr>")
                }
                // Word wants a paragraph between two tables and after the last.
                xml.push_str("</w:tbl><w:p/>")
            }
        }
    }
    xml.push_str("</w:body></w:document>");
    office_file(
        path,
        Map::from([("word/document.xml".into(), xml.into_bytes())]),
        "word/document.xml",
        "wordprocessingml.document",
        String::new(),
    )
}
#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub modified: u64,
}
#[derive(Debug, Default)]
pub struct Manifest {
    pub entries: Vec<Entry>,
}
pub fn evidence(files: &[PathBuf], out_zip: &Path) -> AppResult<Manifest> {
    evidence_checked(files, out_zip, &[])
}
pub fn evidence_checked(files: &[PathBuf], out_zip: &Path, needs: &[String]) -> AppResult<Manifest> {
    if needs.len() > 500 || needs.iter().any(|s| s.len() > 512) {
        return Err(AppError::invalid("증빙 목록은 500개 이내로 입력하세요."));
    }
    let mut m = Manifest::default();
    let mut parts = Map::new();
    let mut names = Set::from(["목록.csv".to_owned()]);
    if !needs.is_empty() {
        names.insert("확인.csv".to_owned());
    }
    let mut rows = vec![vec!["이름".into(), "크기".into(), "SHA-256".into(), "수정일(Unix 초)".into()]];
    let mut total = 0;
    for p in files {
        let b = read(p)?;
        total += b.len();
        if total > LIMIT as usize || parts.len() >= 9999 {
            return Err(bad());
        }
        let base = output::safe_stem(check(p.file_name().and_then(|s| s.to_str()).ok_or(()))?);
        let mut name = base.clone();
        let mut i = 1;
        while !names.insert(name.to_lowercase()) {
            name = format!("{i}_{base}");
            i += 1
        }
        let modified = check(check(check(p.metadata())?.modified())?.duration_since(std::time::UNIX_EPOCH))?.as_secs();
        let sha256 = digest(&b);
        let size = b.len() as u64;
        rows.push(vec![name.clone(), size.to_string(), sha256.clone(), modified.to_string()]);
        parts.insert(name.clone(), b);
        m.entries.push(Entry { name, size, sha256, modified })
    }
    if !needs.is_empty() {
        let mut report = vec![vec!["요구 항목".into(), "결과".into(), "일치 파일".into()]];
        for need in needs {
            let matches: Vec<_> =
                m.entries.iter().filter(|e| candidate(&e.name, need, "", "")).map(|e| e.name.as_str()).collect();
            let status = match matches.len() {
                0 => "누락",
                1 => "확인",
                _ => "중복",
            };
            report.push(vec![need.clone(), status.into(), matches.join(" · ")]);
        }
        parts.insert("확인.csv".into(), csv_bytes(&report));
    }
    parts.insert("목록.csv".into(), csv_bytes(&rows));
    let mut t = temp(out_zip)?;
    pack(&mut t, &parts)?;
    drop(parts);
    let reopened = unpack(&read(t.path())?)?.ok_or_else(bad)?;
    for (p, e) in files.iter().zip(&m.entries) {
        if output::sha256(p)? != e.sha256 || digest(reopened.get(&e.name).ok_or_else(bad)?) != e.sha256 {
            return Err(bad());
        }
    }
    save(t, out_zip)?;
    Ok(m)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}
