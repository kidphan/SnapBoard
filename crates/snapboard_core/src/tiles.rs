//! Khung hinh giu trong bo nho theo tung o 128x128, moi o nen rieng khong mat du lieu.
//!
//! Man 4K tho nang 33 MB. Man hinh lam viec phan lon la nen phang va chu, nen nen theo kieu QOI
//! (lap lai, vua gap, lech it so voi diem truoc) con vai MB, va muon ve cho nao thi chi giai nen dung cac o do.
//! Diem anh la u32 dang 0xFFRRGGBB, tuc BGRA trong bo nho, giong DIB cua Windows.

use anyhow::{Result, ensure};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub const TILE: u32 = 128;
const OPAQUE: u32 = 0xFF00_0000;
/// Nhieu luong hon chi ton them vung dem ma khong nhanh hon bao nhieu.
const MAX_WORKERS: u32 = 4;

pub struct TileFrame {
    pub width: u32,
    pub height: u32,
    tiles: Vec<Place>,
    store: Store,
}

/// Cho cua mot o trong `Store`.
#[derive(Clone, Copy, Default)]
struct Place {
    chunk: u32,
    start: u32,
    len: u32,
}

/// Khoi du lon de Windows cap rieng va thu hoi ngay khi tra. Hang tram manh nho tra ve heap chung
/// thi heap giu lai: do duoc 11 MB van nam trong app sau khi dong lop chup.
const CHUNK: usize = 1 << 20;

#[derive(Default)]
struct Store(Vec<Vec<u8>>);

impl Store {
    fn add(&mut self, bytes: &[u8]) -> Place {
        if self.0.last().is_none_or(|chunk| chunk.capacity() - chunk.len() < bytes.len()) {
            self.0.push(Vec::with_capacity(CHUNK.max(bytes.len())));
        }
        let index = self.0.len() - 1;
        let chunk = &mut self.0[index];
        let start = chunk.len() as u32;
        chunk.extend_from_slice(bytes);
        Place { chunk: index as u32, start, len: bytes.len() as u32 }
    }

    fn get(&self, place: Place) -> &[u8] {
        &self.0[place.chunk as usize][place.start as usize..][..place.len as usize]
    }
}

impl TileFrame {
    /// `read(y, rows)` do diem anh cua cac dong `y..` vao vung dem; goi tu nhieu luong cung luc.
    pub fn build(width: u32, height: u32, read: impl Fn(u32, &mut [u32]) -> Result<()> + Sync) -> Result<Self> {
        ensure!(width > 0 && height > 0, "Ảnh rỗng");
        let bands = height.div_ceil(TILE);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        let next = AtomicU32::new(0);
        let columns = width.div_ceil(TILE) as usize;
        let done = Mutex::new((vec![Place::default(); columns * bands as usize], Store::default()));
        let work = || -> Result<()> {
            let mut buffer = vec![0u32; (width * TILE) as usize];
            loop {
                let band = next.fetch_add(1, Ordering::Relaxed);
                if band >= bands {
                    return Ok(());
                }
                let rows = TILE.min(height - band * TILE);
                let pixels = &mut buffer[..(width * rows) as usize];
                read(band * TILE, pixels)?;
                pack_band(pixels, width, |column, packed| {
                    let mut done = done.lock().unwrap_or_else(|p| p.into_inner());
                    done.0[band as usize * columns + column] = done.1.add(packed);
                });
            }
        };
        std::thread::scope(|scope| {
            let threads: Vec<_> = (1..cores.min(bands).min(MAX_WORKERS)).map(|_| scope.spawn(work)).collect();
            let mut result = work();
            for thread in threads {
                result = result.and(thread.join().unwrap_or_else(|_| anyhow::bail!("Lỗi khi nén ảnh")));
            }
            result
        })?;
        let (tiles, store) = done.into_inner().unwrap_or_else(|p| p.into_inner());
        Ok(Self { width, height, tiles, store })
    }

    /// Chep vung `width` x (do dai `out` / `width`) bat dau tu (x, y). Phan nam ngoai anh giu nguyen.
    pub fn read(&self, x: i32, y: i32, width: u32, out: &mut [u32]) {
        let height = out.len() as i32 / width.max(1) as i32;
        let (x1, y1) = (x.max(0), y.max(0));
        let (x2, y2) = ((x + width as i32).min(self.width as i32), (y + height).min(self.height as i32));
        if x1 >= x2 || y1 >= y2 {
            return;
        }
        let size = TILE as i32;
        let columns = self.width.div_ceil(TILE) as i32;
        let mut pixels = [0u32; (TILE * TILE) as usize];
        for row in y1 / size..=(y2 - 1) / size {
            for column in x1 / size..=(x2 - 1) / size {
                let (left, top) = (column * size, row * size);
                let tile_width = size.min(self.width as i32 - left);
                let (from, to) = (x1.max(left), x2.min(left + tile_width));
                let last = y2.min(top + size);
                // Khong can giai nen qua dong cuoi cung dung toi.
                let needed = ((last - top) * tile_width) as usize;
                unpack(self.store.get(self.tiles[(row * columns + column) as usize]), &mut pixels[..needed]);
                for line in y1.max(top)..last {
                    let source = ((line - top) * tile_width + from - left) as usize;
                    let target = ((line - y) * width as i32 + from - x) as usize;
                    let count = (to - from) as usize;
                    out[target..target + count].copy_from_slice(&pixels[source..source + count]);
                }
            }
        }
    }

    pub fn bytes(&self) -> usize {
        self.tiles.iter().map(|t| t.len as usize + size_of::<Place>()).sum()
    }
}

/// Dung khung tu nguon chi doc duoc lan luot tung dong, vi du file PNG.
pub struct TileWriter {
    frame: TileFrame,
    band: Vec<u32>,
}

impl TileWriter {
    pub fn new(width: u32, height: u32) -> Self {
        let frame = TileFrame { width, height, tiles: Vec::new(), store: Store::default() };
        Self { frame, band: Vec::with_capacity((width * TILE.min(height)) as usize) }
    }

    pub fn push(&mut self, row: impl IntoIterator<Item = u32>) {
        self.band.extend(row);
        if self.band.len() == (self.frame.width * TILE) as usize {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let TileFrame { width, tiles, store, .. } = &mut self.frame;
        pack_band(&self.band, *width, |_, packed| tiles.push(store.add(packed)));
        self.band.clear();
    }

    pub fn finish(mut self) -> Result<TileFrame> {
        if !self.band.is_empty() {
            self.flush();
        }
        let expected = self.frame.width.div_ceil(TILE) * self.frame.height.div_ceil(TILE);
        ensure!(self.frame.tiles.len() == expected as usize, "Ảnh thiếu dòng");
        Ok(self.frame)
    }
}

fn pack_band(pixels: &[u32], width: u32, mut add: impl FnMut(usize, &[u8])) {
    let mut packed = Vec::new();
    for (column, left) in (0..width).step_by(TILE as usize).enumerate() {
        let columns = left as usize..(left + TILE).min(width) as usize;
        packed.clear();
        pack(pixels.chunks_exact(width as usize).flat_map(|row| &row[columns.clone()]), &mut packed);
        add(column, &packed);
    }
}

const DIFF: u8 = 0x40;
const LUMA: u8 = 0x80;
const RUN: u8 = 0xC0;
const FULL: u8 = 0xFE;
const MAX_RUN: u8 = 62;

fn slot(pixel: u32) -> usize {
    let [b, g, r, _] = pixel.to_le_bytes();
    (r as usize * 3 + g as usize * 5 + b as usize * 7) % 64
}

fn pack<'a>(pixels: impl Iterator<Item = &'a u32>, out: &mut Vec<u8>) {
    let (mut seen, mut previous, mut run) = ([0u32; 64], OPAQUE, 0u8);
    for &pixel in pixels {
        let pixel = pixel | OPAQUE;
        if pixel == previous {
            run += 1;
            if run == MAX_RUN {
                out.push(RUN | (run - 1));
                run = 0;
            }
            continue;
        }
        if run > 0 {
            out.push(RUN | (run - 1));
            run = 0;
        }
        let index = slot(pixel);
        if seen[index] == pixel {
            out.push(index as u8);
        } else {
            seen[index] = pixel;
            let ([b, g, r, _], [pb, pg, pr, _]) = (pixel.to_le_bytes(), previous.to_le_bytes());
            let (dr, dg, db) = (r.wrapping_sub(pr), g.wrapping_sub(pg), b.wrapping_sub(pb));
            let near = |d: u8| d.wrapping_add(2);
            let (rg, bg) = (dr.wrapping_sub(dg).wrapping_add(8), db.wrapping_sub(dg).wrapping_add(8));
            if near(dr) < 4 && near(dg) < 4 && near(db) < 4 {
                out.push(DIFF | near(dr) << 4 | near(dg) << 2 | near(db));
            } else if dg.wrapping_add(32) < 64 && rg < 16 && bg < 16 {
                out.extend_from_slice(&[LUMA | dg.wrapping_add(32), rg << 4 | bg]);
            } else {
                out.extend_from_slice(&[FULL, r, g, b]);
            }
        }
        previous = pixel;
    }
    if run > 0 {
        out.push(RUN | (run - 1));
    }
}

fn unpack(packed: &[u8], out: &mut [u32]) {
    let (mut seen, mut pixel, mut bytes, mut at) = ([0u32; 64], OPAQUE, packed.iter().copied(), 0);
    while at < out.len() {
        let Some(tag) = bytes.next() else { return };
        if (RUN..FULL).contains(&tag) {
            let end = (at + (tag & 0x3F) as usize + 1).min(out.len());
            out[at..end].fill(pixel);
            at = end;
            continue;
        }
        if tag < DIFF {
            pixel = seen[tag as usize];
        } else {
            let [b, g, r, _] = pixel.to_le_bytes();
            let (r, g, b) = if tag >= FULL {
                let mut next = || bytes.next().unwrap_or(0);
                (next(), next(), next())
            } else if tag < LUMA {
                let step = |shift: u8| (tag >> shift & 3).wrapping_sub(2);
                (r.wrapping_add(step(4)), g.wrapping_add(step(2)), b.wrapping_add(step(0)))
            } else {
                let (dg, pair) = ((tag & 0x3F).wrapping_sub(32), bytes.next().unwrap_or(0));
                let side = |value: u8| dg.wrapping_add(value).wrapping_sub(8);
                (r.wrapping_add(side(pair >> 4)), g.wrapping_add(dg), b.wrapping_add(side(pair & 15)))
            };
            pixel = u32::from_le_bytes([b, g, r, 255]);
            seen[slot(pixel)] = pixel;
        }
        out[at] = pixel;
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ba kieu noi dung: nen phang co chu, dai mau chuyen dan, nhieu ngau nhien (kho nen nhat).
    fn sample(width: u32, height: u32) -> Vec<u32> {
        let mut noise = 0x1234_5678u32;
        (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                OPAQUE
                    | match y * 3 / height {
                        0 => (x / 7 % 9 == 0 && y % 11 < 7) as u32 * 0x2C2C2C,
                        1 => (x * 255 / width) << 16 | (y * 255 / height) << 8 | 0x40,
                        _ => noise >> 8,
                    }
            })
            .collect()
    }

    fn frame(pixels: &[u32], width: u32, height: u32) -> TileFrame {
        TileFrame::build(width, height, |y, out| {
            let start = (y * width) as usize;
            out.copy_from_slice(&pixels[start..start + out.len()]);
            Ok(())
        })
        .unwrap()
    }

    #[test]
    fn nen_roi_giai_nen_khong_mat_diem_anh_nao() {
        for (width, height) in [(1, 1), (128, 128), (129, 127), (300, 411), (1000, 260)] {
            let pixels = sample(width, height);
            let mut out = vec![0; pixels.len()];
            frame(&pixels, width, height).read(0, 0, width, &mut out);
            assert!(out == pixels, "{width}x{height}");
        }
    }

    #[test]
    fn doc_mot_vung_lech_o_va_tran_ra_ngoai() {
        let (width, height) = (300, 411);
        let pixels = sample(width, height);
        let frame = frame(&pixels, width, height);
        for (x, y, w, h) in [(120, 125, 20, 9), (-5, -7, 40, 30), (290, 400, 50, 50), (0, 255, 300, 2)] {
            let mut out = vec![7; (w * h) as usize];
            frame.read(x, y, w as u32, &mut out);
            for (i, got) in out.iter().enumerate() {
                let (px, py) = (x + i as i32 % w, y + i as i32 / w);
                let inside = px >= 0 && py >= 0 && px < width as i32 && py < height as i32;
                let expected = if inside { pixels[(py * width as i32 + px) as usize] } else { 7 };
                assert_eq!(*got, expected, "vung {x},{y} diem {px},{py}");
            }
        }
    }

    #[test]
    fn ghi_tung_dong_giong_doc_ca_khung() {
        let (width, height) = (200, 300);
        let pixels = sample(width, height);
        let mut writer = TileWriter::new(width, height);
        pixels.chunks(width as usize).for_each(|row| writer.push(row.iter().copied()));
        let written = writer.finish().unwrap();
        let content = |f: &TileFrame| f.tiles.iter().map(|&place| f.store.get(place).to_vec()).collect::<Vec<_>>();
        assert!(content(&written) == content(&frame(&pixels, width, height)));
        assert!(TileWriter::new(5, 5).finish().is_err(), "thieu dong thi phai bao loi");
    }

    /// Chay tay de xem ti le nen va toc do: cargo test --release -p snapboard_core -- --ignored --nocapture
    #[test]
    #[ignore = "do toc do"]
    fn do_nen_man_4k() {
        let (width, height) = (3840, 2160);
        let pixels = sample(width, height);
        let start = std::time::Instant::now();
        let frame = frame(&pixels, width, height);
        let packed = start.elapsed();
        let mut out = vec![0; pixels.len()];
        let start = std::time::Instant::now();
        frame.read(0, 0, width, &mut out);
        println!("33.2 MB -> {:.1} MB, nen {packed:?}, giai nen {:?}", frame.bytes() as f64 / 1e6, start.elapsed());
    }
}
