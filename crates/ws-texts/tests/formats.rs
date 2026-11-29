mod common;
use common::*;
use ws_texts::{detect, parse, Format, TextError, MAX_INPUT_BYTES};

fn texts(f: Format, name: &str) -> Vec<Vec<String>> {
    let p = parse(&fixture(name), f).unwrap();
    p.pages.iter().map(|p| p.lines.iter().map(|l| l.text.clone()).collect()).collect()
}

fn two() -> Vec<Vec<String>> {
    vec![vec!["line one".into(), "line two".into()], vec!["line three".into()]]
}

fn four() -> Vec<Vec<String>> {
    vec![vec!["line one".into(), "line two".into()], vec!["line three".into(), "line four".into()]]
}

#[test]
fn detects_each_format_by_content() {
    let cases = [
        ("plain.txt", Format::PlainText),
        ("tei.xml", Format::Tei),
        ("pagexml.xml", Format::PageXml),
        ("alto.xml", Format::Alto),
        ("ivtff.txt", Format::Ivtff),
        ("ivtff_old.txt", Format::Ivtff),
        ("table.csv", Format::Csv),
        ("table.tsv", Format::Tsv),
        ("hocr.html", Format::Hocr),
    ];
    for (name, want) in cases {
        assert_eq!(detect(&fixture(name), Some(name)), want, "{name}");
        assert_eq!(detect(&fixture(name), None), want, "{name} without a name");
    }
}

#[test]
fn a_misleading_extension_does_not_win() {
    assert_eq!(detect(&fixture("tei.xml"), Some("notes.txt")), Format::Tei);
    assert_eq!(detect(&fixture("pagexml.xml"), Some("data.csv")), Format::PageXml);
    assert_eq!(detect(&fixture("alto.xml"), Some("page.html")), Format::Alto);
    assert_eq!(detect(&fixture("ivtff.txt"), Some("x.xml")), Format::Ivtff);
    assert_eq!(detect(&fixture("table.csv"), Some("x.tsv")), Format::Csv);
    assert_eq!(detect(&fixture("plain.txt"), Some("x.xml")), Format::PlainText);
    assert_eq!(detect(&fixture("plain.txt"), Some("x.csv")), Format::PlainText);
}

#[test]
fn extension_breaks_a_tie_for_headerless_tables() {
    assert_eq!(detect(b"a,b\n1,2\n3,4\n", Some("t.csv")), Format::Csv);
    assert_eq!(detect(b"a,b\n1,2\n3,4\n", Some("t.txt")), Format::PlainText);
}

#[test]
fn plain_text_pages_by_form_feed_and_by_marker() {
    assert_eq!(texts(Format::PlainText, "plain.txt"), four());
    let p = parse(&fixture("plain_markers.txt"), Format::PlainText).unwrap();
    assert_eq!(p.pages.iter().map(|p| p.id.clone()).collect::<Vec<_>>(), [Some("1r".to_string()), Some("1v".to_string())]);
    assert_eq!(p.pages[0].lines.len(), 2);
    assert_eq!(p.pages[0].lines[1].n, "2");
}

#[test]
fn tei_pages_lines_choice_notes_and_zones() {
    let p = parse(&fixture("tei.xml"), Format::Tei).unwrap();
    // `<choice>` keeps its first reading (the `sic`); the `<note>` is skipped
    assert_eq!(texts(Format::Tei, "tei.xml"), vec![vec!["line one", "line twoo"], vec!["line three", "line four"]]);
    assert_eq!(p.pages[0].id.as_deref(), Some("1r"));
    assert_eq!(p.pages[0].size, Some((1000, 2000)));
    assert_eq!(p.pages[0].image.as_deref(), Some("leaf_a.png"));
    assert_eq!(p.pages[0].lines[0].bbox, Some([100.0, 200.0, 900.0, 300.0]));
    assert_eq!(p.pages[0].lines[1].n, "2");
    assert_eq!(p.pages[1].lines[0].bbox, None);
}

#[test]
fn page_xml_uses_line_level_text_and_polygon_boxes() {
    let p = parse(&fixture("pagexml.xml"), Format::PageXml).unwrap();
    assert_eq!(texts(Format::PageXml, "pagexml.xml"), two());
    assert_eq!(p.pages[0].size, Some((1000, 2000)));
    assert_eq!(p.pages[0].image.as_deref(), Some("page_a.png"));
    assert_eq!(p.pages[0].lines[1].bbox, Some([100.0, 400.0, 900.0, 500.0]));
}

#[test]
fn alto_joins_words_and_reads_the_frame() {
    let p = parse(&fixture("alto.xml"), Format::Alto).unwrap();
    assert_eq!(texts(Format::Alto, "alto.xml"), two());
    assert_eq!(p.pages[1].id.as_deref(), Some("P2"));
    assert_eq!(p.pages[0].size, Some((1000, 2000)));
    assert_eq!(p.pages[0].lines[0].bbox, Some([100.0, 200.0, 900.0, 300.0]));
    assert!(p.warnings.is_empty());
    let mm = String::from_utf8(fixture("alto.xml")).unwrap().replace("pixel", "mm10");
    assert!(parse(mm.as_bytes(), Format::Alto).unwrap().warnings[0].contains("mm10"));
}

#[test]
fn ivtff_locators_comments_and_codes() {
    let p = parse(&fixture("ivtff.txt"), Format::Ivtff).unwrap();
    assert_eq!(p.pages.iter().map(|p| p.id.clone().unwrap()).collect::<Vec<_>>(), ["f1r", "f1v"]);
    // `{...}` comments and `<...>` inline markup are removed; `.` and `!` stay.
    assert_eq!(texts(Format::Ivtff, "ivtff.txt"), vec![vec!["line.one", "line.two !"], vec!["line.three"]]);
    assert_eq!(p.pages[0].lines[1].n, "2");
}

#[test]
fn ivtff_old_form_keeps_one_transcriber() {
    let p = parse(&fixture("ivtff_old.txt"), Format::Ivtff).unwrap();
    assert_eq!(p.pages.len(), 1);
    assert_eq!(p.pages[0].lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["line.one", "line.two"]);
    assert!(p.warnings.iter().any(|w| w.contains("transcribers")));
}

#[test]
fn csv_and_tsv_columns_and_boxes() {
    let c = parse(&fixture("table.csv"), Format::Csv).unwrap();
    assert_eq!(texts(Format::Csv, "table.csv"), vec![vec!["line one", "line two, with comma"], vec!["line three"]]);
    assert_eq!(c.pages[0].id.as_deref(), Some("1r"));
    assert_eq!(c.pages[0].lines[0].bbox, Some([100.0, 200.0, 900.0, 300.0])); // x,y,w,h
    let t = parse(&fixture("table.tsv"), Format::Tsv).unwrap();
    assert_eq!(t.pages[0].lines[1].bbox, Some([100.0, 400.0, 900.0, 500.0])); // x0,y0,x1,y1
    assert_eq!(texts(Format::Tsv, "table.tsv"), two());
}

#[test]
fn hocr_lines_words_and_frame() {
    let p = parse(&fixture("hocr.html"), Format::Hocr).unwrap();
    assert_eq!(texts(Format::Hocr, "hocr.html"), two());
    assert_eq!(p.pages[0].size, Some((1000, 2000)));
    assert_eq!(p.pages[0].image.as_deref(), Some("page_a.png"));
    assert_eq!(p.pages[0].lines[0].bbox, Some([100.0, 200.0, 900.0, 300.0]));
}

#[test]
fn dtd_and_entity_definitions_are_refused() {
    let xxe = br#"<?xml version="1.0"?>
<!DOCTYPE TEI [<!ENTITY x SYSTEM "file:///etc/hostname">]>
<TEI xmlns="http://www.tei-c.org/ns/1.0"><text><body><lb n="1"/>&x;</body></text></TEI>"#;
    for f in [Format::Tei, Format::PageXml, Format::Alto] {
        assert!(matches!(parse(xxe, f), Err(TextError::Dtd)), "{f:?}");
    }
    let hocr = br#"<!DOCTYPE html [<!ENTITY x "boom">]><html><body><span class="ocr_line">&x;</span></body></html>"#;
    assert!(matches!(parse(hocr, Format::Hocr), Err(TextError::Dtd)));
    // An unknown entity reference is dropped, never expanded.
    let ok = br#"<TEI><text><body><lb n="1"/>a&unknown;b</body></text></TEI>"#;
    assert_eq!(parse(ok, Format::Tei).unwrap().pages[0].lines[0].text, "ab");
}

#[test]
fn oversized_input_is_refused() {
    let big = vec![b'a'; MAX_INPUT_BYTES + 1];
    for f in [Format::PlainText, Format::Tei, Format::Csv, Format::Ivtff] {
        assert!(matches!(parse(&big, f), Err(TextError::TooLarge { .. })), "{f:?}");
    }
}

#[test]
fn format_names_round_trip() {
    for f in [Format::PlainText, Format::Tei, Format::PageXml, Format::Alto, Format::Ivtff, Format::Csv, Format::Tsv, Format::Hocr] {
        assert_eq!(f.name().parse::<Format>().unwrap(), f);
    }
    assert!("nope".parse::<Format>().is_err());
}

#[test]
fn binary_input_is_refused_as_a_text() {
    for (bytes, word) in [(&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], "PNG"), (b"%PDF-1.4\n", "PDF"), (b"a\0b\n", "NUL")] {
        for f in [Format::PlainText, Format::Csv, Format::Tei] {
            let e = parse(bytes, f).unwrap_err();
            assert!(matches!(e, TextError::NotText(_)), "{e}");
            assert!(e.to_string().contains(word), "{e}");
        }
    }
}
