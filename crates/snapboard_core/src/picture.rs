//! Anh chup va anh clipboard: PNG <-> khung nen theo o <-> DIB cua Windows.
//!
//! Moi viec deu chay tung dai dong. Mot anh 4K tho nang 33 MB nen khong ham nao o day dung ca anh trong bo nho.

use crate::tiles::{TILE, TileFrame, TileWriter};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Cursor, Seek, Write};

const WHITE: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Anh nho de hien trong danh sach, diem anh 0xFFRRGGBB.
#[derive(Debug, Clone, PartialEq)]
pub struct Small {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

// ---- Ghi PNG ----

/// `fill(y, dai)` do diem anh cua cac dong `y..` vao dai; moi lan nhieu nhat TILE dong.
pub fn write_png(
    out: impl Write,
    width: u32,
    height: u32,
    mut fill: impl FnMut(u32, &mut [u32]) -> Result<()>,
) -> Result<()> {
    ensure!(width > 0 && height > 0, "Ảnh rỗng");
    let mut encoder = png::Encoder::new(out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer()?;
    let mut band = vec![WHITE; (width * TILE.min(height)) as usize];
    let mut line = vec![0u8; width as usize * 3];
    for y in (0..height).step_by(TILE as usize) {
        let pixels = &mut band[..(width * TILE.min(height - y)) as usize];
        fill(y, pixels)?;
        for row in pixels.chunks_exact(width as usize) {
            for (rgb, pixel) in line.as_chunks_mut::<3>().0.iter_mut().zip(row) {
                let [b, g, r, _] = pixel.to_le_bytes();
                *rgb = [r, g, b];
            }
            stream.write_all(&line)?;
        }
    }
    stream.finish()?;
    Ok(writer.finish()?)
}

pub fn write_frame(out: impl Write, frame: &TileFrame, rect: Rect) -> Result<()> {
    let inside = rect.width > 0
        && rect.height > 0
        && rect.x.checked_add(rect.width).is_some_and(|r| r <= frame.width)
        && rect.y.checked_add(rect.height).is_some_and(|b| b <= frame.height);
    ensure!(inside, "Vùng chụp nằm ngoài màn hình");
    write_png(out, rect.width, rect.height, |y, band| {
        frame.read(rect.x as i32, (rect.y + y) as i32, rect.width, band);
        Ok(())
    })
}

pub fn write_small(out: impl Write, image: &Small) -> Result<()> {
    write_png(out, image.width, image.height, |y, band| {
        let start = (y * image.width) as usize;
        band.copy_from_slice(&image.pixels[start..start + band.len()]);
        Ok(())
    })
}

// ---- Doc PNG ----

pub struct PngSource<R: BufRead + Seek> {
    reader: png::Reader<R>,
    pub width: u32,
    pub height: u32,
}

impl<R: BufRead + Seek> PngSource<R> {
    pub fn open(source: R) -> Result<Self> {
        let mut decoder = png::Decoder::new(source);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let reader = decoder.read_info().context("Ảnh PNG bị hỏng")?;
        let (width, height) = reader.info().size();
        Ok(Self { reader, width, height })
    }

    /// Tung dong tu tren xuong; vung trong suot thanh trang.
    pub fn rows(mut self, mut each: impl FnMut(&[u32]) -> Result<()>) -> Result<()> {
        let samples = self.reader.output_color_type().0.samples();
        let mut row = vec![WHITE; self.width as usize];
        let mut convert = |bytes: &[u8]| {
            for (pixel, s) in row.iter_mut().zip(bytes.chunks_exact(samples)) {
                *pixel = match *s {
                    [v] => u32::from_le_bytes([v, v, v, 255]),
                    [v, a] => over_white(v, v, v, a),
                    [r, g, b] => u32::from_le_bytes([b, g, r, 255]),
                    [r, g, b, a, ..] => over_white(r, g, b, a),
                    [] => WHITE,
                };
            }
            each(&row)
        };
        if self.reader.info().interlaced {
            // Kieu xen ke khong co dong hoan chinh cho toi khi doc het; hiem gap nen chap nhan dung ca anh.
            let mut whole = vec![0; self.reader.output_buffer_size().context("Ảnh quá lớn")?];
            let info = self.reader.next_frame(&mut whole)?;
            return whole[..info.buffer_size()].chunks_exact(info.line_size).try_for_each(convert);
        }
        let mut count = 0;
        while let Some(line) = self.reader.next_row()? {
            convert(line.data())?;
            count += 1;
        }
        ensure!(count == self.height, "Ảnh PNG thiếu dòng");
        Ok(())
    }

    pub fn into_frame(self) -> Result<TileFrame> {
        let mut writer = TileWriter::new(self.width, self.height);
        self.rows(|row| {
            writer.push(row.iter().copied());
            Ok(())
        })?;
        writer.finish()
    }

    /// Thu nho cho vua khung `max`, giu ti le; anh nho hon thi giu nguyen co.
    pub fn into_small(self, max_width: u32, max_height: u32) -> Result<Small> {
        let ratio = (max_width as f64 / self.width as f64).min(max_height as f64 / self.height as f64).min(1.0);
        let fit = |size: u32| ((size as f64 * ratio).round() as u32).max(1);
        let mut shrink = Shrink::new((self.width, self.height), (fit(self.width), fit(self.height)));
        let mut small = Small { width: shrink.to.0, height: shrink.to.1, pixels: Vec::new() };
        self.rows(|row| {
            shrink.push(row, |line| small.pixels.extend_from_slice(line));
            Ok(())
        })?;
        Ok(small)
    }
}

fn over_white(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let mix = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
    u32::from_le_bytes([mix(b), mix(g), mix(r), 255])
}

pub fn png_size(png: &[u8]) -> Result<(u32, u32)> {
    let source = PngSource::open(Cursor::new(png))?;
    Ok((source.width, source.height))
}

// ---- Thu nho ----

/// Trung binh theo dien tich, nhan tung dong nguon va nha ra tung dong dich.
pub struct Shrink {
    pub to: (u32, u32),
    from: (u32, u32),
    y: u32,
    line: Vec<[f32; 3]>,
    sums: Vec<[f32; 3]>,
    out: Vec<u32>,
}

impl Shrink {
    pub fn new(from: (u32, u32), to: (u32, u32)) -> Self {
        let blank = vec![[0.0; 3]; to.0 as usize];
        Self { to, from, y: 0, line: blank.clone(), sums: blank, out: vec![WHITE; to.0 as usize] }
    }

    pub fn push(&mut self, row: &[u32], mut emit: impl FnMut(&[u32])) {
        self.line.fill([0.0; 3]);
        for (x, pixel) in row.iter().enumerate() {
            let [b, g, r, _] = pixel.to_le_bytes().map(f32::from);
            let (bin, first, rest) = share(x as u32, self.from.0, self.to.0);
            add(&mut self.line[bin], [b, g, r], first);
            if rest > 0.0 {
                add(&mut self.line[bin + 1], [b, g, r], rest);
            }
        }
        let (bin, first, rest) = share(self.y, self.from.1, self.to.1);
        for (sum, value) in self.sums.iter_mut().zip(&self.line) {
            add(sum, *value, first);
        }
        self.y += 1;
        // Dong dich xong khi dong nguon ke tiep roi han sang o sau.
        let (next, ..) = share(self.y, self.from.1, self.to.1);
        if next > bin || self.y == self.from.1 {
            for (pixel, sum) in self.out.iter_mut().zip(&self.sums) {
                let [b, g, r] = sum.map(|v| (v + 0.5).min(255.0) as u8);
                *pixel = u32::from_le_bytes([b, g, r, 255]);
            }
            emit(&self.out);
            self.sums.fill([0.0; 3]);
            for (sum, value) in self.sums.iter_mut().zip(&self.line) {
                add(sum, *value, rest);
            }
        }
    }
}

fn add(sum: &mut [f32; 3], value: [f32; 3], weight: f32) {
    for (s, v) in sum.iter_mut().zip(value) {
        *s += v * weight;
    }
}

/// Diem nguon `at` phu len o dich nao: (o dau, phan trong o dau, phan tran sang o sau).
fn share(at: u32, from: u32, to: u32) -> (usize, f32, f32) {
    let (start, end) = (at as u64 * to as u64, (at as u64 + 1) * to as u64);
    let bin = start / from as u64;
    let edge = (bin + 1) * from as u64;
    let unit = |part: u64| part as f32 / from as f32;
    (bin as usize, unit(end.min(edge) - start), unit(end.saturating_sub(edge)))
}

/// Trung binh mau tren luoi `columns` x `rows` o cua mot vung: dung cho net che mo.
pub fn pixelate(frame: &TileFrame, x: i32, y: i32, width: u32, height: u32, columns: u32, rows: u32) -> Small {
    let mut shrink = Shrink::new((width, height), (columns, rows));
    let mut small = Small { width: columns, height: rows, pixels: Vec::new() };
    let mut band = vec![WHITE; (width * TILE.min(height)) as usize];
    for top in (0..height).step_by(TILE as usize) {
        let pixels = &mut band[..(width * TILE.min(height - top)) as usize];
        pixels.fill(WHITE);
        frame.read(x, y + top as i32, width, pixels);
        for row in pixels.chunks_exact(width as usize) {
            shrink.push(row, |line| small.pixels.extend_from_slice(line));
        }
    }
    small
}

/// Ban thu nho cua ca khung, de xem anh to hon man hinh.
pub fn shrink_frame(frame: &TileFrame, width: u32, height: u32) -> Result<TileFrame> {
    let mut shrink = Shrink::new((frame.width, frame.height), (width, height));
    let mut writer = TileWriter::new(width, height);
    let mut row = vec![WHITE; (frame.width * TILE) as usize];
    for y in (0..frame.height).step_by(TILE as usize) {
        let band = &mut row[..(frame.width * TILE.min(frame.height - y)) as usize];
        frame.read(0, y as i32, frame.width, band);
        for line in band.chunks_exact(frame.width as usize) {
            shrink.push(line, |out| writer.push(out.iter().copied()));
        }
    }
    writer.finish()
}

// ---- DIB ----

const DIB_HEADER: usize = 40;

pub fn dib_size(width: u32, height: u32) -> usize {
    DIB_HEADER + (width as usize * 3).next_multiple_of(4) * height as usize
}

/// CF_DIB 24 bit, dong duoi cung truoc: dang moi phan mem Windows deu doc duoc. `out` dai dung `dib_size`.
pub fn png_into_dib<R: BufRead + Seek>(png: PngSource<R>, out: &mut [u8]) -> Result<()> {
    let (width, height) = (png.width, png.height);
    ensure!(out.len() == dib_size(width, height), "Sai cỡ vùng nhớ ảnh");
    let (header, body) = out.split_at_mut(DIB_HEADER);
    header.fill(0);
    header[0..4].copy_from_slice(&(DIB_HEADER as u32).to_le_bytes());
    header[4..8].copy_from_slice(&width.to_le_bytes());
    header[8..12].copy_from_slice(&height.to_le_bytes());
    header[12..14].copy_from_slice(&1u16.to_le_bytes());
    header[14..16].copy_from_slice(&24u16.to_le_bytes());
    header[20..24].copy_from_slice(&(body.len() as u32).to_le_bytes());
    let mut lines = body.rchunks_exact_mut((width as usize * 3).next_multiple_of(4));
    png.rows(|row| {
        let line = lines.next().context("Ảnh PNG thừa dòng")?;
        let (pixels, padding) = line.split_at_mut(row.len() * 3);
        for (bgr, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().zip(row) {
            let [b, g, r, _] = pixel.to_le_bytes();
            *bgr = [b, g, r];
        }
        padding.fill(0);
        Ok(())
    })
}

/// Doc thang tu vung nho clipboard sang khung nen. Kenh alpha cua DIB moi app hieu mot kieu nen coi la duc.
pub fn dib_to_frame(dib: &[u8]) -> Result<TileFrame> {
    match plain_dib(dib) {
        Some(plain) => TileFrame::build(plain.width, plain.height, |y, out| {
            for (i, row) in out.chunks_exact_mut(plain.width as usize).enumerate() {
                let line = y as usize + i;
                let line = if plain.bottom_up { plain.height as usize - 1 - line } else { line };
                let bytes = &plain.pixels[line * plain.stride..];
                if plain.bytes == 4 {
                    for (pixel, s) in row.iter_mut().zip(bytes.as_chunks::<4>().0) {
                        *pixel = u32::from_le_bytes(*s);
                    }
                } else {
                    for (pixel, [b, g, r]) in row.iter_mut().zip(bytes.as_chunks::<3>().0) {
                        *pixel = u32::from_le_bytes([*b, *g, *r, 255]);
                    }
                }
            }
            Ok(())
        }),
        None => unusual_dib(dib),
    }
}

struct PlainDib<'a> {
    width: u32,
    height: u32,
    bottom_up: bool,
    bytes: usize,
    stride: usize,
    pixels: &'a [u8],
}

/// 24 va 32 bit thu tu BGR: gan nhu moi anh tren clipboard. None: de bo giai ma day du lo.
fn plain_dib(dib: &[u8]) -> Option<PlainDib<'_>> {
    let int = |at: usize| Some(i32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let (header, width, height) = (int(0)? as usize, int(4)?, int(8)?);
    let (bits, compression, colors) = (int(12)? >> 16, int(16)?, int(32)? as usize);
    let bytes = match (bits, compression) {
        (24, 0) => 3,
        (32, 0) => 4,
        (32, 3) if (int(40)?, int(44)?, int(48)?) == (0xFF0000, 0xFF00, 0xFF) => 4,
        _ => return None,
    };
    if width <= 0 || height == 0 || height == i32::MIN || header < DIB_HEADER || colors > 256 {
        return None;
    }
    // Header doi cu dai 40 byte thi ba mat na mau nam sau header.
    let masks = if compression == 3 && header == DIB_HEADER { 12 } else { 0 };
    let stride = (width as usize * bytes).next_multiple_of(4);
    let pixels = dib.get(header + masks + colors * 4..)?;
    (pixels.len() >= stride.checked_mul(height.unsigned_abs() as usize)?).then_some(PlainDib {
        width: width as u32,
        height: height.unsigned_abs(),
        bottom_up: height > 0,
        bytes,
        stride,
        pixels,
    })
}

fn unusual_dib(dib: &[u8]) -> Result<TileFrame> {
    use image::codecs::bmp::BmpDecoder;
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(dib)).context("Không đọc được ảnh trong clipboard")?;
    let image = image::DynamicImage::from_decoder(decoder)?.to_rgb8();
    if image.width() == 0 || image.height() == 0 {
        bail!("Ảnh rỗng");
    }
    let mut writer = TileWriter::new(image.width(), image.height());
    for row in image.rows() {
        writer.push(row.map(|p| u32::from_le_bytes([p[2], p[1], p[0], 255])));
    }
    writer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(r: u8, g: u8, b: u8) -> u32 {
        u32::from_le_bytes([b, g, r, 255])
    }

    fn sample(width: u32, height: u32) -> TileFrame {
        TileFrame::build(width, height, |y, out| {
            for (i, p) in out.iter_mut().enumerate() {
                let (x, y) = (i as u32 % width, y + i as u32 / width);
                *p = pixel(x as u8, y as u8, (x * y) as u8);
            }
            Ok(())
        })
        .unwrap()
    }

    fn all(frame: &TileFrame) -> Vec<u32> {
        let mut out = vec![0; (frame.width * frame.height) as usize];
        frame.read(0, 0, frame.width, &mut out);
        out
    }

    fn png(frame: &TileFrame, rect: Rect) -> Vec<u8> {
        let mut out = Vec::new();
        write_frame(&mut out, frame, rect).unwrap();
        out
    }

    fn whole(frame: &TileFrame) -> Vec<u8> {
        png(frame, Rect { x: 0, y: 0, width: frame.width, height: frame.height })
    }

    fn open(png: &[u8]) -> PngSource<Cursor<&[u8]>> {
        PngSource::open(Cursor::new(png)).unwrap()
    }

    #[test]
    fn cat_vung_ra_png_dung_diem_anh() {
        let frame = sample(300, 290);
        let rect = Rect { x: 17, y: 120, width: 140, height: 150 };
        let bytes = png(&frame, rect);
        assert_eq!(png_size(&bytes).unwrap(), (140, 150));
        let mut expected = vec![0; 140 * 150];
        frame.read(17, 120, 140, &mut expected);
        assert!(all(&open(&bytes).into_frame().unwrap()) == expected);
    }

    #[test]
    fn vung_ngoai_man_hinh_thi_bao_loi() {
        let frame = sample(4, 2);
        for (x, y, width, height) in [(4, 0, 2, 1), (0, 0, 0, 1), (u32::MAX, 0, 2, 1)] {
            assert!(write_frame(Vec::new(), &frame, Rect { x, y, width, height }).is_err());
        }
    }

    #[test]
    fn anh_qua_clipboard_roi_ve_van_nguyen() {
        for (width, height) in [(5, 3), (200, 130)] {
            let frame = sample(width, height);
            let bytes = whole(&frame);
            let mut dib = vec![1; dib_size(width, height)];
            png_into_dib(open(&bytes), &mut dib).unwrap();
            assert!(all(&dib_to_frame(&dib).unwrap()) == all(&frame), "{width}x{height}");
            // Bo giai ma day du phai hieu DIB cua minh y het: bang chung header dung chuan.
            assert!(all(&unusual_dib(&dib).unwrap()) == all(&frame));
        }
    }

    #[test]
    fn dib_32_bit_dong_tren_truoc_va_co_mat_na() {
        let mut dib = Vec::new();
        for value in [40, 2, -2i32, 32 << 16 | 1, 3, 0, 0, 0, 0, 0, 0xFF0000, 0xFF00, 0xFF] {
            dib.extend(value.to_le_bytes());
        }
        dib.extend([1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0]);
        let got = all(&dib_to_frame(&dib).unwrap());
        assert_eq!(got, [pixel(3, 2, 1), pixel(6, 5, 4), pixel(9, 8, 7), pixel(12, 11, 10)]);
        assert!(dib_to_frame(&dib[..60]).is_err(), "thieu du lieu thi bao loi, khong doc lo");
    }

    #[test]
    fn png_trong_suot_thanh_nen_trang() {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 0, 0, 0, 255]).unwrap();
        assert_eq!(all(&open(&bytes).into_frame().unwrap()), [WHITE, pixel(0, 0, 0)]);
    }

    #[test]
    fn thu_nho_giu_ti_le_va_mau_trung_binh() {
        let frame = sample(1000, 400);
        let small = open(&whole(&frame)).into_small(420, 420).unwrap();
        assert_eq!((small.width, small.height, small.pixels.len()), (420, 168, 420 * 168));
        let tiny = sample(30, 20);
        assert_eq!(open(&whole(&tiny)).into_small(420, 420).unwrap().pixels, all(&tiny));
        // Nua den nua trang, thu con mot diem thi ra xam giua.
        let half = TileFrame::build(3, 2, |_, out| {
            out.copy_from_slice(&[pixel(0, 0, 0); 6]);
            out[..3].fill(WHITE);
            Ok(())
        });
        let one = pixelate(&half.unwrap(), 0, 0, 3, 2, 1, 1);
        assert_eq!(one.pixels, [pixel(128, 128, 128)]);
    }

    #[test]
    fn thu_nho_ca_khung() {
        let frame = shrink_frame(&sample(700, 500), 210, 150).unwrap();
        assert_eq!((frame.width, frame.height, all(&frame).len()), (210, 150, 210 * 150));
    }

    /// Chay tay: cargo test --release -p snapboard_core -- --ignored --nocapture
    #[test]
    #[ignore = "do toc do"]
    fn do_ghi_png_4k() {
        let frame = sample(3840, 2160);
        let start = std::time::Instant::now();
        let bytes = whole(&frame);
        let wrote = start.elapsed();
        let start = std::time::Instant::now();
        let mut dib = vec![0; dib_size(3840, 2160)];
        png_into_dib(open(&bytes), &mut dib).unwrap();
        println!("PNG {:.1} MB ghi {wrote:?}, doc ra DIB {:?}", bytes.len() as f64 / 1e6, start.elapsed());
    }
}
