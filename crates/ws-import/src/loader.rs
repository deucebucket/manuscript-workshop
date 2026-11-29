//! Reading the bytes of a planned page from its source.
use crate::pdf;
use crate::verify::verify_image;
use crate::zipguard::{self, Limits};
use crate::plan::{PageSource, PdfRenderer};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use ws_library::mirror::MAX_IMAGE_BYTES;

/// Extensions read as page images.
pub const IMAGE_EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "tif", "tiff"];

/// The extension an original is stored under (TIFF is stored as PNG).
pub fn stored_ext(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Some("jpg"),
        "png" | "tif" | "tiff" => Some("png"),
        _ => None,
    }
}

pub fn is_tiff(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| matches!(e.to_ascii_lowercase().as_str(), "tif" | "tiff"))
}

/// Image dimensions from the header.
pub fn dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_dimensions()
        .map_err(|e| format!("not a decodable image: {e}"))
}

fn tiff_to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Tiff)
        .map_err(|e| format!("cannot decode the TIFF: {e}"))?
        .into_rgb8();
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Opens each archive or PDF once and keeps it for the following pages.
pub struct Loader {
    renderer: Option<PdfRenderer>,
    pdf: Option<(PathBuf, lopdf::Document)>,
    pdf_limits: pdf::PdfLimits,
    zip: Option<(PathBuf, zip::ZipArchive<std::fs::File>, u64)>,
}

impl Loader {
    pub fn new(renderer: Option<PdfRenderer>, pdf_limits: pdf::PdfLimits) -> Loader {
        Loader { renderer, pdf: None, pdf_limits, zip: None }
    }

    /// The image to store for `src` and its stored extension.
    pub fn load(&mut self, src: &PageSource) -> Result<(Vec<u8>, &'static str), String> {
        match src {
            PageSource::File(path) => {
                let name = path.to_string_lossy();
                let ext = stored_ext(&name).ok_or_else(|| format!("{name}: not a jpg, png or tif"))?;
                let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
                verify_image(&bytes, &name)?;
                Ok((if is_tiff(&name) { tiff_to_png(&bytes)? } else { bytes }, ext))
            }
            PageSource::ZipEntry { archive, name } => {
                let ext = stored_ext(name).ok_or_else(|| format!("{name}: not a jpg, png or tif"))?;
                let bytes = self.zip_entry(archive, name)?;
                verify_image(&bytes, name)?;
                Ok((if is_tiff(name) { tiff_to_png(&bytes)? } else { bytes }, ext))
            }
            PageSource::PdfPage { pdf, index } => self.pdf_page(pdf, *index),
            PageSource::Url(u) => Err(format!("{u}: remote images are fetched by the importer, not read from disk")),
        }
    }

    fn zip_entry(&mut self, archive: &Path, name: &str) -> Result<Vec<u8>, String> {
        let limits = Limits::default();
        if self.zip.as_ref().is_none_or(|(p, _, _)| p != archive) {
            let file = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
            let z = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", archive.display()))?;
            self.zip = Some((archive.to_path_buf(), z, limits.max_total_bytes));
        }
        let (_, z, budget) = self.zip.as_mut().expect("opened above");
        zipguard::read_entry(z, name, &limits, budget)
    }

    fn pdf_page(&mut self, path: &Path, index: u32) -> Result<(Vec<u8>, &'static str), String> {
        if self.pdf.as_ref().is_none_or(|(p, _)| p != path) {
            self.pdf = Some((path.to_path_buf(), pdf::open(path, &self.pdf_limits)?));
        }
        let (_, doc) = self.pdf.as_ref().expect("opened above");
        let ids = pdf::page_ids(doc);
        let id = ids.get(index as usize).ok_or_else(|| format!("the PDF has no page {}", index + 1))?;
        match pdf::extract_page(doc, *id, &self.pdf_limits) {
            Ok(e) => {
                verify_image(&e.bytes, &format!("page {}", index + 1))?;
                Ok((e.bytes, e.ext))
            }
            Err(why) => match &self.renderer {
                Some(r) => Ok((render(r, path, index + 1)?, "png")),
                None => Err(why),
            },
        }
    }
}

/// Read a regular file the renderer wrote: never through a link, and only
/// after checking the handle we read from is a regular file of a sane size.
pub(crate) fn read_regular_nofollow(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(not(unix))]
    if std::fs::symlink_metadata(path).map_err(|e| e.to_string())?.file_type().is_symlink() {
        return Err("the output is a link".into());
    }
    let file = opts.open(path).map_err(|e| format!("the PDF renderer wrote no usable image: {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("the PDF renderer's output is not a regular file".into());
    }
    if meta.len() > cap {
        return Err(format!("the PDF renderer's output is larger than {cap} bytes"));
    }
    let mut bytes = Vec::new();
    file.take(cap + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > cap {
        return Err(format!("the PDF renderer's output is larger than {cap} bytes"));
    }
    Ok(bytes)
}

/// Run `<argv...> <pdf> <page> <out.png>` with a timeout; no shell. The
/// output goes into a fresh private directory (exclusive, mode 0700, random
/// name) that is removed afterwards.
fn render(r: &PdfRenderer, pdf: &Path, page: u32) -> Result<Vec<u8>, String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("ws-import-render-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .tempdir()
        .map_err(|e| format!("cannot make a private directory for the renderer: {e}"))?;
    let out = dir.path().join("page.png");
    let mut child = Command::new(&r.argv[0])
        .args(&r.argv[1..])
        .arg(pdf)
        .arg(page.to_string())
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start the PDF renderer: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => break,
            Some(status) => return Err(format!("the PDF renderer failed ({status})")),
            None if start.elapsed() > r.timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("the PDF renderer timed out after {}s", r.timeout.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    read_regular_nofollow(&out, MAX_IMAGE_BYTES)
}
