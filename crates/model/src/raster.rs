//! The pixels of a bitmap object, in tiles. Versions of a document share the tiles that did
//! not change, so undoing a brush stroke costs only the area it touched.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Side of a tile in pixels.
pub const TILE: u32 = 128;
const BYTES: usize = (TILE * TILE * 4) as usize;

static STAMP: AtomicU64 = AtomicU64::new(1);

/// Straight RGBA pixels.
#[derive(Debug, Clone, Default)]
pub struct Raster {
    width: u32,
    height: u32,
    /// Row by row; `None` is a fully clear tile.
    tiles: Arc<Vec<Option<Arc<Vec<u8>>>>>,
    /// Differs whenever the pixels differ, so that caches know when to rebuild.
    version: u64,
}

impl PartialEq for Raster {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
    }
}

fn across(width: u32) -> u32 {
    width.div_ceil(TILE)
}

impl Raster {
    /// A clear bitmap.
    pub fn new(width: u32, height: u32) -> Self {
        let count = (across(width) * across(height)) as usize;
        Raster {
            width,
            height,
            tiles: Arc::new(vec![None; count]),
            version: STAMP.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// A bitmap holding `rgba`, which must be `width * height * 4` bytes; otherwise it is clear.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Self {
        let mut raster = Raster::new(width, height);
        if rgba.len() as u64 == u64::from(width) * u64::from(height) * 4 {
            raster.update(0, 0, width, height, |x, y, pixel| {
                let at = (y as usize * width as usize + x as usize) * 4;
                pixel.copy_from_slice(&rgba[at..at + 4]);
            });
        }
        raster
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Changes whenever the pixels do.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// One pixel; clear outside the bitmap.
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let tile = &self.tiles[(y / TILE * across(self.width) + x / TILE) as usize];
        let at = ((y % TILE * TILE + x % TILE) * 4) as usize;
        tile.as_ref()
            .map_or([0; 4], |t| [t[at], t[at + 1], t[at + 2], t[at + 3]])
    }

    /// Runs `change` on every pixel of an area, given its position.
    pub fn update(
        &mut self,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
        mut change: impl FnMut(u32, u32, &mut [u8]),
    ) {
        let (x1, y1) = (x1.min(self.width), y1.min(self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let columns = across(self.width);
        let tiles = Arc::make_mut(&mut self.tiles);
        for ty in y0 / TILE..=(y1 - 1) / TILE {
            for tx in x0 / TILE..=(x1 - 1) / TILE {
                let slot = &mut tiles[(ty * columns + tx) as usize];
                let mut data = slot.as_ref().map_or_else(|| vec![0; BYTES], |t| t.to_vec());
                for y in y0.max(ty * TILE)..y1.min((ty + 1) * TILE) {
                    for x in x0.max(tx * TILE)..x1.min((tx + 1) * TILE) {
                        let at = ((y % TILE * TILE + x % TILE) * 4) as usize;
                        change(x, y, &mut data[at..at + 4]);
                    }
                }
                let clear = data.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
                *slot = (!clear).then(|| Arc::new(data));
            }
        }
        self.version = STAMP.fetch_add(1, Ordering::Relaxed);
    }

    /// All pixels, row by row.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = vec![0; self.width as usize * self.height as usize * 4];
        let columns = across(self.width);
        for (i, tile) in self.tiles.iter().enumerate() {
            let Some(tile) = tile else {
                continue;
            };
            let (left, top) = (i as u32 % columns * TILE, i as u32 / columns * TILE);
            let length = TILE.min(self.width - left) as usize * 4;
            for row in 0..TILE.min(self.height - top) {
                let from = (row * TILE * 4) as usize;
                let to = ((top + row) as usize * self.width as usize + left as usize) * 4;
                out[to..to + length].copy_from_slice(&tile[from..from + length]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_survive_the_round_trip_and_copies_are_independent() {
        let rgba: Vec<u8> = (0..300 * 200 * 4).map(|i| (i % 251) as u8).collect();
        let raster = Raster::from_rgba(300, 200, &rgba);
        assert_eq!(raster.to_rgba(), rgba);
        let mut changed = raster.clone();
        changed.update(250, 150, 260, 160, |_, _, p| p.copy_from_slice(&[9; 4]));
        assert_eq!(changed.get(255, 155), [9; 4]);
        assert_ne!(changed, raster);
        assert_eq!(raster.to_rgba(), rgba);
        assert_eq!(Raster::new(10, 10).get(5, 5), [0; 4]);
    }
}
