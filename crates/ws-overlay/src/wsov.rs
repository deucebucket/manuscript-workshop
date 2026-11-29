//! WSOV: the compact binary form of an overlay layer, for the native app and the web.
//!
//! Little-endian; every section starts on a 4-byte boundary so a browser can take typed-array
//! views of the buffer without copying:
//!
//! ```text
//! "WSOV" u16 version=1 u16 flags u32 meta_len  meta (JSON)            pad4
//! u32 n_items u32 n_points
//! item_class u16[n_items]                                             pad4
//! item_start u32[n_items + 1]   points of item k: start[k]..start[k+1]
//! xy         u16[2 n_points] (flags bit 0: value - 16 is the coordinate) or i32[2 n_points]  pad4
//! width      u16[n_points]                                            pad4
//! u32 extra_len  extra (JSON: {"ids": [...], "info": [{..} | null, ...]})
//! ```
//!
//! `extra` is only needed when an item is tapped, so a client can leave it unparsed.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ws_core::{InfoValue, OverlayLayer};

pub const MAGIC: &[u8; 4] = b"WSOV";
pub const FORMAT_VERSION: u16 = 1;
/// Flag bit 0: coordinates are stored as u16 with this offset added.
pub const U16_OFFSET: i32 = 16;
pub const MEDIA_TYPE: &str = "application/x-wsov";

/// Layer-wide data of a merged layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub label: String,
    pub legend: String,
    pub width: u32,
    pub height: u32,
    /// Class -> CSS colour, as in the records.
    pub styles: BTreeMap<String, String>,
    /// The class table `item_class` indexes.
    pub classes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_version: Option<String>,
    /// The records this was built from, in order: (record layer name, record version).
    pub parts: Vec<(String, i64)>,
}

/// Item ids and info maps (parsed only on demand).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Extra {
    pub ids: Vec<String>,
    pub info: Vec<Option<BTreeMap<String, InfoValue>>>,
}

/// One overlay layer as flat arrays (merged from its parts).
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayGeom {
    pub meta: Meta,
    pub item_class: Vec<u16>,
    pub item_start: Vec<u32>,
    /// x0, y0, x1, y1, ... in page pixels.
    pub xy: Vec<i32>,
    /// Stroke width at each point.
    pub width: Vec<u16>,
    /// The `extra` JSON, kept as bytes until [`OverlayGeom::extra`] is called.
    pub extra_json: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum WsovError {
    #[error("not a WSOV buffer: {0}")]
    Format(String),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
}

impl OverlayGeom {
    pub fn n_items(&self) -> usize {
        self.item_class.len()
    }

    pub fn n_points(&self) -> usize {
        self.width.len()
    }

    /// Points of item `k` as (x, y, width).
    pub fn item_points(&self, k: usize) -> impl Iterator<Item = (i32, i32, u16)> + '_ {
        let (a, b) = (self.item_start[k] as usize, self.item_start[k + 1] as usize);
        (a..b).map(move |i| (self.xy[2 * i], self.xy[2 * i + 1], self.width[i]))
    }

    pub fn extra(&self) -> Result<Extra, WsovError> {
        Ok(serde_json::from_slice(&self.extra_json)?)
    }
}

/// Merge the parts of one layer (`layer`, `layer.part2`, ...; given in order) the way the web does:
/// the first part's frame, label, legend and styles win; every part's items are kept in order.
pub fn merge(parts: &[(String, OverlayLayer, i64)]) -> Option<OverlayGeom> {
    let (_, first, _) = parts.first()?;
    let mut styles = BTreeMap::new();
    for (_, p, _) in parts.iter().skip(1) {
        styles.extend(p.styles.clone());
    }
    styles.extend(first.styles.clone());
    let mut classes: Vec<String> = Vec::new();
    let mut class_ix: BTreeMap<String, u16> = BTreeMap::new();
    let (mut item_class, mut item_start, mut xy, mut width) = (Vec::new(), vec![0u32], Vec::new(), Vec::new());
    let mut extra = Extra::default();
    for (_, p, _) in parts {
        for it in &p.items {
            let ix = *class_ix.entry(it.class.clone()).or_insert_with(|| {
                classes.push(it.class.clone());
                (classes.len() - 1) as u16
            });
            item_class.push(ix);
            for t in it.pts.chunks_exact(3) {
                xy.push(t[0] as i32);
                xy.push(t[1] as i32);
                width.push(t[2].clamp(0, u16::MAX as i64) as u16);
            }
            item_start.push(width.len() as u32);
            extra.ids.push(it.id.clone());
            extra.info.push((!it.info.is_empty()).then(|| it.info.clone()));
        }
    }
    let meta = Meta {
        label: first.label.clone(),
        legend: first.legend.clone(),
        width: first.width,
        height: first.height,
        styles,
        classes,
        source_version: first.source_version.clone(),
        parts: parts.iter().map(|(n, _, v)| (n.clone(), *v)).collect(),
    };
    let extra_json = serde_json::to_vec(&extra).expect("extra serializes");
    Some(OverlayGeom { meta, item_class, item_start, xy, width, extra_json })
}

fn pad4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

pub fn encode(g: &OverlayGeom) -> Vec<u8> {
    let meta = serde_json::to_vec(&g.meta).expect("meta serializes");
    let small = g.xy.iter().all(|&v| (-U16_OFFSET..=u16::MAX as i32 - U16_OFFSET).contains(&v));
    let mut out = Vec::with_capacity(32 + meta.len() + g.item_class.len() * 6 + g.width.len() * 6 + g.extra_json.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&(small as u16).to_le_bytes());
    out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    out.extend_from_slice(&meta);
    pad4(&mut out);
    out.extend_from_slice(&(g.item_class.len() as u32).to_le_bytes());
    out.extend_from_slice(&(g.width.len() as u32).to_le_bytes());
    for c in &g.item_class {
        out.extend_from_slice(&c.to_le_bytes());
    }
    pad4(&mut out);
    for s in &g.item_start {
        out.extend_from_slice(&s.to_le_bytes());
    }
    for &v in &g.xy {
        if small {
            out.extend_from_slice(&((v + U16_OFFSET) as u16).to_le_bytes());
        } else {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    pad4(&mut out);
    for w in &g.width {
        out.extend_from_slice(&w.to_le_bytes());
    }
    pad4(&mut out);
    out.extend_from_slice(&(g.extra_json.len() as u32).to_le_bytes());
    out.extend_from_slice(&g.extra_json);
    out
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WsovError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| WsovError::Format("truncated".into()))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, WsovError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, WsovError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn align(&mut self) {
        self.at = self.at.div_ceil(4) * 4;
    }
}

pub fn decode(b: &[u8]) -> Result<OverlayGeom, WsovError> {
    let mut r = Reader { b, at: 0 };
    if r.take(4)? != MAGIC {
        return Err(WsovError::Format("bad magic".into()));
    }
    let version = r.u16()?;
    if version != FORMAT_VERSION {
        return Err(WsovError::Format(format!("version {version}")));
    }
    let small = r.u16()? & 1 == 1;
    let meta_len = r.u32()? as usize;
    let meta: Meta = serde_json::from_slice(r.take(meta_len)?)?;
    r.align();
    let (n, p) = (r.u32()? as usize, r.u32()? as usize);
    if n > b.len() || p > b.len() {
        return Err(WsovError::Format("counts exceed the buffer".into()));
    }
    let item_class = (0..n).map(|_| r.u16()).collect::<Result<Vec<_>, _>>()?;
    r.align();
    let item_start = (0..=n).map(|_| r.u32()).collect::<Result<Vec<_>, _>>()?;
    if item_start.first() != Some(&0) || item_start.last() != Some(&(p as u32)) || item_start.windows(2).any(|w| w[0] > w[1]) {
        return Err(WsovError::Format("item offsets out of order".into()));
    }
    if item_class.iter().any(|&c| c as usize >= meta.classes.len()) {
        return Err(WsovError::Format("class index out of range".into()));
    }
    let xy = (0..2 * p)
        .map(|_| if small { r.u16().map(|v| v as i32 - U16_OFFSET) } else { r.u32().map(|v| v as i32) })
        .collect::<Result<Vec<_>, _>>()?;
    r.align();
    let width = (0..p).map(|_| r.u16()).collect::<Result<Vec<_>, _>>()?;
    r.align();
    let extra_len = r.u32()? as usize;
    let extra_json = r.take(extra_len)?.to_vec();
    Ok(OverlayGeom { meta, item_class, item_start, xy, width, extra_json })
}

/// Byte offset of the `extra_len` field (the start of the `extra` section).
fn extra_offset(b: &[u8]) -> Result<usize, WsovError> {
    let mut r = Reader { b, at: 0 };
    if r.take(4)? != MAGIC || r.u16()? != FORMAT_VERSION {
        return Err(WsovError::Format("bad header".into()));
    }
    let small = r.u16()? & 1 == 1;
    let meta_len = r.u32()? as usize;
    r.take(meta_len)?;
    r.align();
    let (n, p) = (r.u32()? as usize, r.u32()? as usize);
    r.take(n.checked_mul(2).ok_or_else(|| WsovError::Format("size".into()))?)?;
    r.align();
    r.take((n + 1) * 4)?;
    r.take(2 * p * if small { 2 } else { 4 })?;
    r.align();
    r.take(p * 2)?;
    r.align();
    Ok(r.at)
}

/// The same buffer with an empty `extra` section (geometry only; ids and info fetched on demand).
pub fn without_extra(b: &[u8]) -> Result<Vec<u8>, WsovError> {
    let at = extra_offset(b)?;
    let mut out = b[..at].to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    Ok(out)
}

/// The `extra` JSON of a buffer, as stored.
pub fn extra_bytes(b: &[u8]) -> Result<&[u8], WsovError> {
    let at = extra_offset(b)?;
    let mut r = Reader { b, at };
    let n = r.u32()? as usize;
    r.take(n)
}
