//! A tile pyramid on disk: its `info.json`, its version and the names of its tiles.
use serde::Deserialize;
use std::path::PathBuf;
use ws_library::tiles::tile_rel_path;

/// Which rendering of a page a pyramid holds.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// The page image itself (`library/manuscripts/<m>/tiles/<p>/`).
    Original,
    /// One layer of an image-layer rendering (`<layers cache>/<m>/<p>/<key>/tiles/<layer>/`).
    Layer { key: String, layer: String },
}

/// What identifies a pyramid: page plus source plus content version.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PyramidKey {
    pub manuscript: String,
    pub page: String,
    pub source: Source,
    /// Content version: the start of the image sha256 (originals) or the rendering key (layers).
    pub version: String,
}

#[derive(Debug, Clone)]
pub struct PyramidInfo {
    pub key: PyramidKey,
    pub dir: PathBuf,
    pub width: u32,
    pub height: u32,
    pub tile: u32,
    /// Scale factors, finest (1) first.
    pub scale_factors: Vec<u32>,
    /// `info.json` as written by the builder.
    pub info_json: serde_json::Value,
}

#[derive(Deserialize)]
struct RawInfo {
    width: u32,
    height: u32,
    tiles: Vec<RawTiles>,
}

#[derive(Deserialize)]
struct RawTiles {
    width: u32,
    #[serde(rename = "scaleFactors")]
    scale_factors: Vec<u32>,
}

impl PyramidInfo {
    pub(crate) fn parse(key: PyramidKey, dir: PathBuf, text: &str) -> Result<PyramidInfo, String> {
        let info_json: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("info.json: {e}"))?;
        let raw: RawInfo = serde_json::from_value(info_json.clone()).map_err(|e| format!("info.json: {e}"))?;
        let t = raw.tiles.first().ok_or("info.json: no tiles entry")?;
        let mut scale_factors = t.scale_factors.clone();
        scale_factors.sort_unstable();
        scale_factors.dedup();
        if raw.width == 0 || raw.height == 0 || t.width == 0 || scale_factors.first() != Some(&1) || scale_factors.iter().any(|&s| s == 0 || !s.is_power_of_two()) {
            return Err("info.json: not a pyramid this cache can read".into());
        }
        Ok(PyramidInfo { key, dir, width: raw.width, height: raw.height, tile: t.width, scale_factors, info_json })
    }

    /// Size of the level with scale factor `scale`.
    pub fn level_size(&self, scale: u32) -> (u32, u32) {
        (self.width.div_ceil(scale), self.height.div_ceil(scale))
    }

    /// Columns and rows of tiles at `scale`.
    pub fn grid(&self, scale: u32) -> (u32, u32) {
        let (w, h) = self.level_size(scale);
        (w.div_ceil(self.tile), h.div_ceil(self.tile))
    }

    /// The tile's path below `dir`.
    pub fn tile_rel(&self, scale: u32, col: u32, row: u32) -> Option<String> {
        if !self.scale_factors.contains(&scale) {
            return None;
        }
        tile_rel_path((self.width, self.height), self.tile, scale, col, row)
    }

    /// The finest scale whose level is at most `max_side` on its longer side (the coarsest level if none is).
    pub fn scale_for_side(&self, max_side: u32) -> u32 {
        let fits: Vec<u32> = self.scale_factors.iter().copied().filter(|&s| {
            let (w, h) = self.level_size(s);
            w.max(h) <= max_side
        }).collect();
        fits.first().copied().unwrap_or(*self.scale_factors.last().unwrap_or(&1))
    }

    /// Every tile (scale, col, row) of the levels no larger than `max_side`, coarsest first.
    pub fn coarse_tiles(&self, max_side: u32) -> Vec<(u32, u32, u32)> {
        let mut out = Vec::new();
        for &s in self.scale_factors.iter().rev() {
            let (w, h) = self.level_size(s);
            if w.max(h) > max_side {
                break;
            }
            let (cols, rows) = self.grid(s);
            for row in 0..rows {
                for col in 0..cols {
                    out.push((s, col, row));
                }
            }
        }
        out
    }

    /// `info.json` with its `@id` set to `id_url` (for a versioned URL).
    pub fn info_json_with_id(&self, id_url: &str) -> String {
        let mut v = self.info_json.clone();
        v["@id"] = serde_json::Value::String(id_url.to_string());
        serde_json::to_string(&v).expect("info.json serializes")
    }
}

/// True for `{region}/{size}/0/default.jpg` as the pyramid builder names tiles: region `full` or
/// four integers, size `full` or `N,`. Anything else (`..`, other names) is refused before any
/// file is opened.
pub fn is_tile_rel(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    let num = |s: &str| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit());
    if parts.len() != 4 || parts[2] != "0" || parts[3] != "default.jpg" {
        return false;
    }
    let region_ok = parts[0] == "full" || {
        let r: Vec<&str> = parts[0].split(',').collect();
        r.len() == 4 && r.iter().all(|x| num(x))
    };
    let size_ok = parts[1] == "full" || parts[1].strip_suffix(',').is_some_and(num);
    region_ok && size_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_names_are_strict() {
        for ok in ["full/full/0/default.jpg", "0,0,512,512/512,/0/default.jpg", "1024,0,1024,1024/512,/0/default.jpg"] {
            assert!(is_tile_rel(ok), "{ok}");
        }
        for bad in ["", "info.json", "../x/0/default.jpg", "full/full/0/default.png", "0,0,512/512,/0/default.jpg", "full/512/0/default.jpg", "full/full/1/default.jpg", "full/full/0/default.jpg/x", "a,b,c,d/full/0/default.jpg"] {
            assert!(!is_tile_rel(bad), "{bad}");
        }
    }
}
