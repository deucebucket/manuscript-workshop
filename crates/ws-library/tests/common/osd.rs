//! What OpenSeadragon 6.1.1 requests from a IIIF 2.x `info.json`.
use serde_json::Value;

/// One request OpenSeadragon makes, and the pixel size it lays the answer out at.
#[derive(Debug)]
pub struct OsdTile {
    pub region: String,
    pub size: String,
    pub w: u32,
    pub h: u32,
}

fn num(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

/// Line-by-line port of OpenSeadragon 6.1.1 `IIIFTileSource` (constructor,
/// `getNumTiles`, `getTileUrl`) for a 2.x info.json with one `tiles` entry.
/// Kept in f64 with JS rounding on purpose: it must not share code or
/// integer shortcuts with the implementation it checks.
pub fn osd_requests(info: &Value) -> Vec<OsdTile> {
    assert_eq!(info["@context"], "http://iiif.io/api/image/2/context.json");
    let version = 2; // configure(): derived from that @context
    let width = num(&info["width"]);
    let height = num(&info["height"]);

    // checkLevel0()
    let profile = match &info["profile"] {
        Value::Array(a) => a[0].clone(),
        other => other.clone(),
    };
    let is_level0 = profile == "http://iiif.io/api/image/2/level0.json";

    // constructor: `this.tiles.length === 1` branch
    let tiles = info["tiles"].as_array().expect("tiles");
    assert_eq!(tiles.len(), 1);
    let tile_width = num(&tiles[0]["width"]);
    let tile_height = tiles[0].get("height").map(num).unwrap_or(tile_width);
    let scale_factors: Vec<f64> =
        tiles[0]["scaleFactors"].as_array().expect("scaleFactors").iter().map(num).collect();

    // maxLevel = Math.round(Math.log(maxScaleFactor) * Math.LOG2E)
    let max_scale_factor = scale_factors.iter().cloned().fold(f64::MIN, f64::max);
    let max_level = (max_scale_factor.ln() * std::f64::consts::LOG2_E).round() as usize;

    // levelSizes from `sizes`, only if it is a complete resolution list
    let mut level_sizes: Option<Vec<(f64, f64)>> = None;
    if let Some(sizes) = info.get("sizes").and_then(Value::as_array).filter(|s| !s.is_empty()) {
        let mut sorted: Vec<(f64, f64)> =
            sizes.iter().map(|s| (num(&s["width"]), num(&s["height"]))).collect();
        sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let last = *sorted.last().unwrap();
        if last.0 < width && last.1 < height {
            sorted.push((width, height));
        }
        let n = sorted.len();
        if n == max_level + 1 {
            let mut is_resolution_list = true;
            if scale_factors.len() == n {
                for i in 0..n {
                    let factor = scale_factors[n - i - 1];
                    if (width / sorted[i].0).round() != factor
                        || (height / sorted[i].1).round() != factor
                    {
                        is_resolution_list = false;
                        break;
                    }
                }
            }
            if is_resolution_list {
                level_sizes = Some(sorted);
            }
        }
    }

    let mut out = Vec::new();
    for level in 0..=max_level {
        let scale = 0.5f64.powi((max_level - level) as i32);
        // getNumTiles() and the level dimensions in getTileUrl()
        let (level_width, level_height, nx, ny) = match &level_sizes {
            Some(ls) => {
                let (lw, lh) = ls[level];
                (lw, lh, (lw / tile_width).ceil(), (lh / tile_height).ceil())
            }
            None => (
                (width * scale).ceil(),
                (height * scale).ceil(),
                (scale * width / tile_width).ceil(),
                (scale * height / tile_height).ceil(),
            ),
        };
        let iiif_tile_size_width = (tile_width / scale).round();
        let iiif_tile_size_height = (tile_height / scale).round();
        for y in 0..ny as u32 {
            for x in 0..nx as u32 {
                let (x, y) = (x as f64, y as f64);
                let (region, size, w, h);
                if level_width < tile_width && level_height < tile_height {
                    size = if version == 2 && level_width == width {
                        "full".to_string()
                    } else {
                        format!("{},", level_width as u64)
                    };
                    region = "full".to_string();
                    w = level_width;
                    h = level_height;
                } else {
                    let tx = x * iiif_tile_size_width;
                    let ty = y * iiif_tile_size_height;
                    let tw = iiif_tile_size_width.min(width - tx);
                    let th = iiif_tile_size_height.min(height - ty);
                    region = if x == 0.0 && y == 0.0 && tw == width && th == height {
                        "full".to_string()
                    } else {
                        format!("{},{},{},{}", tx as u64, ty as u64, tw as u64, th as u64)
                    };
                    let size_w = tile_width.min(level_width - x * tile_width);
                    let size_h = tile_height.min(level_height - y * tile_height);
                    size = if version == 2 && size_w == width {
                        "full".to_string()
                    } else if is_level0 && version < 3 {
                        format!("{},", size_w as u64)
                    } else {
                        format!("{},{}", size_w as u64, size_h as u64)
                    };
                    w = size_w;
                    h = size_h;
                }
                out.push(OsdTile { region, size, w: w as u32, h: h as u32 });
            }
        }
    }
    out
}
