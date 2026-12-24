//! Be mat ve: mot DIB vua du cho phan can ve lai, dung xong bo ngay.
//! GDI viet chu, tiny-skia ve net min canh. Toa do luon la toa do cua so, canvas tu tru goc cua no.

use anyhow::{Context, Result};
use snapboard_core::picture::Small;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pattern, PixmapMut, PixmapRef,
    Rect as SkiaRect, SpreadMode, Stroke, StrokeDash, Transform,
};
use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DeleteDC,
    DeleteObject, DrawTextW, GdiFlush, GetTextExtentPoint32W, GetTextFaceW, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::HSTRING;

// ---- Hinh chu nhat ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn grow(&self, by: i32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + by * 2, self.h + by * 2)
    }
    pub fn clip(&self, other: &Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (w, h) = (self.right().min(other.right()) - x, self.bottom().min(other.bottom()) - y);
        (w > 0 && h > 0).then_some(Self::new(x, y, w, h))
    }
    /// O vuong canh `size` nam giua.
    pub fn center(&self, size: i32) -> Self {
        Self::new(self.x + (self.w - size) / 2, self.y + (self.h - size) / 2, size, size)
    }
    /// Phan cua minh khong nam trong `other`, toi da bon manh.
    pub fn minus(&self, other: &Self) -> Vec<Self> {
        let Some(cut) = self.clip(other) else { return vec![*self] };
        let pieces = [
            Self::new(self.x, self.y, self.w, cut.y - self.y),
            Self::new(self.x, cut.bottom(), self.w, self.bottom() - cut.bottom()),
            Self::new(self.x, cut.y, cut.x - self.x, cut.h),
            Self::new(cut.right(), cut.y, self.right() - cut.right(), cut.h),
        ];
        pieces.into_iter().filter(|p| p.w > 0 && p.h > 0).collect()
    }
    /// Bon dai om quanh vien.
    pub fn ring(&self, pad: i32) -> Vec<Self> {
        self.grow(pad).minus(&self.grow(-pad))
    }
    pub fn rect(&self) -> RECT {
        RECT { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Self {
        Self::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}

// ---- Phong chu ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    pub px: i32,
    pub bold: bool,
    /// Chu nam trong anh luu ra file: khong dung ClearType, vien mau cua no se dinh vao anh.
    pub photo: bool,
}

impl Font {
    pub fn ui(px: i32, bold: bool) -> Self {
        Self { px, bold, photo: false }
    }
}

struct Measure {
    dc: HDC,
    fonts: HashMap<Font, HFONT>,
    /// Windows 10 khong co Segoe UI Variable.
    modern: bool,
}

thread_local! {
    static MEASURE: RefCell<Measure> = RefCell::new(unsafe {
        let dc = CreateCompatibleDC(None);
        let probe = make_font(16, "Segoe UI Variable Text", false);
        let old = SelectObject(dc, probe.into());
        let mut face = [0u16; 64];
        let len = GetTextFaceW(dc, Some(&mut face)).max(1) as usize;
        let modern = String::from_utf16_lossy(&face[..len - 1]).starts_with("Segoe UI Variable");
        SelectObject(dc, old);
        let _ = DeleteObject(probe.into());
        Measure { dc, fonts: HashMap::new(), modern }
    });
}

impl Drop for Measure {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            for font in self.fonts.values() {
                let _ = DeleteObject((*font).into());
            }
        }
    }
}

fn make_font(px: i32, face: &str, photo: bool) -> HFONT {
    let quality = if photo { ANTIALIASED_QUALITY } else { CLEARTYPE_QUALITY };
    unsafe {
        CreateFontW(
            -px.max(1), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, quality, 0,
            &HSTRING::from(face),
        )
    }
}

/// Phong chu dung chung cho ca luong, song toi khi luong ket thuc.
pub fn handle(font: Font) -> HFONT {
    MEASURE.with_borrow_mut(|m| {
        // Keo cua so qua nhieu man hinh khac ti le co the sinh nhieu co chu.
        if m.fonts.len() > 48 {
            for old in m.fonts.drain().map(|(_, f)| f) {
                let _ = unsafe { DeleteObject(old.into()) };
            }
        }
        let face = match (m.modern, font.bold) {
            (true, false) => "Segoe UI Variable Text",
            (true, true) => "Segoe UI Variable Text Semibold",
            (false, false) => "Segoe UI",
            (false, true) => "Segoe UI Semibold",
        };
        *m.fonts.entry(font).or_insert_with(|| make_font(font.px, face, font.photo))
    })
}

pub fn text_size(text: &str, font: Font) -> (i32, i32) {
    let handle = handle(font);
    let wide: Vec<u16> = text.encode_utf16().collect();
    MEASURE.with_borrow(|m| unsafe {
        let old = SelectObject(m.dc, handle.into());
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(m.dc, &wide, &mut size);
        SelectObject(m.dc, old);
        (size.cx, size.cy)
    })
}

/// Chieu cao khi xuong dong tu dong trong be rong `width`.
pub fn text_height(text: &str, font: Font, width: i32) -> i32 {
    use windows::Win32::Graphics::Gdi::{DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK};
    // DrawTextW doc ca vung nho sau con tro khi do dai bang 0, nen chuoi rong lam sap app.
    if text.is_empty() {
        return 0;
    }
    let handle = handle(font);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rect = RECT { right: width, ..Default::default() };
    MEASURE.with_borrow(|m| unsafe {
        let old = SelectObject(m.dc, handle.into());
        DrawTextW(m.dc, &mut wide, &mut rect, DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK | DT_EDITCONTROL);
        SelectObject(m.dc, old);
    });
    rect.bottom
}

// ---- Canvas ----

pub struct Canvas {
    pub area: Area,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
}

/// Mau dang 0xRRGGBB kem do duc 0..=1.
#[derive(Clone, Copy)]
pub struct Ink(pub u32, pub f32);

impl From<u32> for Ink {
    fn from(color: u32) -> Self {
        Self(color, 1.0)
    }
}

impl Ink {
    fn paint(self) -> Paint<'static> {
        let [b, g, r, _] = self.0.to_le_bytes();
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        // DIB la BGRA con tiny-skia nghi la RGBA: dao do va xanh ngay tu dau thi moi phep tron van dung.
        paint.set_color(Color::from_rgba8(b, g, r, (self.1.clamp(0.0, 1.0) * 255.0).round() as u8));
        paint
    }
}

fn colorref(color: u32) -> COLORREF {
    let [b, g, r, _] = color.to_le_bytes();
    COLORREF(u32::from_le_bytes([r, g, b, 0]))
}

impl Canvas {
    pub fn new(area: Area) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: area.w.max(1),
                biHeight: -area.h.max(1),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let area = Area::new(area.x, area.y, area.w.max(1), area.h.max(1));
        unsafe {
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).context("Không đủ bộ nhớ để vẽ")?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Ok(Self { area, dc, bitmap, old, bits: bits.cast() })
        }
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.area.w * self.area.h) as usize)
        }
    }

    fn skia(&mut self) -> PixmapMut<'_> {
        let (w, h) = (self.area.w as u32, self.area.h as u32);
        let pixels = self.pixels();
        let bytes = unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast::<u8>(), pixels.len() * 4) };
        PixmapMut::from_bytes(bytes, w, h).expect("co canvas luon hop le")
    }

    fn shift(&self) -> Transform {
        Transform::from_translate(-self.area.x as f32, -self.area.y as f32)
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels().fill(0xFF00_0000 | color);
    }

    pub fn fill_area(&mut self, area: Area, color: u32) {
        let Some(cut) = area.clip(&self.area) else { return };
        let (own, stride) = (self.area, self.area.w as usize);
        let pixels = self.pixels();
        for y in cut.y..cut.bottom() {
            let start = (y - own.y) as usize * stride + (cut.x - own.x) as usize;
            pixels[start..start + cut.w as usize].fill(0xFF00_0000 | color);
        }
    }

    fn each(&mut self, area: Area, change: impl Fn(u32) -> u32) {
        let Some(cut) = area.clip(&self.area) else { return };
        let (own, stride) = (self.area, self.area.w as usize);
        let pixels = self.pixels();
        for y in cut.y..cut.bottom() {
            let start = (y - own.y) as usize * stride + (cut.x - own.x) as usize;
            pixels[start..start + cut.w as usize].iter_mut().for_each(|p| *p = change(*p));
        }
    }

    /// Lam toi mot nua.
    pub fn dim(&mut self, area: Area) {
        self.each(area, |p| p >> 1 & 0x7F_7F7F | 0xFF00_0000);
    }

    pub fn blend(&mut self, area: Area, ink: Ink) {
        let (top, part) = (ink.0.to_le_bytes(), (ink.1 * 256.0) as u32);
        self.each(area, |p| {
            let below = p.to_le_bytes();
            let mix = |i: usize| ((top[i] as u32 * part + below[i] as u32 * (256 - part)) >> 8) as u8;
            u32::from_le_bytes([mix(0), mix(1), mix(2), 255])
        });
    }

    pub fn fill(&mut self, path: &Path, ink: impl Into<Ink>) {
        let shift = self.shift();
        self.skia().fill_path(path, &ink.into().paint(), FillRule::Winding, shift, None);
    }

    pub fn stroke(&mut self, path: &Path, ink: impl Into<Ink>, width: f32, dash: Option<(f32, f32, f32)>) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            dash: dash.and_then(|(on, off, start)| StrokeDash::new(vec![on, off], start)),
            ..Default::default()
        };
        let stroke = if dash.is_some() { Stroke { line_cap: LineCap::Butt, ..stroke } } else { stroke };
        let shift = self.shift();
        self.skia().stroke_path(path, &ink.into().paint(), &stroke, shift, None);
    }

    /// Dat anh nho vao `area`, cat theo duong `shape`.
    pub fn image(&mut self, image: &Small, area: Area, shape: &Path) {
        let bytes = unsafe { std::slice::from_raw_parts(image.pixels.as_ptr().cast::<u8>(), image.pixels.len() * 4) };
        let Some(source) = PixmapRef::from_bytes(bytes, image.width, image.height) else { return };
        let place = Transform::from_translate(area.x as f32, area.y as f32);
        let paint = Paint {
            shader: Pattern::new(source, SpreadMode::Pad, FilterQuality::Nearest, 1.0, place),
            anti_alias: true,
            ..Default::default()
        };
        let shift = self.shift();
        self.skia().fill_path(shape, &paint, FillRule::Winding, shift, None);
    }

    pub fn text(&mut self, text: &str, area: Area, font: Font, color: u32, format: DRAW_TEXT_FORMAT) {
        if text.is_empty() || area.clip(&self.area).is_none() {
            return;
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rect = Area::new(area.x - self.area.x, area.y - self.area.y, area.w, area.h).rect();
        let handle = handle(font);
        unsafe {
            let old = SelectObject(self.dc, handle.into());
            SetTextColor(self.dc, colorref(color));
            DrawTextW(self.dc, &mut wide, &mut rect, format);
            SelectObject(self.dc, old);
        }
    }

    pub fn copy_to(&self, target: HDC) {
        let a = self.area;
        let _ = unsafe { BitBlt(target, a.x, a.y, a.w, a.h, Some(self.dc), 0, 0, SRCCOPY) };
    }

    /// Chep phan giao nhau tu canvas khac, ca hai cung he toa do.
    pub fn copy_from(&mut self, source: &Canvas) {
        let Some(cut) = self.area.clip(&source.area) else { return };
        let (to, from) = (self.area, source.area);
        let _ = unsafe {
            BitBlt(self.dc, cut.x - to.x, cut.y - to.y, cut.w, cut.h, Some(source.dc), cut.x - from.x, cut.y - from.y, SRCCOPY)
        };
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

// ---- Duong net ----

pub fn polygon(points: &[(f32, f32)], close: bool) -> Option<Path> {
    let mut path = PathBuilder::new();
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 { path.move_to(*x, *y) } else { path.line_to(*x, *y) }
    }
    if close {
        path.close();
    }
    path.finish()
}

pub fn circle(x: f32, y: f32, radius: f32) -> Path {
    PathBuilder::from_circle(x, y, radius.max(0.1)).expect("ban kinh duong")
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Path {
    let (w, h) = (w.max(0.1), h.max(0.1));
    let r = radius.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return PathBuilder::from_rect(SkiaRect::from_xywh(x, y, w, h).expect("kich thuoc duong"));
    }
    let (right, bottom, k) = (x + w, y + h, r * 0.447_715);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.cubic_to(right - k, y, right, y + k, right, y + r);
    p.line_to(right, bottom - r);
    p.cubic_to(right, bottom - k, right - k, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.cubic_to(x + k, bottom, x, bottom - k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish().expect("duong khong rong")
}

// ---- Icon ----

/// Khung 24x24. Cu phap SVG rut gon, them `O x y r` la hinh tron.
const ICONS: [(&str, &str); 20] = [
    ("search", "O11 11 7M20 20l-4-4"),
    ("settings", "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4"),
    ("pin", "M9 4h6l-1 6 3 3H7l3-3zM12 13v7"),
    ("trash", "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"),
    ("copy", "M9 9h11v11H9zM5 15H4V4h11v1"),
    ("edit", "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3"),
    ("folder", "M3 6h6l2 2h10v11H3z"),
    ("plus", "M12 5v14M5 12h14"),
    ("back", "M15 6l-6 6 6 6"),
    ("down", "M7 10l5 5 5-5"),
    ("file", "M6 3h8l4 4v14H6zM14 3v4h4"),
    ("text", "M5 6h14M5 11h14M5 16h9"),
    ("paste", "M8 5H5v16h14V5h-3M9 3h6v4H9z"),
    ("undo", "M8 5L4 9l4 4M4 9h10C17.31 9 20 11.69 20 15C20 18.31 17.31 21 14 21h-3"),
    ("redo", "M16 5l4 4-4 4M20 9H10C6.69 9 4 11.69 4 15C4 18.31 6.69 21 10 21h3"),
    ("select", "M6 4l13 7-6 2-2 6z"),
    ("arrow", "M5 19L19 5M10 5h9v9"),
    ("box", "M4 6h16v12H4z"),
    ("letter", "M5 7V5h14v2M12 5v14M9 19h6"),
    ("step", "O12 12 9M10.5 9.5L12.5 8v8"),
];
const CHECKER: [(f32, f32); 5] = [(3.0, 3.0), (15.0, 3.0), (9.0, 9.0), (3.0, 15.0), (15.0, 15.0)];

/// Tra ve duong net va co phai hinh to dac hay khong.
pub fn icon(name: &str, area: Area) -> Option<(Path, bool)> {
    let scale = area.w as f32 / 24.0;
    let (ox, oy) = (area.x as f32, area.y as f32);
    let mut path = PathBuilder::new();
    if name == "blur" {
        for (x, y) in CHECKER {
            path.push_rect(SkiaRect::from_xywh(ox + x * scale, oy + y * scale, 6.0 * scale, 6.0 * scale)?);
        }
        return Some((path.finish()?, true));
    }
    let data = ICONS.iter().find(|(n, _)| *n == name)?.1;
    let (mut x, mut y, mut command) = (0.0, 0.0, 'M');
    let mut numbers = Numbers(data);
    let at = |x: f32, y: f32| (ox + x * scale, oy + y * scale);
    loop {
        if let Some(letter) = numbers.command() {
            command = letter;
            if letter == 'z' {
                path.close();
                continue;
            }
        }
        let Some(first) = numbers.next() else { break };
        let mut more = || numbers.next().unwrap_or(0.0);
        match command {
            'O' => {
                let ((cx, cy), radius) = (at(first, more()), more() * scale);
                path.push_circle(cx, cy, radius);
                continue;
            }
            'C' => {
                let (a, b) = (at(first, more()), at(more(), more()));
                (x, y) = (more(), more());
                let end = at(x, y);
                path.cubic_to(a.0, a.1, b.0, b.1, end.0, end.1);
                continue;
            }
            'H' => x = first,
            'h' => x += first,
            'V' => y = first,
            'v' => y += first,
            'l' => (x, y) = (x + first, y + more()),
            _ => (x, y) = (first, more()),
        }
        let point = at(x, y);
        if command == 'M' { path.move_to(point.0, point.1) } else { path.line_to(point.0, point.1) }
    }
    Some((path.finish()?, false))
}

struct Numbers<'a>(&'a str);

impl Numbers<'_> {
    fn command(&mut self) -> Option<char> {
        self.0 = self.0.trim_start();
        let letter = self.0.chars().next().filter(|c| c.is_ascii_alphabetic())?;
        self.0 = &self.0[1..];
        Some(letter)
    }
}

impl Iterator for Numbers<'_> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.0 = self.0.trim_start();
        let end = self.0.char_indices().skip(1).find(|(_, c)| !c.is_ascii_digit() && *c != '.').map_or(self.0.len(), |(i, _)| i);
        let value = self.0.get(..end)?.parse().ok()?;
        self.0 = &self.0[end..];
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chu_rong_khong_lam_sap() {
        let font = Font::ui(14, false);
        let area = Area::new(0, 0, 40, 20);
        let mut canvas = Canvas::new(area).unwrap();
        canvas.clear(0xFFFFFF);
        canvas.text("", area, font, 0, DRAW_TEXT_FORMAT(0));
        assert!(canvas.pixels().iter().all(|p| *p == 0xFFFF_FFFF));
        assert_eq!((text_height("", font, 40), text_size("", font).0), (0, 0));
    }

    #[test]
    fn moi_icon_deu_doc_duoc_va_nam_trong_khung() {
        for name in ICONS.iter().map(|(n, _)| *n).chain(["blur"]) {
            let (path, _) = icon(name, Area::new(100, 50, 24, 24)).unwrap_or_else(|| panic!("icon {name}"));
            let b = path.bounds();
            assert!(b.left() >= 101.0 && b.top() >= 51.0 && b.right() <= 123.0 && b.bottom() <= 73.0, "{name}: {b:?}");
        }
        assert!(icon("khong_co", Area::new(0, 0, 24, 24)).is_none());
    }

    #[test]
    fn tru_hinh_chu_nhat_khong_thieu_khong_chong() {
        let a = Area::new(0, 0, 10, 10);
        for b in [Area::new(2, 3, 4, 5), Area::new(-5, -5, 8, 30), Area::new(50, 50, 5, 5), a] {
            for y in 0..10 {
                for x in 0..10 {
                    let covered = a.minus(&b).iter().filter(|p| p.has(x, y)).count();
                    assert_eq!(covered, usize::from(!b.has(x, y)), "{b:?} tai {x},{y}");
                }
            }
        }
    }

    #[test]
    fn mau_ve_ra_dung_thu_tu_byte() {
        let mut canvas = Canvas::new(Area::new(100, 200, 20, 20)).unwrap();
        canvas.clear(0xFFFFFF);
        canvas.fill(&rounded(105.0, 205.0, 10.0, 10.0, 0.0), 0xE11D48);
        let pixels = canvas.pixels();
        assert_eq!(pixels[10 * 20 + 10] & 0xFF_FFFF, 0xE11D48);
        assert_eq!(pixels[0] & 0xFF_FFFF, 0xFFFFFF);
    }
}
