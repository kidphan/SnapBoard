//! Anh chup va anh clipboard: BGRA <-> PNG <-> DIB cua Windows.

use anyhow::{Context, Result, bail};
use image::codecs::bmp::BmpDecoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

/// Ca man hinh vua chup, BGRA, dong tren cung truoc.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    /// BMP khong nen: WebView giai ma gan nhu tuc thi, nhanh hon PNG nhieu lan o man 2K.
    pub fn to_bmp(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(54 + self.bgra.len());
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&((54 + self.bgra.len()) as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&dib_header(self.width as i32, -(self.height as i32), 32, self.bgra.len()));
        out.extend_from_slice(&self.bgra);
        out
    }

    pub fn crop_png(&self, rect: Rect) -> Result<Vec<u8>> {
        let inside = rect.width > 0
            && rect.height > 0
            && rect.x.checked_add(rect.width).is_some_and(|r| r <= self.width)
            && rect.y.checked_add(rect.height).is_some_and(|b| b <= self.height);
        if !inside {
            bail!("Vùng chụp nằm ngoài màn hình");
        }
        let mut rgb = Vec::with_capacity(rect.width as usize * rect.height as usize * 3);
        for y in rect.y..rect.y + rect.height {
            let start = (y as usize * self.width as usize + rect.x as usize) * 4;
            for px in self.bgra[start..start + rect.width as usize * 4].as_chunks::<4>().0 {
                rgb.extend_from_slice(&[px[2], px[1], px[0]]);
            }
        }
        encode_png(&rgb, rect.width, rect.height, ExtendedColorType::Rgb8)
    }
}

fn encode_png(bytes: &[u8], width: u32, height: u32, color: ExtendedColorType) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(bytes, width, height, color)?;
    Ok(out)
}

fn dib_header(width: i32, height: i32, bits: u16, size: usize) -> [u8; 40] {
    let mut h = [0u8; 40];
    h[0..4].copy_from_slice(&40u32.to_le_bytes());
    h[4..8].copy_from_slice(&width.to_le_bytes());
    h[8..12].copy_from_slice(&height.to_le_bytes());
    h[12..14].copy_from_slice(&1u16.to_le_bytes());
    h[14..16].copy_from_slice(&bits.to_le_bytes());
    h[20..24].copy_from_slice(&(size as u32).to_le_bytes());
    h
}

pub fn png_size(png: &[u8]) -> Result<(u32, u32)> {
    let reader = image::ImageReader::with_format(Cursor::new(png), image::ImageFormat::Png);
    reader.into_dimensions().context("Ảnh PNG bị hỏng")
}

/// CF_DIB 24 bit, dong duoi cung truoc: dang moi phan mem Windows deu doc duoc. Vung trong suot thanh trang.
pub fn png_to_dib(png: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)?.to_rgba8();
    let (w, h) = img.dimensions();
    let stride = (w as usize * 3).next_multiple_of(4);
    let mut out = Vec::with_capacity(40 + stride * h as usize);
    out.extend_from_slice(&dib_header(w as i32, h as i32, 24, stride * h as usize));
    for row in img.rows().rev() {
        let start = out.len();
        for p in row {
            let a = p[3] as u32;
            let over_white = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            out.extend_from_slice(&[over_white(p[2]), over_white(p[1]), over_white(p[0])]);
        }
        out.resize(start + stride, 0);
    }
    Ok(out)
}

pub fn dib_to_png(dib: &[u8]) -> Result<Vec<u8>> {
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(dib)).context("Không đọc được ảnh trong clipboard")?;
    let mut img = DynamicImage::from_decoder(decoder)?.to_rgba8();
    // Nhieu app de kenh alpha bang 0 het; hieu theo nghia den thi anh thanh trong suot.
    if img.pixels().all(|p| p[3] == 0) {
        img.pixels_mut().for_each(|p| p[3] = 255);
    }
    encode_rgba(&img)
}

pub fn encode_rgba(img: &RgbaImage) -> Result<Vec<u8>> {
    encode_png(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
}

pub fn thumbnail(png: &[u8], max: u32) -> Result<Vec<u8>> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)?;
    if img.width() <= max && img.height() <= max {
        return Ok(png.to_vec());
    }
    encode_rgba(&img.thumbnail(max, max).to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Frame {
        // 5x3: chieu ngang le de lo loi dem byte cua DIB.
        let mut bgra = Vec::new();
        for y in 0..3u8 {
            for x in 0..5u8 {
                bgra.extend_from_slice(&[x * 10, y * 20, 200, 255]);
            }
        }
        Frame { width: 5, height: 3, bgra }
    }

    #[test]
    fn cat_dung_vung_va_dung_mau() {
        let png = sample().crop_png(Rect { x: 1, y: 1, width: 3, height: 2 }).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (3, 2));
        assert_eq!(img.get_pixel(0, 0).0, [200, 20, 10, 255]);
        assert_eq!(img.get_pixel(2, 1).0, [200, 40, 30, 255]);
    }

    #[test]
    fn vung_ngoai_man_hinh_thi_bao_loi() {
        for rect in [(4, 0, 2, 1), (0, 0, 0, 1), (u32::MAX, 0, 2, 1)] {
            let (x, y, width, height) = rect;
            assert!(sample().crop_png(Rect { x, y, width, height }).is_err());
        }
    }

    #[test]
    fn bmp_cho_webview_giu_nguyen_diem_anh() {
        let img = image::load_from_memory(&sample().to_bmp()).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (5, 3));
        assert_eq!(&img.get_pixel(4, 2).0[..3], &[200, 40, 40]);
    }

    #[test]
    fn qua_clipboard_roi_ve_khong_doi_mau() {
        let png = sample().crop_png(Rect { x: 0, y: 0, width: 5, height: 3 }).unwrap();
        let back = dib_to_png(&png_to_dib(&png).unwrap()).unwrap();
        let (a, b) = (image::load_from_memory(&png).unwrap(), image::load_from_memory(&back).unwrap());
        assert_eq!(a.to_rgba8(), b.to_rgba8());
    }

    #[test]
    fn dib_32_bit_alpha_rong_van_hien_hinh() {
        let mut dib = dib_header(1, 1, 32, 4).to_vec();
        dib.extend_from_slice(&[1, 2, 3, 0]);
        let img = image::load_from_memory(&dib_to_png(&dib).unwrap()).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0).0, [3, 2, 1, 255]);
    }
}
