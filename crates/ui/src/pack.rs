//! Fits many small pictures into one big one.

/// Free space as rectangles; each placement splits the one it lands in.
pub struct Packer {
    width: u32,
    free: Vec<[u32; 4]>,
    /// How much of the height is used.
    pub height: u32,
}

impl Packer {
    /// A sheet `width` across and as tall as needed, up to `max_height`.
    pub fn new(width: u32, max_height: u32) -> Packer {
        Packer { width, free: vec![[0, 0, width, max_height]], height: 0 }
    }

    /// The top left corner for a `w` by `h` picture. Pack the tallest first.
    pub fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let fits = |f: &[u32; 4]| f[2] >= w && f[3] >= h;
        // As high up as possible, then where it leaves the least over.
        let best = (0..self.free.len())
            .filter(|&i| fits(&self.free[i]))
            .min_by_key(|&i| (self.free[i][1] + h, self.free[i][2] - w))?;
        let [x, y, fw, fh] = self.free.swap_remove(best);
        if fw > w {
            // Beside it, only as tall as it is, unless it opens a new shelf over the full width.
            self.free.push([x + w, y, fw - w, if fw == self.width { h } else { fh.min(h) }]);
        }
        if fh > h {
            self.free.push([x, y + h, if fw == self.width { fw } else { w }, fh - h]);
            if fw != self.width {
                self.free.push([x + w, y + h, fw - w, fh - h]);
            }
        }
        self.free.retain(|f| f[2] > 0 && f[3] > 0);
        self.height = self.height.max(y + h);
        Some((x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_overlaps_and_short_things_stack_beside_tall_ones() {
        let mut p = Packer::new(100, 1000);
        let sizes = [(60, 80), (30, 30), (30, 30), (10, 10), (90, 20), (25, 5), (100, 7)];
        let placed: Vec<_> = sizes.iter().map(|&(w, h)| (p.place(w, h).expect("room"), (w, h))).collect();
        for (i, ((ax, ay), (aw, ah))) in placed.iter().enumerate() {
            assert!(ax + aw <= 100);
            for ((bx, by), (bw, bh)) in &placed[..i] {
                assert!(ax + aw <= *bx || bx + bw <= *ax || ay + ah <= *by || by + bh <= *ay, "{placed:?}");
            }
        }
        assert_eq!(p.height, 107, "the small ones fit beside the first: {placed:?}");
        assert_eq!(p.place(101, 1), None);
    }
}
