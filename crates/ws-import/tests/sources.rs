//! Detection and previews of local sources: folder, zip, PDF.
mod common;
use common::*;
use image::ImageFormat;
use lopdf::{dictionary, Document, Object, Stream};
use std::io::Write;
use std::path::Path;
use ws_import::{detect, preview, PageSource, PdfRenderer, SourceKind};

fn folder_with(names: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (i, n) in names.iter().enumerate() {
        if ImageFormat::from_path(n).is_err() {
            std::fs::write(dir.path().join(n), "notes").unwrap();
        } else {
            write_image(&dir.path().join(n), 30 + i as u32, 40, i as u8);
        }
    }
    dir
}

fn make_zip(path: &Path, names: &[&str]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (i, n) in names.iter().enumerate() {
        z.start_file(*n, opts).unwrap();
        let fmt = if n.ends_with("png") { ImageFormat::Png } else { ImageFormat::Jpeg };
        z.write_all(&image_bytes(20 + i as u32, 25, i as u8, fmt)).unwrap();
    }
    z.finish().unwrap();
}

fn make_pdf(path: &Path) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    let rgb: Vec<u8> = (0..12 * 8 * 3).map(|i| (i % 251) as u8).collect();
    for n in 0..4 {
        let mut resources = dictionary! {};
        let image = match n {
            0 | 1 => Some(Stream::new(
                dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => 40, "Height" => 50,
                    "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode"},
                jpeg(n as u8),
            )),
            2 => {
                let mut s = Stream::new(
                    dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => 12, "Height" => 8,
                        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8},
                    rgb.clone(),
                );
                s.compress().unwrap();
                Some(s)
            }
            _ => None,
        };
        if let Some(img) = image {
            let id = doc.add_object(img);
            resources = dictionary! {"XObject" => dictionary! {"Im0" => id}};
        }
        let content = doc.add_object(Stream::new(dictionary! {}, b"q 100 0 0 100 0 0 cm /Im0 Do Q".to_vec()));
        let page = doc.add_object(dictionary! {"Type" => "Page", "Parent" => pages_id, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()], "Resources" => resources});
        kids.push(page.into());
    }
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => kids, "Count" => 4}));
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

#[test]
fn detects_every_kind() {
    let dir = folder_with(&["a.jpg"]);
    let p = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
    make_zip(&dir.path().join("pages.zip"), &["a.jpg"]);
    make_pdf(&dir.path().join("scan.pdf"));
    std::fs::write(dir.path().join("list.csv"), "title,url\nx,y\n").unwrap();
    std::fs::write(dir.path().join("list.tsv"), "title\turl\n").unwrap();
    std::fs::write(dir.path().join("m2.json"), fixture("manifest_v2.json")).unwrap();
    std::fs::write(dir.path().join("m3"), fixture("manifest_v3.json")).unwrap(); // no extension
    std::fs::write(dir.path().join("c2.json"), fixture("collection_v2.json")).unwrap();
    std::fs::write(dir.path().join("c3.json"), fixture("collection_v3.json")).unwrap();
    std::fs::write(dir.path().join("other.json"), r#"{"hello": 1}"#).unwrap();

    assert_eq!(detect(&dir.path().to_string_lossy()).unwrap(), SourceKind::Folder);
    assert_eq!(detect(&p("pages.zip")).unwrap(), SourceKind::Zip);
    assert_eq!(detect(&p("scan.pdf")).unwrap(), SourceKind::Pdf);
    assert_eq!(detect(&p("list.csv")).unwrap(), SourceKind::Catalogue);
    assert_eq!(detect(&p("list.tsv")).unwrap(), SourceKind::Catalogue);
    assert_eq!(detect(&p("m2.json")).unwrap(), SourceKind::IiifManifest);
    assert_eq!(detect(&p("m3")).unwrap(), SourceKind::IiifManifest);
    assert_eq!(detect(&p("c2.json")).unwrap(), SourceKind::IiifCollection);
    assert_eq!(detect(&p("c3.json")).unwrap(), SourceKind::IiifCollection);
    assert!(detect(&p("other.json")).is_err());
    assert_eq!(detect(&p("a.jpg")).unwrap(), SourceKind::Folder, "one image file is a one-page manuscript");
    assert!(detect(&p("missing")).is_err());
    assert!(detect("  ").is_err());

    assert_eq!(detect("https://example.org/iiif/ms1/manifest").unwrap(), SourceKind::IiifManifest);
    assert_eq!(detect("https://example.org/data/manifest.json").unwrap(), SourceKind::IiifManifest);
    assert_eq!(detect("https://example.org/viewer?manifest=https://x/m.json").unwrap(), SourceKind::IiifManifest);
    assert_eq!(detect("https://example.org/iiif/collection/top.json").unwrap(), SourceKind::IiifCollection);
    assert_eq!(detect("https://example.org/record/12345").unwrap(), SourceKind::WebPage);
}

#[test]
fn folder_pages_are_in_natural_order_with_stem_labels() {
    let dir = folder_with(&["p10.jpg", "P2.png", "p1.jpeg", "notes.txt", ".hidden.jpg", "p3.tif.bak"]);
    let plan = preview(&dir.path().to_string_lossy(), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::Folder);
    let labels: Vec<&str> = plan.pages.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["p1", "P2", "p10"]);
    assert!(plan.pages.iter().all(|p| p.sha256.is_some() && p.width.is_some()));
    assert!(matches!(plan.pages[0].source, PageSource::File(_)));
    let folder_name = dir.path().file_name().unwrap().to_string_lossy().replace('_', " ");
    assert_eq!(plan.metadata.title.as_deref(), Some(folder_name.as_str()));
}

#[test]
fn tiff_pages_are_listed_and_stored_as_png() {
    let dir = tempfile::tempdir().unwrap();
    let img = image::RgbImage::from_fn(16, 12, |x, y| image::Rgb([x as u8 * 9, y as u8 * 9, 7]));
    img.save_with_format(dir.path().join("f1.tif"), ImageFormat::Tiff).unwrap();
    let plan = preview(&dir.path().to_string_lossy(), &preview_ctx()).unwrap();
    assert_eq!((plan.pages[0].width, plan.pages[0].height), (Some(16), Some(12)));
    let env = env();
    let id = ws_import::start(plan, Default::default(), &env.ctx).unwrap();
    let st = done(id);
    let pages = env.store.list_pages(&st.slug).unwrap();
    assert!(pages[0].image.rel_path.ends_with(".png"));
}

#[test]
fn zip_pages_sorted_and_labelled() {
    let dir = tempfile::tempdir().unwrap();
    let zip_path = dir.path().join("my_codex.zip");
    make_zip(&zip_path, &["scans/p10.jpg", "scans/p2.png", "scans/p1.jpg", "__MACOSX/scans/._p1.jpg", "readme.txt"]);
    let plan = preview(&zip_path.to_string_lossy(), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::Zip);
    let labels: Vec<&str> = plan.pages.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["p1", "p2", "p10"]);
    assert_eq!(plan.metadata.title.as_deref(), Some("my codex"));
    assert!(plan.pages.iter().all(|p| p.sha256.is_some()));
}

#[test]
fn generated_pdf_extracts_embedded_images_and_warns_about_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("scan.pdf");
    make_pdf(&pdf);
    let plan = preview(&pdf.to_string_lossy(), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::Pdf);
    assert_eq!(plan.pages.len(), 3, "{:?}", plan.warnings);
    assert_eq!((plan.pages[0].width, plan.pages[0].height), (Some(40), Some(50)));
    assert_eq!((plan.pages[2].width, plan.pages[2].height), (Some(12), Some(8)));
    assert_eq!(plan.warnings.len(), 1, "{:?}", plan.warnings);
    assert!(plan.warnings[0].starts_with("page 4:"), "{:?}", plan.warnings);

    // The JPEG stream is stored byte for byte; the Flate page becomes a PNG.
    let env = env();
    let id = ws_import::start(plan, Default::default(), &env.ctx).unwrap();
    let st = done(id);
    let pages = env.store.list_pages(&st.slug).unwrap();
    assert_eq!(pages.len(), 3);
    let first = std::fs::read(env.library.join(&pages[0].image.rel_path)).unwrap();
    assert_eq!(first, jpeg(0));
    assert!(pages[2].image.rel_path.ends_with(".png"));
}

#[cfg(unix)]
#[test]
fn pdf_pages_without_one_image_use_the_configured_renderer() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("scan.pdf");
    make_pdf(&pdf);
    let canned = dir.path().join("canned.png");
    write_image(&canned, 21, 22, 9);
    // `<argv...> <pdf> <page-number> <out.png>`: here $1=pdf, $2=page, $3=out.
    let script = format!("[ \"$2\" = 4 ] && cp '{}' \"$3\"", canned.display());
    let renderer = PdfRenderer {
        argv: vec!["sh".into(), "-c".into(), script, "render".into()],
        timeout: std::time::Duration::from_secs(10),
    };
    let mut ctx = preview_ctx();
    ctx.pdf_renderer = Some(renderer.clone());
    let plan = preview(&pdf.to_string_lossy(), &ctx).unwrap();
    assert_eq!(plan.pages.len(), 4);
    let mut env = env();
    env.ctx.pdf_renderer = Some(renderer);
    let st = done(ws_import::start(plan, Default::default(), &env.ctx).unwrap());
    let pages = env.store.list_pages(&st.slug).unwrap();
    assert_eq!((pages[3].image.width, pages[3].image.height), (21, 22));
}

#[test]
fn zip_with_hostile_names_imports_only_the_safe_entry_and_writes_nothing_outside() {
    let root = tempfile::tempdir().unwrap();
    let work = root.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let zip_path = work.join("hostile.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    for (i, n) in ["good/p1.png", "../evil.png", "/abs.png", "x/../../up.png", "C:/drive.png"].iter().enumerate() {
        z.start_file(*n, o).unwrap();
        z.write_all(&image_bytes(20, 20, i as u8, ImageFormat::Png)).unwrap();
    }
    z.add_symlink("link.png", "../../secret", o).unwrap();
    z.finish().unwrap();

    let env = env();
    let plan = preview(&zip_path.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!(plan.pages.len(), 1, "{:?}", plan.warnings);
    assert_eq!(plan.pages[0].label, "p1");
    assert!(plan.warnings.len() >= 3, "{:?}", plan.warnings);
    done(ws_import::start(plan, Default::default(), &env.ctx).unwrap());

    let mut found = Vec::new();
    fn walk(p: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(p).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if ["evil.png", "abs.png", "up.png", "drive.png", "link.png"].contains(&name.as_str()) {
                out.push(p.display().to_string());
            }
            if p.is_dir() {
                walk(&p, out);
            }
        }
    }
    walk(root.path(), &mut found);
    assert!(found.is_empty(), "{found:?}");
}

#[cfg(unix)]
mod render_safety {
    use super::*;

    fn renderer(script: String) -> PdfRenderer {
        PdfRenderer { argv: vec!["sh".into(), "-c".into(), script, "render".into()], timeout: std::time::Duration::from_secs(10) }
    }

    fn pdf_plan(dir: &Path, r: &PdfRenderer) -> (ws_import::ImportPlan, common::Env) {
        let pdf = dir.join("scan.pdf");
        make_pdf(&pdf);
        let mut ctx = preview_ctx();
        ctx.pdf_renderer = Some(r.clone());
        let plan = preview(&pdf.to_string_lossy(), &ctx).unwrap();
        let mut env = env();
        env.ctx.pdf_renderer = Some(r.clone());
        (plan, env)
    }

    #[test]
    fn the_render_directory_is_fresh_private_random_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let canned = dir.path().join("c.png");
        write_image(&canned, 9, 9, 1);
        let log = dir.path().join("log");
        // Record the output directory's name and mode, then render page 4.
        let script = format!(
            "d=$(dirname \"$3\"); echo \"$d $(stat -c %a \"$d\")\" >> '{}'; [ \"$2\" = 4 ] && cp '{}' \"$3\"",
            log.display(),
            canned.display()
        );
        let (plan, env) = pdf_plan(dir.path(), &renderer(script));
        done(ws_import::start(plan, Default::default(), &env.ctx).unwrap());
        let text = std::fs::read_to_string(&log).unwrap();
        let (d, mode) = text.lines().next().unwrap().rsplit_once(' ').unwrap();
        assert_eq!(mode, "700", "{text}");
        let name = Path::new(d).file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("ws-import-render-") && !name.contains(&std::process::id().to_string()), "{name}");
        assert!(!Path::new(d).exists(), "the directory is removed afterwards");
    }

    #[test]
    fn a_symlink_planted_as_the_output_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("secret.png");
        write_image(&secret, 9, 9, 5);
        let script = format!("[ \"$2\" = 4 ] && ln -s '{}' \"$3\"", secret.display());
        let (plan, env) = pdf_plan(dir.path(), &renderer(script));
        let st = done(ws_import::start(plan, Default::default(), &env.ctx).unwrap());
        assert_eq!(st.failed_pages.len(), 1, "{st:?}");
        assert!(st.failed_pages[0].1.contains("no usable image"), "{:?}", st.failed_pages);
        assert_eq!(env.store.list_pages(&st.slug).unwrap().len(), 3);
    }

    #[test]
    fn output_that_is_not_a_regular_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, env) = pdf_plan(dir.path(), &renderer("[ \"$2\" = 4 ] && mkdir \"$3\"".to_string()));
        let st = done(ws_import::start(plan, Default::default(), &env.ctx).unwrap());
        assert_eq!(st.failed_pages.len(), 1);
    }
}
