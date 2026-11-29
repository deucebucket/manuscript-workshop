mod common;
use common::*;
use ws_texts::{align, parse, preview, to_layers, AlignMethod, Format};

#[test]
fn aligns_by_label_stripping_prefixes() {
    let parsed = parse(&fixture("tei.xml"), Format::Tei).unwrap(); // ids 1r, 1v
    let a = align(&parsed, &two_pages("Fol. 001r", "f1v", "a.png", "b.png"));
    assert_eq!(a.method, AlignMethod::Label);
    assert_eq!(a.matches, [(0, "p1".to_string()), (1, "p2".to_string())]);
    assert!(a.unmatched_parsed.is_empty() && a.unmatched_pages.is_empty());
    // case-insensitive; ivtff ids are "f1r"/"f1v"
    let iv = parse(&fixture("ivtff.txt"), Format::Ivtff).unwrap();
    assert_eq!(align(&iv, &two_pages("1R", "1V", "a.png", "b.png")).method, AlignMethod::Label);
}

#[test]
fn partial_label_match_reports_the_rest() {
    let parsed = parse(&fixture("tei.xml"), Format::Tei).unwrap();
    let a = align(&parsed, &two_pages("f1r", "f2r", "a.png", "b.png"));
    assert_eq!(a.matches, [(0, "p1".to_string())]);
    assert_eq!(a.unmatched_parsed, [1]);
    assert_eq!(a.unmatched_pages, ["p2"]);
}

#[test]
fn aligns_by_image_file_name() {
    let parsed = parse(&fixture("pagexml.xml"), Format::PageXml).unwrap(); // page_a.png, page_b.png; no ids
    // reversed order in the manuscript: only the file name can pair them correctly
    let pages = vec![page("p1", "cover", 0, "images/PAGE_B.jpg"), page("p2", "back", 1, "images/page_a.jpg")];
    let a = align(&parsed, &pages);
    assert_eq!(a.method, AlignMethod::ImageName);
    assert_eq!(a.matches, [(0, "p2".to_string()), (1, "p1".to_string())]);
}

#[test]
fn aligns_by_order_when_counts_are_equal() {
    let parsed = parse(&fixture("plain.txt"), Format::PlainText).unwrap();
    let a = align(&parsed, &two_pages("x", "y", "a.png", "b.png"));
    assert_eq!(a.method, AlignMethod::Order);
    assert_eq!(a.matches.len(), 2);
    // different counts and nothing else to go on: no match
    let three = vec![page("p1", "x", 0, "a"), page("p2", "y", 1, "b"), page("p3", "z", 2, "c")];
    let a = align(&parsed, &three);
    assert_eq!(a.method, AlignMethod::None);
    assert_eq!(a.unmatched_parsed, [0, 1]);
    assert_eq!(a.unmatched_pages.len(), 3);
}

#[test]
fn boxes_are_normalized_to_the_format_frame() {
    let parsed = parse(&fixture("pagexml.xml"), Format::PageXml).unwrap();
    let pages = two_pages("a", "b", "page_a.png", "page_b.png");
    let a = align(&parsed, &pages);
    let layers = to_layers(&parsed, &a, &pages, "HTR");
    assert_eq!(layers.len(), 2);
    let (id, l) = &layers[0];
    assert_eq!((id.as_str(), l.label.as_str()), ("p1", "HTR"));
    let b = l.lines[0].r#box.unwrap();
    same(b, [0.1, 0.1, 0.8, 0.05]);
    assert!(l.validate().is_ok());
}

#[test]
fn unknown_frame_uses_the_manuscript_image_and_missing_boxes_stay_none() {
    // CSV with x,y,w,h and no frame: pixels of the manuscript page image (1000x2000)
    let parsed = parse(&fixture("table.csv"), Format::Csv).unwrap();
    let pages = two_pages("1r", "1v", "a.png", "b.png");
    let layers = to_layers(&parsed, &align(&parsed, &pages), &pages, "T");
    let b = layers[0].1.lines[0].r#box.unwrap();
    same(b, [0.1, 0.1, 0.8, 0.05]);
    // plain text has no boxes
    let plain = parse(&fixture("plain.txt"), Format::PlainText).unwrap();
    let l = to_layers(&plain, &align(&plain, &pages), &pages, "T");
    assert!(l[0].1.lines.iter().all(|x| x.r#box.is_none()));
}

#[test]
fn boxes_outside_the_page_are_clamped_and_degenerate_ones_dropped() {
    let csv = "page,line,text,x0,y0,x1,y1\n1r,1,over,-50,1900,1200,2500\n1r,2,flat,10,10,10,50\n";
    let parsed = parse(csv.as_bytes(), Format::Csv).unwrap();
    let pages = two_pages("1r", "1v", "a.png", "b.png");
    let layers = to_layers(&parsed, &align(&parsed, &pages), &pages, "T");
    let l = &layers[0].1;
    let b = l.lines[0].r#box.unwrap();
    same(b, [0.0, 0.95, 1.0, 0.05]);
    assert!(l.lines[1].r#box.is_none());
    assert!(l.validate().is_ok());
}

#[test]
fn fractional_boxes_are_taken_as_they_are() {
    let csv = "page,text,x,y,w,h\n1r,half,0.25,0.5,0.5,0.25\n";
    let parsed = parse(csv.as_bytes(), Format::Csv).unwrap();
    assert!(parsed.pages[0].normalized);
    let pages = two_pages("1r", "1v", "a.png", "b.png");
    let b = to_layers(&parsed, &align(&parsed, &pages), &pages, "T")[0].1.lines[0].r#box.unwrap();
    same(b, [0.25, 0.5, 0.5, 0.25]);
}

#[test]
fn preview_summarizes_format_pages_samples_and_alignment() {
    let pages = two_pages("f1r", "f1v", "a.png", "b.png");
    let p = preview(&fixture("ivtff.txt"), Some("x.txt"), &pages).unwrap();
    assert_eq!((p.pages, p.lines), (2, 3));
    assert_eq!(p.format, Format::Ivtff);
    assert_eq!(p.alignment.method, AlignMethod::Label);
    assert_eq!(p.sample[0].matched_to.as_deref(), Some("p1"));
    assert_eq!(p.sample[0].sample[0], "1: line.one");
    assert!(p.warnings.is_empty());
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["format"], "ivtff");
    assert_eq!(json["alignment"]["method"], "label");
    // many lines: the sample is capped at 5 per page
    let many: String = (1..=20).map(|i| format!("row {i}\n")).collect();
    let p = preview(many.as_bytes(), None, &pages[..1]).unwrap();
    assert_eq!((p.lines, p.sample[0].sample.len()), (20, 5));
}
