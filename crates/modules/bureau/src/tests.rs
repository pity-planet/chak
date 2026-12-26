#![allow(clippy::unwrap_used)]
use super::*;
use pii::{Kind, Kind::*, Rules};
fn rules(k: &[Kind]) -> Rules {
    Rules { kinds: k.to_vec(), words: vec![] }
}
fn archive(p: &Path, items: &[(&str, &str)]) {
    let mut t = output::temp_in(p.parent().unwrap(), "zip").unwrap();
    pack(&mut t, &items.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())).collect()).unwrap();
    t.persist_noclobber(p).unwrap();
}
#[test]
fn protected_and_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    for (i, xml) in
        ["<sec><p>", "<!DOCTYPE sec><sec/>", &format!("{}{}", "<a>".repeat(201), "</a>".repeat(201))].iter().enumerate()
    {
        let p = dir.path().join(i.to_string());
        archive(&p, &[("Contents/section0.xml", xml)]);
        assert!(extract(&p).is_err())
    }
    let p = dir.path().join("old");
    fs::write(&p, b"HWP Document File").unwrap();
    assert_eq!(detect(&p).unwrap(), Hwp);
    assert!(extract(&p).is_err());
    let p = dir.path().join("bad");
    archive(&p, &[("../escape", "bad")]);
    assert!(detect(&p).is_err());
    let p = dir.path().join("bomb");
    let mut z = ZipWriter::new(fs::File::create_new(&p).unwrap());
    z.start_file(
        "Contents/section0.xml",
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    z.write_all(&vec![0; 1000000]).unwrap();
    z.finish().unwrap();
    assert!(detect(&p).is_err());
    let p = dir.path().join("enc");
    archive(&p, &[("META-INF/manifest.xml", "<encryption-data/>")]);
    assert_eq!(detect(&p).unwrap(), Protected)
}
#[test]
fn privacy() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (i, items) in [
        vec![
            (
                "word/document.xml",
                "<w:document><w:p><w:r><w:t>가상 000101-</w:t></w:r><w:r><w:t>3000000</w:t></w:r></w:p></w:document>",
            ),
            ("docProps/core.xml", "<creator>가상작성자</creator>"),
        ],
        vec![
            ("xl/workbook.xml", r#"<workbook><sheets><sheet name="비밀" state="hidden"/></sheets></workbook>"#),
            ("xl/sharedStrings.xml", "<sst><si><t>000101-3000000</t></si></sst>"),
            ("xl/worksheets/sheet1.xml", r#"<worksheet><row r="9" hidden="1"><c t="s"><v>0</v></c></row></worksheet>"#),
        ],
        vec![
            ("Contents/section0.xml", "<sec><p><t>000101-3000000</t></p></sec>"),
            ("Preview/PrvText.txt", "000101-3000000"),
        ],
    ]
    .iter()
    .enumerate()
    {
        let p = d.join(i.to_string());
        archive(&p, items);
        let hash = output::sha256(&p).unwrap();
        if i == 1 {
            assert!(
                matches!(extract(&p).unwrap().blocks.first(),Some(Block::Table{at,..})if at.hidden&&at.row==Some(9))
            )
        }
        let r = redact(&p, d, &rules(&[Resident])).unwrap();
        assert_eq!(r.counts[&Resident], 1);
        let parts = unpack(&read(&r.path).unwrap()).unwrap().unwrap();
        assert!(parts.values().all(|b| !contains(b, b"000101") && !contains(b, "가상작성자".as_bytes())));
        assert!(parts.values().any(|b| contains(b, "[주민등록번호]".as_bytes())));
        assert_eq!(hash, output::sha256(&p).unwrap())
    }
    let p = d.join("tracked");
    archive(&p, &[("word/document.xml", "<w:document><w:del/></w:document>")]);
    assert!(redact(&p, d, &rules(&[Resident])).is_err())
}
#[test]
fn evaluations() {
    let d = tempfile::tempdir().unwrap();
    let mut docs = vec![];
    for file in 0..3 {
        let mut rows = vec![vec![
            if file == 0 { "이름" } else { "성명" }.into(),
            "번호".into(),
            "총평".into(),
            "의견A".into(),
            "의견B".into(),
        ]];
        for i in (0..74).filter(|i| i % 3 == file) {
            let id = i % 73;
            rows.push(vec![
                format!("가상{id}"),
                id.to_string(),
                "총평글".into(),
                if i == 0 { "" } else { "좋음" }.into(),
                if i % 2 == 0 { "의견" } else { "" }.into(),
            ])
        }
        let p = d.path().join(file.to_string());
        write_xlsx(&p, &[("평가".into(), rows)]).unwrap();
        docs.push((file.to_string(), extract(&p).unwrap()))
    }
    let schema = Schema {
        columns: ["이름", "번호", "총평", "의견A", "의견B"]
            .iter()
            .map(|&s| Column {
                name: s.into(),
                aliases: if s == "이름" { vec!["성명".into()] } else { vec![] },
                required: s != "의견B",
                kind: if s == "번호" { DataType::Number } else { DataType::Text },
            })
            .collect(),
        keys: vec!["이름".into(), "번호".into()],
    };
    let m = merge(&docs, &schema);
    assert_eq!(m.rows.iter().map(|r| &r["이름"].value).collect::<Set<_>>().len(), 73);
    assert_eq!(m.unique_keys, 73);
    assert_eq!(m.issues.len(), 2);
    assert!(m.issues.iter().any(|i| matches!(i, Issue::Duplicate(_))));
    let r = reconcile(&m);
    assert!(r.balanced);
    assert_eq!(r.counts["총평"], 74);
    assert_eq!(r.counts["의견A"], 73);
    assert_eq!(r.counts["의견B"], 37);
    assert_eq!(m.rows[0]["번호"].at.cell.as_deref(), Some("B2"))
}
#[test]
fn outputs() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let a = d.join("a");
    let b = d.join("b");
    fs::write(&a, encoding_rs::EUC_KR.encode("열,값\n글,하나").0).unwrap();
    write_csv(&b, &[vec!["열".into(), "값".into()], vec!["글".into(), "=2".into()]]).unwrap();
    let first = extract(&a).unwrap();
    let changes = compare(&first, &extract(&b).unwrap());
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].before.as_deref(), Some("하나"));
    assert_eq!(changes[0].after.as_deref(), Some("'=2"));
    assert_eq!(changes[0].at_before.as_ref().unwrap().cell.as_deref(), Some("B2"));
    let p = d.join("report");
    write_docx(&p, "시험", &first.blocks).unwrap();
    assert_eq!(extract(&p).unwrap().blocks.len(), 3);
    let z = d.join("out");
    let m = evidence(&[a.clone(), a.clone()], &z).unwrap();
    assert_ne!(m.entries[0].name, m.entries[1].name);
    assert_eq!(m.entries[0].sha256, output::sha256(&a).unwrap());
    assert!(write_csv(&a, &[]).is_err());
}
#[test]
fn patterns() {
    for (s, k) in [
        ("000101-5000000", Foreign),
        ("010-0000-0000", Phone),
        ("02-000-0000", Phone),
        ("02)000-0000", Phone),
        ("(02) 000-0000", Phone),
        ("+82 10 0000 0000", Phone),
        ("+82 (0)2-000-0000", Phone),
        ("+821000000000", Phone),
        ("a@example.invalid", Email),
        ("4111 1111 1111 1111", Card),
        ("계좌 123-456-789012", Account),
        ("M00000000", Passport),
        ("11-00-000000-00", License),
        ("가상로 123", Address),
        ("123-45-67891", Business),
    ] {
        assert_eq!(pii::find(s).first().map(|h| h.kind), Some(k), "{s}")
    }
    assert!(pii::find("2026-12-25 금액 100,000원 문서번호 2026-12345").is_empty())
}
#[test]
fn lcs_limit_and_locations() {
    let doc = |s: String| Document {
        format: Txt,
        blocks: vec![Block::Paragraph { text: s, at: Place { section: Some("시험".into()), ..Place::default() } }],
        warnings: vec![],
    };
    let mut lines: Vec<_> = (0..19999).map(|n| n.to_string()).collect();
    let a = doc(lines.join("\n"));
    lines.insert(63, "추가".into());
    lines[130] = "변경".into();
    let changes = compare(&a, &doc(lines.join("\n")));
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].kind, ChangeKind::Added);
    assert_eq!(changes[1].at_before.as_ref().unwrap().row, Some(130));
    assert_eq!(changes[1].at_after.as_ref().unwrap().row, Some(131));
}
#[test]
fn encodings_and_masks() {
    let dir = tempfile::tempdir().unwrap();
    let s = "예시 000101-3000000 끝";
    let hits = pii::find(s);
    assert_eq!(hits[0].start, 3);
    assert_eq!(pii::mask(s, &hits), "예시 [주민등록번호] 끝");
    for (i, b) in [
        s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>(),
        s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        format!("\u{feff}{s}").into_bytes(),
    ]
    .iter()
    .enumerate()
    {
        let p = dir.path().join(i.to_string());
        fs::write(&p, b).unwrap();
        let out = redact(&p, dir.path(), &rules(&[Resident])).unwrap();
        assert_eq!(fs::read_to_string(out.path).unwrap(), "예시 [주민등록번호] 끝")
    }
    assert!(pii::find("4111-1111-1111-1112").is_empty());
    assert!(pii::find("123-45-67890").is_empty())
}
#[test]
fn sheets_and_comments() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("source");
    archive(
        &p,
        &[
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="하나"/><sheet name="둘"/></sheets><definedNames><definedName>000101-3000000</definedName></definedNames></workbook>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><cols><col min="2" max="3" hidden="1"/></cols><row r="3"><c r="B3"><f>1+1</f><v>2</v></c></row></worksheet>"#,
            ),
            (
                "xl/worksheets/sheet2.xml",
                r#"<worksheet><row><c><f>"000101-3000000"</f><v>000101-3000000</v></c></row></worksheet>"#,
            ),
            (
                "xl/comments1.xml",
                r#"<comments><comment ref="B3"><text><t>000101-3000000</t></text></comment></comments>"#,
            ),
        ],
    );
    let doc = extract(&p).unwrap();
    assert_eq!(doc.blocks.len(), 5);
    assert!(matches!(&doc.blocks[0],Block::Table{rows,at}if rows[0][1]=="2"&&at.hidden_columns==[(2,3)]));
    let out = redact(&p, dir.path(), &rules(&[Resident])).unwrap();
    assert!(
        unpack(&read(&out.path).unwrap())
            .unwrap()
            .unwrap()
            .values()
            .all(|b| !contains(b, b"000101") && !contains(b, b"definedName"))
    );
}

#[test]
fn words_and_overlaps() {
    let r = Rules { kinds: vec![Phone], words: vec!["가상인".into(), "인 010-0000-0000번".into()] };
    let s = "담당 가상인 010-0000-0000번 문의";
    assert_eq!(pii::mask(s, &r.find(s)), "담당 [가림] 문의");
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("가상인 연락처.txt");
    fs::write(&p, "가상인 010-0000-0000").unwrap();
    let out = redact(&p, dir.path(), &r).unwrap();
    assert_eq!(out.path.file_name().unwrap().to_str(), Some("[가림] 연락처 (가림).txt"));
    let out = redact_as_text(&extract(&p).unwrap(), &p, dir.path(), &r).unwrap();
    let parts = unpack(&read(&out.path).unwrap()).unwrap().unwrap();
    assert!(parts.values().all(|b| !contains(b, "가상인".as_bytes()) && !contains(b, b"0000")));
}
#[test]
fn dates_and_formulas_in_sheets() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("source");
    archive(
        &p,
        &[
            ("xl/workbook.xml", r#"<workbook><sheets><sheet name="하나"/></sheets></workbook>"#),
            (
                "xl/styles.xml",
                r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="yyyy&quot;년&quot; m&quot;월&quot;"/><numFmt numFmtId="165" formatCode="0&quot;days&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"/></cellXfs></styleSheet>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><row r="1"><c r="A1"><v>46381</v></c><c r="B1" s="1"><v>46381</v></c><c r="C1" s="2"><v>60.5</v></c><c r="D1" s="3"><v>5</v></c><c r="E1"><f>A1*2</f></c></row></worksheet>"#,
            ),
        ],
    );
    let d = extract(&p).unwrap();
    let Some(Block::Table { rows, .. }) = d.blocks.first() else { panic!() };
    assert_eq!(rows[0], ["46381", "2026-12-25", "1900-02-28 12:00", "5", ""]);
    assert!(d.warnings.iter().any(|w| w.contains("E1")));
}
#[test]
fn titles_above_headings_and_units() {
    let t = |rows: &[&[&str]]| Document {
        format: Docx,
        blocks: vec![Block::Table {
            rows: rows.iter().map(|r| r.iter().map(|s| (*s).into()).collect()).collect(),
            at: Place { section: Some("word/document.xml".into()), table: Some(1), ..Place::default() },
        }],
        warnings: vec![],
    };
    let d = t(&[
        &["2026년 평가표", "", ""],
        &["성 명", "점수", "의견"],
        &["가", "85점", "좋음"],
        &["성 명", "점수", "의견"],
        &["나", "1,000", ""],
        &["다", "없음", ""],
    ]);
    assert_eq!(headings(&d), ["성 명", "점수", "의견"]);
    let col = |n: &str, kind| Column { name: n.into(), aliases: vec![], required: true, kind };
    let schema = Schema {
        columns: vec![col("성명", DataType::Text), col("점수", DataType::Number)],
        keys: vec!["성명".into()],
    };
    let m = merge(&[("하나".into(), d), ("둘".into(), t(&[&["딴", "표"]]))], &schema);
    assert_eq!(m.rows.len(), 3);
    assert_eq!(m.unique_keys, 3);
    let kinds: Vec<_> = m.issues.iter().map(std::mem::discriminant).collect();
    assert_eq!(kinds.len(), 4, "{:?}", m.issues);
    assert!(matches!(&m.issues[0], Issue::Outside(c) if c.value == "2026년 평가표"));
    assert!(matches!(&m.issues[1], Issue::Invalid(c, _) if c.value == "없음" && c.at.label() == "본문 표 1 B6"));
    let md = markdown("보고", &report(&m, &schema));
    assert!(md.contains("파일 2개에서 3행") && md.contains("| 점수 | 3 | 542.5 | 85 | 1000 |"), "{md}");
    let dir = tempfile::tempdir().unwrap();
    write_xlsx(&dir.path().join("a.xlsx"), &merged_sheets(&m, &schema)).unwrap();
    assert_eq!(String::from_utf8(csv_bytes(&[vec!["-5".into(), "-a".into()]])).unwrap(), "\u{feff}\"-5\",\"'-a\"\r\n");
}
/// Against files made by Hancom itself: what we read has to agree with the preview text the program stored in them.
#[test]
#[ignore = "needs Hancom Office on this computer"]
fn real_hwp_files() {
    fn walk(d: &Path, v: &mut Vec<PathBuf>) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, v)
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hwt") || x.eq_ignore_ascii_case("hwp")) {
                v.push(p)
            }
        }
    }
    let mut files = vec![];
    walk(Path::new("/Applications/Hancom Office HWP.app/Contents/Resources"), &mut files);
    let (mut read_ok, mut refused, mut agree, mut words, mut hit, mut tables) = (0, vec![], 0, 0, 0, 0);
    for p in &files {
        let b = read(p).unwrap();
        let d = match extract(p) {
            Ok(d) => d,
            Err(e) => {
                refused.push(format!(
                    "{} {:?} {}",
                    p.file_name().unwrap().to_string_lossy(),
                    detect(p).ok(),
                    e.message
                ));
                continue;
            }
        };
        read_ok += 1;
        let mut all = String::new();
        for b in &d.blocks {
            match b {
                Block::Paragraph { text, .. } => all.push_str(text),
                Block::Table { rows, .. } => {
                    tables += 1;
                    rows.iter().flatten().for_each(|c| all.push_str(c))
                }
            }
            all.push('\n')
        }
        let flat = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let all = flat(&all);
        let preview = hwp::preview(&b);
        let v: Vec<String> =
            preview.split(['<', '>', '\r', '\n', '\0']).map(flat).filter(|s| s.chars().count() > 1).collect();
        // The stored preview is cut off, so its last piece may be half a word.
        let v = v.get(..v.len().saturating_sub(1)).unwrap_or_default();
        let ok = v.iter().filter(|w| all.contains(w.as_str())).count();
        words += v.len();
        hit += ok;
        if ok == v.len() {
            agree += 1
        } else if agree + 12 > read_ok {
            println!(
                "{}: {:?}",
                p.file_name().unwrap().to_string_lossy(),
                v.iter().filter(|w| !all.contains(w.as_str())).take(3).collect::<Vec<_>>()
            )
        }
    }
    println!(
        "files {} read {read_ok} agree {agree} pieces {hit}/{words} tables {tables} refused {refused:#?}",
        files.len()
    );
    assert!(read_ok > 0);
}

/// The name as macOS may store it, against the name as it is typed.
#[test]
fn hangul_in_separate_letters() {
    use unicode_normalization::UnicodeNormalization;
    let apart = |s: &str| s.nfd().collect::<String>();
    let dir = tempfile::tempdir().unwrap();
    let r = Rules { kinds: vec![], words: vec![apart("가상인")] };
    let p = dir.path().join(apart("가상인.txt"));
    fs::write(&p, apart("담당 가상인")).unwrap();
    let out = redact(&p, dir.path(), &r).unwrap();
    assert_eq!(fs::read_to_string(&out.path).unwrap(), "담당 [가림]");
    assert_eq!(composed(out.path.file_name().unwrap().to_str().unwrap()), "[가림] (가림).txt");
    let p = dir.path().join("a.docx");
    archive(
        &p,
        &[(
            "word/document.xml",
            &format!("<w:document><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:document>", apart("가상인 끝")),
        )],
    );
    let out = redact(&p, dir.path(), &Rules { kinds: vec![], words: vec!["가상인".into()] }).unwrap();
    assert_eq!(out.counts[&Word], 1);
}

#[test]
fn spans_and_grid() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("source.docx");
    archive(
        &p,
        &[(
            "word/document.xml",
            r#"<document><tbl><tr><tc><gridSpan val="2"/><vMerge val="restart"/><p><t>값</t></p></tc><tc><p><t>끝</t></p></tc></tr><tr><tc><gridSpan val="2"/><vMerge/></tc></tr></tbl></document>"#,
        )],
    );
    let doc = extract(&p).unwrap();
    assert!(matches!(&doc.blocks[0],Block::Table{rows,at} if rows[0]==["값","","끝"]&&at.merges==["A1:B2"]));
    assert_eq!(document_sheets(&doc)[0].1[1][1], "A1");
    let p = d.path().join("source.xlsx");
    archive(
        &p,
        &[
            ("xl/workbook.xml", r#"<workbook><sheet name="표"/></workbook>"#),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><row><c><v>1</v></c></row><mergeCells><mergeCell ref="A1:C2"/></mergeCells></worksheet>"#,
            ),
        ],
    );
    assert_eq!(document_sheets(&extract(&p).unwrap())[0].1[1][2], "A1:C2");
}

#[test]
fn options_and_counts() {
    let doc = |s: &str| Document {
        format: Pdf,
        blocks: vec![Block::Table {
            rows: vec![vec![s.into()]],
            at: Place { table: Some(2), page: Some(3), ..Place::default() },
        }],
        warnings: vec![],
    };
    let a = doc("Ａ \nB");
    let b = doc("AB");
    let mut options = Normalize { spaces: true, breaks: true, characters: true };
    assert!(compare_with(&a, &b, options).is_empty());
    options.breaks = false;
    let summary = summaries(&compare_with(&a, &b, options));
    assert_eq!(summary[0].1[1], ["3쪽", "0", "0", "1"]);
    assert_eq!(summary[1].1[1][0], "표 2");
}

#[test]
fn choose_second_only() {
    let dir = tempfile::tempdir().unwrap();
    let data = Document {
        format: Txt,
        blocks: vec![Block::Paragraph { text: "비밀 또 비밀".into(), at: Place::default() }],
        warnings: vec![],
    };
    let r = Rules { kinds: vec![], words: vec!["비밀".into()] };
    let choices = [("비밀".into(), false), ("비밀".into(), true)];
    assert!(selective(data.clone(), dir.path(), &r, &choices[..1]).is_err());
    let out = selective(data, dir.path(), &r, &choices).unwrap();
    assert!(
        matches!(extract(&out.path).unwrap().blocks.last(),Some(Block::Paragraph{text,..}) if text.starts_with("비밀 또 [")&&text.matches("비밀").count()==1)
    );
}

#[test]
fn locale_and_report() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("in.csv");
    fs::write(&path, encoding_rs::EUC_KR.encode("금액,날짜\n\"1.234,56\",31.12.2026").0).unwrap();
    assert!(extract_as(&path, Encoding::Utf8).is_err());
    let doc = extract_as(&path, Encoding::Korean).unwrap();
    let schema = Schema {
        columns: [("금액", DataType::Number), ("날짜", DataType::Date)]
            .into_iter()
            .map(|(name, kind)| Column { name: name.into(), kind, aliases: vec![], required: true })
            .collect(),
        keys: vec![],
    };
    let data = merge_local(&[("in.csv".into(), doc)], &schema, Locale::De);
    assert_eq!(data.rows[0]["날짜"].value, "2026-12-31");
    assert_eq!(data.rows[0]["금액"].value, "1234.56");
    assert!(data.issues.is_empty());
    assert!(sources(&data).1.iter().flatten().any(|s| s.contains("A2")));
    let p = dir.path().join("summary.xlsx");
    write_xlsx(&p, &[report_sheet(&report(&data, &schema))]).unwrap();
    assert!(document_sheets(&extract(&p).unwrap())[0].1.iter().flatten().any(|s| s == "1234.56"));
}

#[test]
fn folder_terms() {
    let name = "과제A_2026.12.25_영수증.pdf";
    assert!(candidate(name, "영수증", "2026-12-25", "과제a"));
    assert!(!candidate(name, "영수증", "2026-12-24", "과제a"));
    assert!(!candidate(name, "영수증", "", "과제b"));
}

#[test]
fn raster_roundtrip() {
    struct Media(bool);
    impl Progress for Media {
        fn report(&self, _: f64) {}
        fn cancelled(&self) -> bool {
            false
        }
    }
    impl NativeMedia for Media {
        fn pdf_pages(&self, _: &Path) -> AppResult<u32> {
            Ok(1)
        }
        fn render_pdf_page(&self, _: &Path, _: u32, _: u32) -> AppResult<ol_core::media::Bitmap> {
            Ok(ol_core::media::Bitmap { width: 2, height: 1, rgba: vec![0; 8] })
        }
        fn pdf_text(&self, p: &Path, _: u32) -> AppResult<String> {
            if self.0 {
                return Ok("남은 글".into());
            }
            Ok(pdf::open(p)?.extract_text(&[1]).unwrap())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("input.pdf");
    let mut src = pdf::from_jpegs(&[(vec![], 2, 1)]);
    let page = src.get_pages()[&1];
    src.change_page_content(page, b"BT (SECRET) Tj ET".to_vec()).unwrap();
    src.save(&p).unwrap();
    let before = fs::read(&p).unwrap();
    let areas = [[1, 0, 0, 50, 100]];
    let out = raster(&p, &Media(false), &areas, &Media(false)).unwrap();
    assert!(!contains(&fs::read(out).unwrap(), b"SECRET"));
    assert!(raster(&p, &Media(true), &areas, &Media(true)).is_err());
    assert_eq!(fs::read(p).unwrap(), before);
}

#[test]
fn evidence_review() {
    let d = tempfile::tempdir().unwrap();
    let files = [d.path().join("영수증1"), d.path().join("영수증2")];
    for f in &files {
        fs::write(f, b"123").unwrap()
    }
    let p = d.path().join("out.zip");
    evidence_checked(&files, &p, &["영수증".into(), "계약서".into()]).unwrap();
    let zip = unpack(&read(&p).unwrap()).unwrap().unwrap();
    let report = std::str::from_utf8(&zip["확인.csv"]).unwrap();
    assert!(report.contains("중복") && report.contains("누락"));
    assert!(evidence_checked(&files, &p, &[]).is_err());
}
#[test]
fn retry_one_failure() {
    let mut b = ReadBatch::default();
    let doc = || Ok(Document { format: Txt, blocks: vec![], warnings: vec![] });
    b.read(1, None, doc);
    for id in [2, 3] {
        b.read(id, None, || Err(bad()))
    }
    let mut reads = vec![];
    for id in 1..=3 {
        b.read(id, Some(2), || {
            reads.push(id);
            doc()
        })
    }
    assert_eq!(reads, [2]);
    assert_eq!(b.docs.len(), 2);
    assert_eq!(b.errors.keys().copied().collect::<Vec<_>>(), [3]);
}
#[test]
fn approval_data() {
    let doc = Document {
        format: Csv,
        blocks: vec![Block::Table {
            rows: vec![
                vec!["사번".into(), "의견".into()],
                vec!["1".into(), "".into()],
                vec!["1".into(), "내용".into()],
            ],
            at: Place::default(),
        }],
        warnings: vec![],
    };
    let schema = Schema {
        columns: ["사번", "의견"]
            .iter()
            .map(|s| Column { name: s.to_string(), kind: DataType::Text, required: true, aliases: vec![] })
            .collect(),
        keys: vec!["사번".into()],
    };
    let m = merge(&[("원본".into(), doc)], &schema);
    let sheets = merged_sheets(&m, &schema);
    assert_eq!(sheets[0].1.len(), 3);
    assert_eq!(sheets[1].1.len(), 3);
    assert!(sources(&m).1.iter().flatten().any(|s| s == "내용"));
    assert!(markdown("보고서", &report(&m, &schema)).contains("확인할 것 2건"));
}

#[test]
fn evidence_preserves_inputs_named_like_generated_reports() {
    let d = tempfile::tempdir().unwrap();
    let files = [d.path().join("목록.csv"), d.path().join("확인.CSV")];
    std::fs::write(&files[0], b"original list").unwrap();
    std::fs::write(&files[1], b"original review").unwrap();
    let out = d.path().join("bundle.zip");
    let m = evidence_checked(&files, &out, &["목록".into()]).unwrap();
    let parts = unpack(&read(&out).unwrap()).unwrap().unwrap();
    assert_eq!(parts.len(), 4);
    assert!(parts.contains_key("목록.csv") && parts.contains_key("확인.csv"));
    assert_eq!(m.entries.len(), 2);
    for (entry, file) in m.entries.iter().zip(files) {
        assert_ne!(entry.name.to_lowercase(), file.file_name().unwrap().to_str().unwrap().to_lowercase());
        assert_eq!(parts[&entry.name], std::fs::read(file).unwrap());
    }
}
