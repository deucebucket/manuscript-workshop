//! Aligning texts that carry no page ids (or ids that do not match): by order from a start page,
//! through a map, and the suggestion a preview makes.
mod common;
use common::*;
use ws_core::Page;
use ws_texts::{align, align_with, parse, parse_map, preview, preview_with, AlignMethod, AlignMode, AlignOptions, Format};

/// `n` leaves, each with a recto and a verso: f1r, f1v, f2r, ...
fn leaves(n: u32) -> Vec<Page> {
    (0..n * 2)
        .map(|i| {
            let label = format!("{}{}", i / 2 + 1, if i % 2 == 0 { "r" } else { "v" });
            page(&format!("f{label}"), &label, i, &format!("{label}.jpg"))
        })
        .collect()
}

/// A plain text of `n` pages, no markers except form feeds.
fn plain(n: usize) -> Vec<u8> {
    (1..=n).map(|i| format!("page {i} line one\npage {i} line two\n")).collect::<Vec<_>>().join("\x0c").into_bytes()
}

fn opts(align: &str, start: Option<&str>, map: Option<&str>) -> AlignOptions {
    AlignOptions::from_parts(Some(align), start, map).unwrap()
}

#[test]
fn plain_text_without_markers_matches_nothing_automatically() {
    let parsed = parse(&plain(12), Format::PlainText).unwrap();
    let a = align(&parsed, &leaves(60));
    assert_eq!(a.method, AlignMethod::None);
    assert!(a.matches.is_empty());
}

#[test]
fn by_order_from_a_start_page() {
    let parsed = parse(&plain(12), Format::PlainText).unwrap();
    let pages = leaves(60);
    let a = align_with(&parsed, &pages, &opts("order", Some("12r"), None));
    assert_eq!(a.method, AlignMethod::Order);
    assert_eq!(a.matches.len(), 12);
    assert_eq!(a.matches[0], (0, "f12r".to_string()));
    assert_eq!(a.matches[11], (11, "f17v".to_string()));
    assert_eq!(a.how, "by order, starting at 12r");
    assert!(a.warnings.is_empty());
    assert_eq!(a.unmatched_pages.len(), 120 - 12);

    // The start can be a page id, `#n`, or a label read loosely.
    for start in ["f12r", "#23", "Fol. 12R", "23"] {
        let a = align_with(&parsed, &pages, &opts("order", Some(start), None));
        assert_eq!(a.matches[0].1, "f12r", "{start}");
    }
    // No start: the first page.
    assert_eq!(align_with(&parsed, &pages, &opts("order", None, None)).matches[0].1, "f1r");
}

#[test]
fn order_runs_out_of_pages_and_says_so() {
    let parsed = parse(&plain(12), Format::PlainText).unwrap();
    let a = align_with(&parsed, &leaves(6), &opts("order", Some("5v"), None));
    assert_eq!(a.matches.len(), 3);
    assert_eq!(a.unmatched_parsed.len(), 9);
    assert!(a.warnings.iter().any(|w| w.contains("only 3 manuscript page")), "{:?}", a.warnings);
    let bad = align_with(&parsed, &leaves(6), &opts("order", Some("nowhere"), None));
    assert!(bad.warnings.iter().any(|w| w.contains("not a page")), "{:?}", bad.warnings);
    assert_eq!(bad.matches[0].1, "f1r", "falls back to the first page, and said so");
}

#[test]
fn an_explicit_map_by_text_page_id_or_number() {
    let text = b"--- page A ---\nalpha\n--- page B ---\nbeta\n--- page C ---\ngamma\n".to_vec();
    let parsed = parse(&text, Format::PlainText).unwrap();
    let pages = leaves(5);
    let map = "A,3r\nB=#10\n# comment\n#3,f1v"; // C by its position
    let a = align_with(&parsed, &pages, &opts("map", None, Some(map)));
    assert_eq!(a.matches, [(0, "f3r".to_string()), (1, "f5v".to_string()), (2, "f1v".to_string())]);
    assert_eq!(a.how, "by the given map (3 pair(s))");
    // A map alone implies the mode.
    let implied = AlignOptions::from_parts(None, None, Some("A,3r")).unwrap();
    assert_eq!(implied.mode(), AlignMode::Map);
    assert_eq!(align_with(&parsed, &pages, &implied).matches, [(0, "f3r".to_string())]);
    // Bad entries are reported and skipped, never guessed.
    let a = align_with(&parsed, &pages, &opts("map", None, Some("A,3r;Z,1r;B,zzz;C,3r")));
    assert_eq!(a.matches.len(), 1);
    assert_eq!(a.warnings.len(), 3, "{:?}", a.warnings);
    assert!(a.warnings[0].contains("text page") || a.warnings.iter().any(|w| w.contains("text page")));
}

#[test]
fn map_text_formats() {
    let m = parse_map("parsed,page\n1,f1r\n2,f1v\n").unwrap();
    assert_eq!(m.len(), 2, "header row skipped");
    assert_eq!(parse_map("1=a;2=b").unwrap().len(), 2);
    assert_eq!(parse_map("\"x\"\t\"y\"").unwrap()["x"], "y");
    assert!(parse_map("1,a\n1,b").is_err(), "a text page named twice");
    assert!(parse_map("just one").is_err());
    let json = AlignOptions::from_parts(None, None, Some(r#"{"1": "f1r", "2": 7}"#)).unwrap();
    assert_eq!(json.map["2"], "7");
}

#[test]
fn options_deserialize_flat_from_a_request_body() {
    let o: AlignOptions = serde_json::from_str(r#"{"align": "order", "start": "5r", "map": {"1": "f1r"}}"#).unwrap();
    assert_eq!((o.align, o.start.as_deref(), o.map.len()), (AlignMode::Order, Some("5r"), 1));
    let o: AlignOptions = serde_json::from_str(r#"{"map": "1,f1r\n2,f1v"}"#).unwrap();
    assert_eq!(o.map.len(), 2);
    assert!(serde_json::from_str::<AlignOptions>("{}").unwrap().is_default());
    assert!(serde_json::from_str::<AlignOptions>(r#"{"align": "sideways"}"#).is_err());
}

#[test]
fn the_preview_suggests_order_from_the_start_the_numbering_supports() {
    // Text pages numbered 12..23 by their own ids (a TEI-like text with unusable ids would be the
    // same): the labels do not match, the numbers do.
    let text: String = (12..24).map(|n| format!("--- page {n} ---\nline of {n}\n")).collect();
    let pages = leaves(60);
    let p = preview(text.as_bytes(), Some("t.txt"), &pages).unwrap();
    // "12".."23" as labels do not equal "12r"..: nothing matches by label.
    assert!(p.alignment.matches.is_empty());
    let s = p.suggestion.expect("a suggestion");
    assert_eq!((s.align, s.start.as_str(), s.would_match), (AlignMode::Order, "f12r", 12));
    assert!(s.from_numbering);
    assert_eq!(s.message, "12 text page(s), 120 manuscript page(s): align by order starting at 12r?");
    // Taking the suggestion matches everything.
    let o = opts("order", Some(&s.start), None);
    let p = preview_with(text.as_bytes(), Some("t.txt"), &pages, &o).unwrap();
    assert_eq!(p.alignment.matches.len(), 12);
    assert!(p.suggestion.is_none(), "an explicit request is not second-guessed");
    assert!(p.warnings.iter().all(|w| !w.contains("match no")), "{:?}", p.warnings);

    // No ids at all: the suggestion is the first page, and says it is only a guess.
    let p = preview(&plain(12), None, &pages).unwrap();
    let s = p.suggestion.unwrap();
    assert_eq!((s.start.as_str(), s.from_numbering), ("f1r", false));
    // Everything already matched: nothing to suggest.
    let p = preview(&plain(1), None, &pages[..1]).unwrap();
    assert!(p.suggestion.is_none(), "one page, one manuscript page: aligned by order already");
}

#[test]
fn page_xml_alto_and_hocr_can_be_aligned_by_order_too() {
    let pages = leaves(10);
    for (f, name) in [(Format::PageXml, "pagexml.xml"), (Format::Alto, "alto.xml"), (Format::Hocr, "hocr.html")] {
        let parsed = parse(&fixture(name), f).unwrap();
        let a = align_with(&parsed, &pages, &opts("order", Some("3r"), None));
        assert_eq!(a.matches.len(), parsed.pages.len(), "{name}");
        assert_eq!(a.matches[0].1, "f3r", "{name}");
    }
}
