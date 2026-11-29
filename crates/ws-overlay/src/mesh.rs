//! GPU-ready geometry for an overlay layer: every polyline segment becomes a quad (two triangles)
//! around its centre line, at three levels of detail, grouped by grid cell so a renderer draws
//! only the cells in view. Also the grid index for hit tests on the full-detail points.
//!
//! The quads carry the centre point, a unit normal and the half-width; the vertex shader moves
//! each vertex out by `max(half_width, minimum)` so strokes keep a visible width when zoomed
//! out without any rebuild.
use crate::wsov::OverlayGeom;
use std::collections::BTreeMap;

/// Cell edge of the culling and hit-test grid, in image pixels.
pub const CELL: f32 = 1024.0;
/// Simplification tolerances of the three levels of detail, in image pixels (0 = all points).
pub const LOD_TOLERANCE: [f32; 3] = [0.0, 2.0, 8.0];

/// Grid cell -> what lies in it.
type CellMap<T> = BTreeMap<(i32, i32), Vec<T>>;

/// One vertex: centre point, unit normal (pointing to this side of the stroke), half-width, class.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub normal: [f32; 2],
    pub half_width: f32,
    pub class: u32,
}

/// A run of indices belonging to one grid cell, with the bounds of everything in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellRun {
    pub start: u32,
    pub count: u32,
    /// x0, y0, x1, y1 in image pixels (stroke widths included).
    pub bounds: [f32; 4],
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub cells: Vec<CellRun>,
}

impl Mesh {
    /// Index runs (start, count) of the cells that intersect `view` (x0, y0, x1, y1), with
    /// neighbouring runs merged.
    pub fn visible_runs(&self, view: [f32; 4]) -> Vec<(u32, u32)> {
        visible_runs(&self.cells, view)
    }
}

/// [`Mesh::visible_runs`] over a list of cell runs.
pub fn visible_runs(cells: &[CellRun], view: [f32; 4]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for c in cells {
        let b = c.bounds;
        if b[2] < view[0] || b[0] > view[2] || b[3] < view[1] || b[1] > view[3] {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.0 + last.1 == c.start => last.1 += c.count,
            _ => out.push((c.start, c.count)),
        }
    }
    out
}

/// Item bounding box (x0, y0, x1, y1) with half stroke widths.
fn item_bounds(g: &OverlayGeom, k: usize) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y, w) in g.item_points(k) {
        let r = w as f32 / 2.0;
        b = [b[0].min(x as f32 - r), b[1].min(y as f32 - r), b[2].max(x as f32 + r), b[3].max(y as f32 + r)];
    }
    b
}

fn cell_of(b: &[f32; 4]) -> (i32, i32) {
    ((((b[0] + b[2]) / 2.0) / CELL).floor() as i32, (((b[1] + b[3]) / 2.0) / CELL).floor() as i32)
}

/// Ramer–Douglas–Peucker: indices of the points kept (first and last always).
pub fn simplify(pts: &[[f32; 2]], tol: f32) -> Vec<usize> {
    if pts.len() <= 2 || tol <= 0.0 {
        return (0..pts.len()).collect();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (pts[a], pts[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let (mut best, mut at) = (0.0f32, 0usize);
        for (i, p) in pts.iter().enumerate().take(b).skip(a + 1) {
            let d = if len == 0.0 { ((p[0] - pa[0]).powi(2) + (p[1] - pa[1]).powi(2)).sqrt() } else { ((p[0] - pa[0]) * dy - (p[1] - pa[1]) * dx).abs() / len };
            if d > best {
                best = d;
                at = i;
            }
        }
        if best > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect()
}

/// The mesh of one level of detail (`tol` in image pixels).
pub fn build_mesh(g: &OverlayGeom, tol: f32) -> Mesh {
    // Items grouped by grid cell (BTreeMap: a stable order, so runs are contiguous per cell).
    let mut by_cell: CellMap<(usize, [f32; 4])> = BTreeMap::new();
    for k in 0..g.n_items() {
        let b = item_bounds(g, k);
        if b[0] <= b[2] {
            by_cell.entry(cell_of(&b)).or_default().push((k, b));
        }
    }
    let mut m = Mesh::default();
    for items in by_cell.values() {
        let start = m.indices.len() as u32;
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for &(k, b) in items {
            bounds = [bounds[0].min(b[0]), bounds[1].min(b[1]), bounds[2].max(b[2]), bounds[3].max(b[3])];
            let pts: Vec<(i32, i32, u16)> = g.item_points(k).collect();
            let xy: Vec<[f32; 2]> = pts.iter().map(|p| [p.0 as f32, p.1 as f32]).collect();
            let kept = simplify(&xy, tol);
            let class = g.item_class[k] as u32;
            for w in kept.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (pa, pb) = (xy[a], xy[b]);
                let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
                let len = (dx * dx + dy * dy).sqrt();
                if len == 0.0 {
                    continue;
                }
                let n = [-dy / len, dx / len];
                // Extend each end by its half-width along the segment, for round-ish joins.
                let (ha, hb) = (pts[a].2 as f32 / 2.0, pts[b].2 as f32 / 2.0);
                let (ux, uy) = (dx / len, dy / len);
                let ea = [pa[0] - ux * ha.min(len), pa[1] - uy * ha.min(len)];
                let eb = [pb[0] + ux * hb.min(len), pb[1] + uy * hb.min(len)];
                let base = m.vertices.len() as u32;
                for (p, h, s) in [(ea, ha, 1.0f32), (ea, ha, -1.0), (eb, hb, 1.0), (eb, hb, -1.0)] {
                    m.vertices.push(Vertex { pos: p, normal: [n[0] * s, n[1] * s], half_width: h, class });
                }
                m.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
            }
        }
        let count = m.indices.len() as u32 - start;
        if count > 0 {
            m.cells.push(CellRun { start, count, bounds });
        }
    }
    m
}

/// Grid of item bounding boxes for hit tests on the full-detail points.
#[derive(Debug, Clone, Default)]
pub struct HitGrid {
    cells: CellMap<(u32, [f32; 4])>,
}

impl HitGrid {
    pub fn build(g: &OverlayGeom) -> HitGrid {
        let mut cells: CellMap<(u32, [f32; 4])> = BTreeMap::new();
        for k in 0..g.n_items() {
            let b = item_bounds(g, k);
            if b[0] > b[2] {
                continue;
            }
            for cx in (b[0] / CELL).floor() as i32..=(b[2] / CELL).floor() as i32 {
                for cy in (b[1] / CELL).floor() as i32..=(b[3] / CELL).floor() as i32 {
                    cells.entry((cx, cy)).or_default().push((k as u32, b));
                }
            }
        }
        HitGrid { cells }
    }

    /// The item whose stroke passes within its half-width plus `tol` of (x, y), nearest first
    /// (later items win ties: they are drawn on top). `None` when nothing is hit.
    pub fn hit(&self, g: &OverlayGeom, x: f32, y: f32, tol: f32) -> Option<usize> {
        let cell = ((x / CELL).floor() as i32, (y / CELL).floor() as i32);
        let mut best: Option<(f32, usize)> = None;
        for &(k, b) in self.cells.get(&cell).map(Vec::as_slice).unwrap_or(&[]) {
            if x < b[0] - tol || x > b[2] + tol || y < b[1] - tol || y > b[3] + tol {
                continue;
            }
            let pts: Vec<(i32, i32, u16)> = g.item_points(k as usize).collect();
            let mean_w = pts.iter().map(|p| p.2 as f32).sum::<f32>() / pts.len().max(1) as f32;
            let mut d = f32::MAX;
            for w in pts.windows(2) {
                d = d.min(seg_dist(x, y, w[0].0 as f32, w[0].1 as f32, w[1].0 as f32, w[1].1 as f32));
            }
            let reach = d - mean_w.max(1.0) / 2.0;
            if reach <= tol && best.is_none_or(|(bd, _)| reach <= bd) {
                best = Some((reach, k as usize));
            }
        }
        best.map(|(_, k)| k)
    }
}

fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) };
    ((px - (ax + t * dx)).powi(2) + (py - (ay + t * dy)).powi(2)).sqrt()
}

/// Which level of detail to draw at this many image pixels per screen pixel.
pub fn lod_for(image_px_per_screen_px: f64) -> usize {
    if image_px_per_screen_px < 3.0 {
        0
    } else if image_px_per_screen_px < 12.0 {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wsov::{merge, OverlayGeom};
    use ws_core::OverlayLayer;

    fn geom() -> OverlayGeom {
        // a long wiggly line near the origin and a short stroke in another cell
        let mut wiggle = Vec::new();
        for i in 0..200 {
            wiggle.extend_from_slice(&[i * 5, 100 + (i % 2), 4]);
        }
        let l: OverlayLayer = serde_json::from_value(serde_json::json!({
            "label": "t", "width": 4000, "height": 3000,
            "items": [{"id": "a", "class": "x", "pts": wiggle}, {"id": "b", "class": "y", "pts": [3000, 2500, 6, 3100, 2500, 6]}]
        }))
        .unwrap();
        merge(&[("t".into(), l, 1)]).unwrap()
    }

    #[test]
    fn simplification_keeps_the_shape_within_tolerance() {
        let pts: Vec<[f32; 2]> = (0..100).map(|i| [i as f32, if i % 2 == 0 { 0.0 } else { 0.5 }]).collect();
        assert_eq!(simplify(&pts, 0.0).len(), 100);
        assert_eq!(simplify(&pts, 1.0), vec![0, 99]);
        let corner = vec![[0.0, 0.0], [5.0, 0.1], [10.0, 0.0], [10.0, 10.0]];
        assert_eq!(simplify(&corner, 1.0), vec![0, 2, 3]);
    }

    #[test]
    fn mesh_levels_get_coarser_and_cells_cull() {
        let g = geom();
        let full = build_mesh(&g, LOD_TOLERANCE[0]);
        let coarse = build_mesh(&g, LOD_TOLERANCE[2]);
        assert_eq!(full.indices.len(), (199 + 1) * 6);
        assert!(coarse.indices.len() < full.indices.len() / 10);
        assert_eq!(full.vertices.len() * 6, full.indices.len() * 4);
        assert_eq!(full.cells.len(), 2);
        // only the second cell is in this view
        let runs = full.visible_runs([2900.0, 2400.0, 3200.0, 2600.0]);
        assert_eq!(runs, vec![(full.cells[1].start, 6)]);
        assert_eq!(full.visible_runs([0.0, 0.0, 4000.0, 3000.0]), vec![(0, full.indices.len() as u32)]);
        assert!(full.visible_runs([0.0, 2000.0, 100.0, 2100.0]).is_empty());
    }

    #[test]
    fn hit_test_finds_the_nearest_stroke() {
        let g = geom();
        let grid = HitGrid::build(&g);
        assert_eq!(grid.hit(&g, 3050.0, 2502.0, 1.0), Some(1));
        assert_eq!(grid.hit(&g, 3050.0, 2520.0, 1.0), None);
        assert_eq!(grid.hit(&g, 500.0, 101.0, 1.0), Some(0));
        assert_eq!(grid.hit(&g, 2000.0, 2000.0, 5.0), None);
    }

    #[test]
    fn lod_by_zoom() {
        assert_eq!((lod_for(0.5), lod_for(4.0), lod_for(40.0)), (0, 1, 2));
    }
}
