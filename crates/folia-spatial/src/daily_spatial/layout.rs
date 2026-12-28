//! Infinite cells, shared warp boundaries, curved projection and typography regions.
use super::*;
// A single bottom-left caption overlay, like the official wall: every card shape gets the same
// insets and typography, with the artwork filling the whole card behind it.
pub(super) fn caption_region(r: Rect) -> (f32, f32, f32, f32, bool, f32) {
    let short = r.w.min(r.h);
    let scale = short / 104.;
    let inset = short * 0.06;
    let height = 60. * scale;
    (r.x + inset, r.y + r.h - inset - height, r.w - 2. * inset, height, true, scale)
}
// Keep the curved-sheet projection in one place: Rust picking/projection and the GL vertex
// shader share the radii through frame[5]/frame[6].
const CAMERA_RX_FACTOR: f32 = 1.05;
const CAMERA_RY_FACTOR: f32 = 1.35;
const CAMERA_RX_MIN: f32 = 760.0;
const CAMERA_RY_MIN: f32 = 920.0;
pub(super) fn camera_radii(width: f32, height: f32) -> (f32, f32) {
    ((width * CAMERA_RX_FACTOR).max(CAMERA_RX_MIN), (height * CAMERA_RY_FACTOR).max(CAMERA_RY_MIN))
}
pub(super) fn block(index: usize) -> (i32, i32) {
    if index == 0 {
        return (0, 0);
    }
    let r = (((index as f64).sqrt() + 1.0) / 2.0).floor() as i32;
    let d = index as i64 - ((2 * r - 1) as i64).pow(2);
    let side = 2 * r as i64;
    if d < side {
        (r, 1 - r + d as i32)
    } else if d < side * 2 {
        (r - 1 - (d - side) as i32, r)
    } else if d < side * 3 {
        (-r, r - 1 - (d - side * 2) as i32)
    } else {
        (-r + 1 + (d - side * 3) as i32, -r)
    }
}
pub(super) fn block_index(x: i32, y: i32) -> usize {
    let r = x.abs().max(y.abs());
    if r == 0 {
        return 0;
    }
    let side = 2 * r;
    let d = if x == r && y > -r {
        y + r - 1
    } else if y == r {
        side + r - 1 - x
    } else if x == -r {
        side * 2 + r - 1 - y
    } else {
        side * 3 + x + r - 1
    };
    ((2 * r - 1) as usize).pow(2) + d as usize
}
pub fn base(index: usize) -> Rect {
    let (bx, by) = block(index / 8);
    base_at(index, bx, by)
}
pub(super) fn base_at(index: usize, bx: i32, by: i32) -> Rect {
    // Restrained, staggered rectangles, rotated by module. No tiny strips or uniform square grid.
    const T: [(f32, f32, f32, f32); 8] = [
        (0., 0., 2.7, 2.),
        (2.7, 0., 3.3, 2.),
        (0., 2., 1.9, 2.2),
        (1.9, 2., 2.3, 2.2),
        (4.2, 2., 1.8, 2.2),
        (0., 4.2, 2.2, 1.8),
        (2.2, 4.2, 1.8, 1.8),
        (4., 4.2, 2., 1.8),
    ];
    let (mut x, mut y, mut w, mut h) = T[index % 8];
    for _ in 0..((index / 8) % 4) {
        let old = x;
        x = 6.0 - y - h;
        y = old;
        std::mem::swap(&mut w, &mut h);
    }
    Rect {
        x: (bx as f32 * 6.0 + x - 2.0) * CELL + GAP / 2.0,
        y: (by as f32 * 6.0 + y - 2.0) * CELL + GAP / 2.0,
        w: w * CELL - GAP,
        h: h * CELL - GAP,
    }
}
impl State {
    // The same boundary is shared by many cards. Index its exact float value only when
    // the spatial window changes; evaluate the unchanged axis formula once per boundary.
    pub(super) fn index_edges(&mut self) {
        let count = self.nearby.len();
        let Self { nearby, edge_x, edge_y, warped_x, warped_y, edge_indices, order, ranks, .. } = self;
        edge_x.clear();
        edge_y.clear();
        edge_x.reserve(count * 2);
        edge_y.reserve(count * 2);
        for &(_, r) in nearby.iter() {
            edge_x.push(r.x);
            edge_x.push(r.x + r.w);
            edge_y.push(r.y);
            edge_y.push(r.y + r.h);
        }
        // The sorted position order already names each boundary's index in the deduplicated array, so one sort per
        // axis replaces one binary search per corner.
        edge_indices.clear();
        edge_indices.resize(count, [0; 4]);
        rank_axis(edge_x, warped_x, order, ranks);
        for (slot, entry) in edge_indices.iter_mut().enumerate() {
            entry[0] = ranks[slot * 2] as usize;
            entry[2] = ranks[slot * 2 + 1] as usize;
        }
        std::mem::swap(edge_x, warped_x);
        rank_axis(edge_y, warped_y, order, ranks);
        for (slot, entry) in edge_indices.iter_mut().enumerate() {
            entry[1] = ranks[slot * 2] as usize;
            entry[3] = ranks[slot * 2 + 1] as usize;
        }
        std::mem::swap(edge_y, warped_y);
        // `update_edges` rewrites both arrays right after this call; only their lengths matter here.
        warped_x.resize(edge_x.len(), 0.);
        warped_y.resize(edge_y.len(), 0.);
    }
    pub(super) fn update_edges(&mut self) {
        for i in 0..self.edge_x.len() {
            self.warped_x[i] = self.warp_axis(self.edge_x[i], true);
        }
        for i in 0..self.edge_y.len() {
            self.warped_y[i] = self.warp_axis(self.edge_y[i], false);
        }
    }
    pub(super) fn cached_rect(&self, n: usize) -> Rect {
        let [l, t, r, b] = self.edge_indices[n];
        let (x, y) = (self.warped_x[l], self.warped_y[t]);
        Rect { x, y, w: self.warped_x[r] - x, h: self.warped_y[b] - y }
    }
    pub(super) fn rebuild_warps(&mut self) {
        self.warps.clear();
        for (&index, &weight) in &self.weights {
            let r = base(index);
            let short = r.w.min(r.h);
            let half = short / 2.;
            self.warps.push((r.x + half, r.y + half, half, ((CELL * 4. - GAP) / short - 1.).max(0.) * weight));
        }
    }
    pub(super) fn warp_axis(&self, value: f32, horizontal: bool) -> f32 {
        let mut out = value;
        for &(x, y, half, gain) in &self.warps {
            out += gain * (value - if horizontal { x } else { y }).clamp(-half, half);
        }
        out
    }
    pub(super) fn live(&self, index: usize) -> Rect {
        self.warp_rect(base(index))
    }
    pub(super) fn warp_rect(&self, r: Rect) -> Rect {
        let x = self.warp_axis(r.x, true);
        let y = self.warp_axis(r.y, false);
        Rect { x, y, w: self.warp_axis(r.x + r.w, true) - x, h: self.warp_axis(r.y + r.h, false) - y }
    }
    pub(super) fn center(&self, index: usize) -> (f32, f32) {
        let r = self.live(index);
        let s = r.w.min(r.h);
        (r.x + s / 2.0, r.y + s / 2.0)
    }
    pub(super) fn camera(&self) -> (f32, f32, f32, f32) {
        let (rx, ry) = camera_radii(self.width, self.height);
        (self.width / 2.0, self.height * 0.5, rx, ry)
    }
    pub(super) fn projected(&self, x: f32, y: f32) -> (f32, f32, f32) {
        let (cx, cy, rx, ry) = self.camera();
        let ax = (x + self.x.value) * self.zoom.value / rx;
        let ay = (y + self.y.value) * self.zoom.value / ry;
        let (cos_x, cos_y) = (ax.cos(), ay.cos());
        let z = rx * (cos_x - 1.) + ry * (cos_y - 1.);
        let p = 1500. / (1500. - z);
        (cx + rx * ax.sin() * p, cy + ry * ay.sin() * p, p * cos_x.min(cos_y).max(0.))
    }
    pub(super) fn project(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y, _) = self.projected(x, y);
        (x, y)
    }
}

/// Writes the deduplicated ascending boundaries of one axis into `unique` and every raw position's index into
/// `ranks`, in the exact order `sort_unstable + dedup_by(bits)` + `binary_search_by(total_cmp)` produced.
fn rank_axis(values: &[f32], unique: &mut Vec<f32>, order: &mut Vec<u32>, ranks: &mut Vec<u32>) {
    order.clear();
    order.extend(0..values.len() as u32);
    order.sort_unstable_by(|a, b| values[*a as usize].total_cmp(&values[*b as usize]));
    unique.clear();
    unique.reserve(order.len());
    ranks.clear();
    ranks.resize(values.len(), 0);
    let mut previous = None;
    for &position in order.iter() {
        let value = values[position as usize];
        let bits = value.to_bits();
        if previous != Some(bits) {
            unique.push(value);
            previous = Some(bits);
        }
        ranks[position as usize] = (unique.len() - 1) as u32;
    }
}
