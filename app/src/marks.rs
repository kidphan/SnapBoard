//! Net ghi chu. Toa do tinh bang diem anh cua anh goc, nen man hinh va file luu ra giong het nhau.
//! Dang JSON giu nguyen tu ban giao dien web, anh cu van mo ra sua tiep duoc.

use crate::canvas::{Area, Canvas, Font, Ink, circle, polygon, rounded, text_size};
use anyhow::Result;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use snapboard_core::picture::{Rect, Small, pixelate, write_png};
use snapboard_core::tiles::TileFrame;
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Graphics::Gdi::{DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER};

/// Ten, mau, mau chu nam tren nen mau do.
pub const COLORS: [(&str, u32, u32); 5] = [
    ("Đỏ", 0xE11D48, 0xFFFFFF),
    ("Vàng", 0xFBBF24, 0x1C1917),
    ("Xanh lá", 0x15803D, 0xFFFFFF),
    ("Xanh dương", 0x2563EB, 0xFFFFFF),
    ("Đen", 0x18181B, 0xFFFFFF),
];
const LINE: [f32; 3] = [3.0, 5.0, 8.0];
const FONT: [f32; 3] = [14.0, 18.0, 26.0];
const RADIUS: [f32; 3] = [12.0, 15.0, 21.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Shape {
    Arrow { x2: f32, y2: f32 },
    Box { w: f32, h: f32 },
    Blur { w: f32, h: f32 },
    Text { text: String },
    Step,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    #[serde(flatten)]
    pub shape: Shape,
    pub x: f32,
    pub y: f32,
    #[serde(serialize_with = "write_color", deserialize_with = "read_color")]
    pub color: u32,
    pub size: u8,
    /// So diem anh goc ung voi mot diem giao dien luc ve.
    pub unit: f32,
}

fn write_color<S: Serializer>(color: &u32, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(&format!("#{color:06x}"))
}

fn read_color<'de, D: Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
    let text = String::deserialize(input)?;
    u32::from_str_radix(text.trim_start_matches('#'), 16).map_err(serde::de::Error::custom)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Anh goc dat o dau, phong bao nhieu tren cua so.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

impl View {
    pub const PLAIN: Self = Self { x: 0.0, y: 0.0, scale: 1.0 };

    pub fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.y + y * self.scale)
    }
    pub fn image(&self, x: i32, y: i32) -> (f32, f32) {
        ((x as f32 - self.x) / self.scale, (y as f32 - self.y) / self.scale)
    }
    pub fn bounds(&self, b: Bounds) -> Bounds {
        let (x, y) = self.point(b.x, b.y);
        Bounds { x, y, w: b.w * self.scale, h: b.h * self.scale }
    }
}

impl Bounds {
    pub fn area(&self) -> Area {
        let (x, y) = (self.x.floor() as i32, self.y.floor() as i32);
        Area::new(x, y, (self.x + self.w).ceil() as i32 - x, (self.y + self.h).ceil() as i32 - y)
    }
}

impl Mark {
    fn pick(&self, table: [f32; 3]) -> f32 {
        table[(self.size.clamp(1, 3) - 1) as usize] * self.unit
    }
    fn line(&self) -> f32 {
        self.pick(LINE)
    }
    pub fn font_px(&self) -> f32 {
        self.pick(FONT)
    }
    pub fn ink(&self) -> u32 {
        COLORS.iter().find(|c| c.1 == self.color).map_or(0xFFFFFF, |c| c.2)
    }

    pub fn bounds(&self) -> Bounds {
        let (x, y) = (self.x, self.y);
        match &self.shape {
            Shape::Arrow { x2, y2 } => {
                let pad = self.line() * 2.0;
                Bounds { x: x.min(*x2) - pad, y: y.min(*y2) - pad, w: (x2 - x).abs() + pad * 2.0, h: (y2 - y).abs() + pad * 2.0 }
            }
            Shape::Step => {
                let r = self.pick(RADIUS);
                Bounds { x: x - r, y: y - r, w: r * 2.0, h: r * 2.0 }
            }
            Shape::Text { text } => {
                let px = self.font_px();
                let font = photo_font(px);
                let lines = text.split('\n').count() as f32;
                let widest = text.split('\n').map(|l| text_size(l, font).0).max().unwrap_or(0) as f32;
                Bounds { x, y, w: widest.max(px) + px, h: lines * px * 1.35 + px * 0.6 }
            }
            Shape::Box { w, h } | Shape::Blur { w, h } => Bounds { x, y, w: *w, h: *h },
        }
    }

    /// Vung can ve lai: net ve tran ra ngoai `bounds` mot chut.
    pub fn damage(&self, view: View) -> Area {
        let pad = if let Shape::Box { .. } = self.shape { self.line() } else { 0.0 };
        view.bounds(self.bounds()).area().grow(((pad + 4.0 * self.unit) * view.scale).ceil() as i32 + 2)
    }

    /// Nhu `damage` nhung mui ten cheo duoc chia thanh cac o nho doc theo than, khoi ve lai ca hinh chu nhat bao quanh.
    pub fn pieces(&self, view: View) -> Vec<Area> {
        let Shape::Arrow { x2, y2 } = self.shape else { return vec![self.damage(view)] };
        let ((ax, ay), (bx, by)) = (view.point(self.x, self.y), view.point(x2, y2));
        // Dau mui ten rong hon than: 4.2 lan net, cong vien trang.
        let pad = ((self.line() * 2.6 + 4.0 * self.unit) * view.scale).ceil() as i32 + 2;
        let count = ((bx - ax).hypot(by - ay) / 96.0).ceil().max(1.0) as i32;
        let at = |i: i32| {
            let t = i as f32 / count as f32;
            ((ax + (bx - ax) * t) as i32, (ay + (by - ay) * t) as i32)
        };
        (0..count)
            .map(|i| {
                let ((x1, y1), (x2, y2)) = (at(i), at(i + 1));
                Area::new(x1.min(x2), y1.min(y2), (x2 - x1).abs() + 1, (y2 - y1).abs() + 1).grow(pad)
            })
            .collect()
    }

    pub fn hit(&self, x: f32, y: f32, slack: f32) -> bool {
        let b = self.bounds();
        if x < b.x - slack || y < b.y - slack || x > b.x + b.w + slack || y > b.y + b.h + slack {
            return false;
        }
        match self.shape {
            Shape::Arrow { x2, y2 } => {
                let (dx, dy) = (x2 - self.x, y2 - self.y);
                let length = (dx * dx + dy * dy).max(1.0);
                let t = (((x - self.x) * dx + (y - self.y) * dy) / length).clamp(0.0, 1.0);
                (x - self.x - t * dx).hypot(y - self.y - t * dy) <= self.line() * 2.0 + slack
            }
            Shape::Box { .. } => {
                let edge = (x - b.x).min(b.x + b.w - x).min(y - b.y).min(b.y + b.h - y);
                edge <= self.line() + slack
            }
            _ => true,
        }
    }

    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        if let Shape::Arrow { x2, y2 } = &mut self.shape {
            *x2 += dx;
            *y2 += dy;
        }
    }
}

pub fn photo_font(px: f32) -> Font {
    Font { px: px.round() as i32, bold: true, photo: true }
}

// ---- Che mo ----

/// Mau trung binh cua tung o, tinh mot lan cho moi vung. Chi tiet ben duoi mat that chu khong chi nhoe di.
#[derive(Default)]
pub struct Mosaics(RefCell<Vec<([i32; 5], Rc<Small>)>>);

impl Mosaics {
    fn get(&self, frame: &TileFrame, b: Bounds, unit: f32) -> Rc<Small> {
        let (w, h) = (b.w.round().max(1.0), b.h.round().max(1.0));
        let block = (14.0 * unit).max(2.0);
        let key = [b.x.round() as i32, b.y.round() as i32, w as i32, h as i32, block as i32];
        if let Some((_, found)) = self.0.borrow().iter().find(|(k, _)| *k == key) {
            return found.clone();
        }
        let count = |size: f32| ((size / block).round() as u32).clamp(1, size as u32);
        let made = Rc::new(pixelate(frame, key[0], key[1], w as u32, h as u32, count(w), count(h)));
        let mut cache = self.0.borrow_mut();
        // Keo mot vung che sinh ra vung moi lien tuc; giu it thoi.
        if cache.len() >= 24 {
            cache.drain(..12);
        }
        cache.push((key, made.clone()));
        made
    }
}

// ---- Ve ----

/// Che mo truoc roi moi toi cac net khac, de vung che khong phu len mui ten hay chu.
pub fn draw<'a>(
    canvas: &mut Canvas,
    frame: &TileFrame,
    view: View,
    marks: impl Iterator<Item = &'a Mark> + Clone,
    mosaics: &Mosaics,
) {
    for mark in marks.clone() {
        if let Shape::Blur { w, h } = mark.shape
            && w >= 1.0
            && h >= 1.0
            && mark.damage(view).clip(&canvas.area).is_some()
        {
            draw_blur(canvas, &mosaics.get(frame, mark.bounds(), mark.unit), view.bounds(mark.bounds()));
        }
    }
    let mut step = 0;
    for mark in marks {
        step += u32::from(mark.shape == Shape::Step);
        if mark.damage(view).clip(&canvas.area).is_none() {
            continue;
        }
        match &mark.shape {
            Shape::Arrow { x2, y2 } => draw_arrow(canvas, mark, view.point(mark.x, mark.y), view.point(*x2, *y2), view.scale),
            Shape::Box { .. } => {
                let (b, k) = (view.bounds(mark.bounds()), mark.unit * view.scale);
                let path = rounded(b.x, b.y, b.w, b.h, 4.0 * k);
                let width = mark.line() * view.scale;
                canvas.stroke(&path, Ink(0xFFFFFF, 0.95), width + 4.0 * k, None);
                canvas.stroke(&path, mark.color, width, None);
            }
            Shape::Text { text } => draw_text(canvas, mark, text, view),
            Shape::Step => draw_step(canvas, mark, step, view),
            Shape::Blur { .. } => {}
        }
    }
}

fn draw_blur(canvas: &mut Canvas, small: &Small, b: Bounds) {
    let edge = |start: f32, size: f32, i: u32, count: u32| (start + size * i as f32 / count as f32).round() as i32;
    for row in 0..small.height {
        let (top, bottom) = (edge(b.y, b.h, row, small.height), edge(b.y, b.h, row + 1, small.height));
        for column in 0..small.width {
            let (left, right) = (edge(b.x, b.w, column, small.width), edge(b.x, b.w, column + 1, small.width));
            let color = small.pixels[(row * small.width + column) as usize];
            canvas.fill_area(Area::new(left, top, right - left, bottom - top), color & 0xFF_FFFF);
        }
    }
}

fn draw_arrow(canvas: &mut Canvas, mark: &Mark, (x, y): (f32, f32), (x2, y2): (f32, f32), scale: f32) {
    let (length, width) = ((x2 - x).hypot(y2 - y), mark.line() * scale);
    if length < 1.0 {
        return;
    }
    let (cos, sin) = ((x2 - x) / length, (y2 - y) / length);
    let head = (width * 4.2).min(length * 0.7);
    let at = |along: f32, across: f32| (x2 - cos * along - sin * across, y2 - sin * along + cos * across);
    let side = head * 0.52;
    let shaft = polygon(&[(x, y), at(head * 0.8, 0.0)], false);
    let tip = polygon(&[(x2, y2), at(head, side), at(head * 0.78, 0.0), at(head, -side)], true);
    for (ink, extra) in [(Ink(0xFFFFFF, 0.95), 4.0 * mark.unit * scale), (mark.color.into(), 0.0)] {
        if let Some(shaft) = &shaft {
            canvas.stroke(shaft, ink, width + extra, None);
        }
        if let Some(tip) = &tip {
            canvas.stroke(tip, ink, width * 0.4 + extra, None);
            canvas.fill(tip, ink);
        }
    }
}

fn draw_text(canvas: &mut Canvas, mark: &Mark, text: &str, view: View) {
    let (b, px) = (view.bounds(mark.bounds()), mark.font_px() * view.scale);
    canvas.fill(&rounded(b.x, b.y, b.w, b.h, 6.0 * mark.unit * view.scale), mark.color);
    for (i, line) in text.split('\n').enumerate() {
        let top = b.y + px * 0.3 + i as f32 * px * 1.35;
        let area = Area::new((b.x + px * 0.5).round() as i32, top.round() as i32, b.w.ceil() as i32, (px * 1.35).round() as i32);
        canvas.text(line, area, photo_font(px), mark.ink(), DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
    }
}

fn draw_step(canvas: &mut Canvas, mark: &Mark, number: u32, view: View) {
    let ((x, y), r) = (view.point(mark.x, mark.y), mark.pick(RADIUS) * view.scale);
    let path = circle(x, y, r);
    canvas.fill(&path, mark.color);
    canvas.stroke(&path, 0xFFFFFF, 2.0 * mark.unit * view.scale, None);
    let area = Area::new((x - r).round() as i32, (y - r).round() as i32, (r * 2.0).round() as i32, (r * 2.0).round() as i32);
    let font = photo_font(r * if number > 9 { 1.0 } else { 1.2 });
    canvas.text(&number.to_string(), area, font, mark.ink(), DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
}

/// Anh da ghi chu ra PNG, tung dai mot. Net ve tinh theo toa do cua khung, `crop` la phan duoc luu.
pub fn write_marked(out: impl std::io::Write, frame: &TileFrame, crop: Rect, marks: &[Mark]) -> Result<()> {
    let mosaics = Mosaics::default();
    write_png(out, crop.width, crop.height, |y, band| {
        let rows = band.len() as u32 / crop.width;
        let mut canvas = Canvas::new(Area::new(crop.x as i32, (crop.y + y) as i32, crop.width as i32, rows as i32))?;
        frame.read(canvas.area.x, canvas.area.y, crop.width, canvas.pixels());
        draw(&mut canvas, frame, View::PLAIN, marks.iter(), &mosaics);
        band.copy_from_slice(canvas.pixels());
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapboard_core::picture::PngSource;

    fn mark(shape: Shape, x: f32, y: f32) -> Mark {
        Mark { shape, x, y, color: 0xE11D48, size: 2, unit: 1.5 }
    }

    /// Ban co trang den 1 diem: che mo dung thi ra xam deu.
    fn board() -> TileFrame {
        TileFrame::build(600, 400, |y, out| {
            for (i, p) in out.iter_mut().enumerate() {
                let (x, y) = (i as u32 % 600, y + i as u32 / 600);
                *p = if (x + y) % 2 == 0 { 0xFFFF_FFFF } else { 0xFF00_0000 };
            }
            Ok(())
        })
        .unwrap()
    }

    #[test]
    fn doc_duoc_net_ve_cua_ban_web_cu() {
        let old = r##"[{"type":"arrow","x":10,"y":20.5,"color":"#e11d48","size":2,"unit":1.5,"x2":100,"y2":90},
            {"type":"blur","x":1,"y":2,"color":"#e11d48","size":2,"unit":1.5,"w":30,"h":40},
            {"type":"step","x":5,"y":6,"color":"#fbbf24","size":3,"unit":1},
            {"type":"text","text":"Gọi lại\nkhách","x":5,"y":6,"color":"#18181b","size":1,"unit":1}]"##;
        let marks: Vec<Mark> = serde_json::from_str(old).unwrap();
        assert_eq!(marks[0].shape, Shape::Arrow { x2: 100.0, y2: 90.0 });
        assert_eq!((marks[2].color, marks[2].ink()), (0xFBBF24, 0x1C1917));
        let again: Vec<Mark> = serde_json::from_str(&serde_json::to_string(&marks).unwrap()).unwrap();
        assert_eq!(again, marks);
    }

    #[test]
    fn luu_ra_file_dung_mau_va_che_mo_that() {
        let marks = [mark(Shape::Blur { w: 120.0, h: 84.0 }, 200.0, 100.0), mark(Shape::Step, 420.0, 200.0)];
        let mut png = Vec::new();
        write_marked(&mut png, &board(), Rect { x: 100, y: 50, width: 400, height: 300 }, &marks).unwrap();
        let saved = PngSource::open(std::io::Cursor::new(&png[..])).unwrap().into_frame().unwrap();
        assert_eq!((saved.width, saved.height), (400, 300));
        let at = |x: i32, y: i32| {
            let mut out = [0u32];
            saved.read(x, y, 1, &mut out);
            out[0] & 0xFF_FFFF
        };
        // Trong vung che khong con phan biet duoc diem trang voi diem den.
        for (x, y) in [(102, 52), (103, 52), (160, 90), (161, 90), (218, 132), (219, 133)] {
            let level = at(x, y) & 0xFF;
            assert!((120..=135).contains(&level), "diem {x},{y} con lo: {level}");
        }
        assert!([0, 0xFFFFFF].contains(&at(60, 52)), "ngoai vung che giu nguyen");
        assert_eq!(at(320 - 12, 150), 0xE11D48, "so buoc nam dung cho");
    }

    #[test]
    fn bam_trung_net_ve() {
        let arrow = mark(Shape::Arrow { x2: 200.0, y2: 0.0 }, 0.0, 0.0);
        assert!(arrow.hit(100.0, 5.0, 2.0) && !arrow.hit(100.0, 40.0, 2.0));
        let frame = mark(Shape::Box { w: 100.0, h: 100.0 }, 0.0, 0.0);
        assert!(frame.hit(2.0, 50.0, 2.0) && !frame.hit(50.0, 50.0, 2.0), "khung chi bat o vien");
    }
}
