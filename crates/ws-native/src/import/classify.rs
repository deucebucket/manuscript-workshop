//! What a drop of files means: pure logic, no I/O beyond asking whether a path is a folder.
use std::path::{Path, PathBuf};

/// Image file extensions the importer reads (lower case).
pub const IMAGE_EXTS: [&str; 5] = ["jpg", "jpeg", "png", "tif", "tiff"];
/// Extensions of transcription files that can only be texts (CSV and TSV may also be catalogues).
pub const TEXT_EXTS: [&str; 6] = ["txt", "xml", "hocr", "html", "htm", "ivtff"];

/// What goes into the Add window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddInput {
    /// A folder, zip, PDF, IIIF JSON file, catalogue or URL, as text.
    Path(String),
    /// A link that came from remote data (a collection entry or a search hit): always an
    /// absolute http(s) URL, never read as a local path. Make it with [`AddInput::remote`].
    RemoteUrl(ws_import::RemoteUrl),
    /// Several loose images: copied into one staging folder and previewed as a folder.
    Images(Vec<PathBuf>),
}

impl AddInput {
    /// A link taken from remote data, or why it is refused (a local path, `file:`, `data:`, a
    /// relative reference, any other scheme).
    pub fn remote(url: &str) -> Result<AddInput, String> {
        ws_import::RemoteUrl::parse(url)
            .map(AddInput::RemoteUrl)
            .ok_or_else(|| format!("refused: {url:?} is not an absolute http(s) address"))
    }
}

/// The meaning of one drop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DropPlan {
    /// Open the Add window with this.
    pub add: Option<AddInput>,
    /// Offer "Add as text to this manuscript" for this file.
    pub text: Option<PathBuf>,
    /// Why nothing can be done, or a remark about what was ignored.
    pub note: Option<String>,
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn is_image(p: &Path) -> bool {
    IMAGE_EXTS.contains(&ext(p).as_str())
}

pub fn is_text_file(p: &Path) -> bool {
    TEXT_EXTS.contains(&ext(p).as_str())
}

/// Decide what to do with dropped `paths`. `manuscript_open` says whether a manuscript is open
/// (a transcription file can then be added to it). `is_dir` tells folders from files.
pub fn classify(paths: &[PathBuf], manuscript_open: bool, is_dir: impl Fn(&Path) -> bool) -> DropPlan {
    let mut plan = DropPlan::default();
    match paths {
        [] => plan.note = Some("nothing was dropped".into()),
        [one] => {
            let e = ext(one);
            let path_input = || Some(AddInput::Path(one.to_string_lossy().into_owned()));
            if is_dir(one) || matches!(e.as_str(), "zip" | "pdf" | "json" | "jsonld") {
                plan.add = path_input();
            } else if is_image(one) {
                plan.add = Some(AddInput::Images(vec![one.clone()]));
            } else if matches!(e.as_str(), "csv" | "tsv" | "tab") {
                plan.add = path_input();
                if manuscript_open {
                    plan.text = Some(one.clone());
                }
            } else if is_text_file(one) {
                if manuscript_open {
                    plan.text = Some(one.clone());
                } else {
                    plan.note = Some("Open a manuscript first to add this file as its text.".into());
                }
            } else {
                // Unknown type: the importer looks at the content (a PDF or manifest without an extension).
                plan.add = path_input();
            }
        }
        many => {
            let images: Vec<PathBuf> = many.iter().filter(|p| !is_dir(p) && is_image(p)).cloned().collect();
            if images.is_empty() {
                plan.note = Some("Drop one folder, zip, PDF or catalogue, or several images.".into());
            } else {
                if images.len() < many.len() {
                    plan.note = Some(format!("{} dropped item(s) that are not images were ignored.", many.len() - images.len()));
                }
                plan.add = Some(AddInput::Images(images));
            }
        }
    }
    plan
}

/// A short phrase for the drop overlay, from the paths being dragged (when the system tells).
pub fn hover_hint(paths: &[PathBuf], manuscript_open: bool, is_dir: impl Fn(&Path) -> bool) -> String {
    let plan = classify(paths, manuscript_open, is_dir);
    match (&plan.add, &plan.text) {
        (Some(AddInput::Images(v)), _) => format!("Drop to add {} image(s) as a manuscript", v.len()),
        (Some(_), Some(_)) => "Drop to add (catalogue or text)".into(),
        (Some(_), None) => "Drop to add as a manuscript".into(),
        (None, Some(_)) => "Drop to add as text to this manuscript".into(),
        (None, None) => plan.note.unwrap_or_else(|| "Drop files to add them".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }
    fn dir_if(name: &'static str) -> impl Fn(&Path) -> bool {
        move |x: &Path| x.file_name().is_some_and(|n| n == name)
    }

    #[test]
    fn folder_zip_pdf_open_add_window() {
        for f in ["scans", "book.zip", "book.PDF", "m.json"] {
            let plan = classify(&[p(&format!("/x/{f}"))], false, dir_if("scans"));
            assert!(matches!(plan.add, Some(AddInput::Path(_))), "{f}");
            assert!(plan.text.is_none());
        }
    }

    #[test]
    fn single_and_several_images_are_staged() {
        let one = classify(&[p("/x/a.JPG")], false, |_| false);
        assert_eq!(one.add, Some(AddInput::Images(vec![p("/x/a.JPG")])));
        let many = classify(&[p("/x/a.png"), p("/y/b.tif"), p("/y/notes.txt")], false, |_| false);
        assert_eq!(many.add, Some(AddInput::Images(vec![p("/x/a.png"), p("/y/b.tif")])));
        assert!(many.note.unwrap().contains("ignored"));
    }

    #[test]
    fn csv_is_a_catalogue_and_a_text_when_a_manuscript_is_open() {
        let closed = classify(&[p("/x/c.csv")], false, |_| false);
        assert!(closed.add.is_some() && closed.text.is_none());
        let open = classify(&[p("/x/c.tsv")], true, |_| false);
        assert!(open.add.is_some());
        assert_eq!(open.text, Some(p("/x/c.tsv")));
    }

    #[test]
    fn transcriptions_need_an_open_manuscript() {
        for f in ["t.txt", "t.xml", "t.hocr", "t.html", "t.ivtff"] {
            let open = classify(&[p(&format!("/x/{f}"))], true, |_| false);
            assert_eq!(open.text, Some(p(&format!("/x/{f}"))), "{f}");
            assert!(open.add.is_none());
            let closed = classify(&[p(&format!("/x/{f}"))], false, |_| false);
            assert!(closed.add.is_none() && closed.text.is_none() && closed.note.is_some(), "{f}");
        }
    }

    #[test]
    fn unknown_or_mixed_input() {
        let unknown = classify(&[p("/x/blob")], false, |_| false);
        assert!(matches!(unknown.add, Some(AddInput::Path(_))));
        let mixed = classify(&[p("/x/a.zip"), p("/x/b.pdf")], false, |_| false);
        assert!(mixed.add.is_none() && mixed.note.is_some());
        assert!(classify(&[], true, |_| false).note.is_some());
    }

    #[test]
    fn picked_entries_become_remote_urls_and_local_paths_are_refused() {
        assert_eq!(AddInput::remote("HTTPS://Example.org/m/manifest"), Ok(AddInput::RemoteUrl(ws_import::RemoteUrl::parse("https://example.org/m/manifest").unwrap())));
        for bad in ["file:///etc/passwd", "/home/user/.ssh", " /etc/passwd", "\thttp://x", "http:/x", "http://x\n/etc/passwd", "http://x/\r\n", "//x/y", "../x", "x.json", "data:text/plain,x", "ftp://example.org/m", ""] {
            assert!(AddInput::remote(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hints_name_the_action() {
        assert!(hover_hint(&[p("/x/a.jpg"), p("/x/b.jpg")], false, |_| false).contains("2 image"));
        assert!(hover_hint(&[p("/x/t.txt")], true, |_| false).contains("as text"));
    }
}
