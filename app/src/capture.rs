//! Lop phu chup man hinh: khoanh vung -> anh tu luu -> ghi chu -> Copy. Cung lop nay mo lai anh cu de sua tiep.
//!
//! Khong giu ban ve san nao cua man hinh. Moi lan ve chi giai nen dung cac o bi doi: `Look` mo ta nhung gi dang hien,
//! so `Look` cu voi moi de biet cho nao can ve lai.

use crate::canvas::{Area, Canvas, Ink, circle, polygon, rounded, text_size};
use crate::marks::{self, COLORS, Mark, Mosaics, Shape, View, photo_font};
use crate::shell::{on_ui, shell};
use crate::state::App;
use crate::ui::{self, Button, Kind, Scale, Tips, Window, color};
use anyhow::{Context, Result};
use snapboard_core::picture::{Rect, shrink_frame};
use snapboard_core::store::Shot;
use snapboard_core::tiles::{TILE, TileFrame};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DC_BRUSH, GetStockObject, HDC, SetBkColor, SetDCBrushColor, SetTextColor, UpdateWindow,
};
use windows::Win32::UI::Controls::EM_SETMARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_BACK, VK_DELETE, VK_ESCAPE, VK_RETURN, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const SAVE_TIMER: usize = 1;
const WRITER: u16 = 90;
const EMPTY: u32 = 0x1B1B1F;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tool {
    Arrow,
    Box,
    Text,
    Step,
    Blur,
    Select,
}

/// Cong cu, icon, phim, ten.
const TOOLS: [(Tool, &str, char, &str); 6] = [
    (Tool::Arrow, "arrow", 'A', "Mũi tên"),
    (Tool::Box, "box", 'R', "Khung"),
    (Tool::Text, "letter", 'T', "Chữ"),
    (Tool::Step, "step", 'N', "Số bước"),
    (Tool::Blur, "blur", 'B', "Che mờ"),
    (Tool::Select, "select", 'V', "Chọn và dời"),
];

/// But dang cam; nho qua cac lan chup.
#[derive(Debug, Clone, Copy)]
pub struct Pen {
    pub tool: Tool,
    pub color: u32,
    pub size: u8,
}

impl Default for Pen {
    fn default() -> Self {
        Self { tool: Tool::Arrow, color: COLORS[0].1, size: 2 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Select,
    Mark,
    Closing,
}

type Point = (f32, f32);

enum Drag {
    Pick { from: Point, rect: Option<Rect> },
    Handle { index: usize, start: Rect },
    Move { last: Point, before: Vec<Mark>, moved: bool },
    Draw { base: Mark, draft: Option<Mark> },
}

struct Writing {
    mark: Mark,
    /// Net chu cu dang sua lai.
    index: Option<usize>,
}

struct State {
    phase: Phase,
    crop: Option<Rect>,
    marks: Vec<Mark>,
    past: Vec<Vec<Mark>>,
    future: Vec<Vec<Mark>>,
    active: Option<usize>,
    drag: Option<Drag>,
    pointer: Option<(i32, i32)>,
    hint: bool,
    dirty: bool,
    writing: Option<Writing>,
}

/// Moi thu dang hien tren lop phu, toa do cua so.
#[derive(Clone, PartialEq, Default)]
struct Look {
    hole: Option<Area>,
    dim: bool,
    handles: bool,
    cross: Option<(i32, i32)>,
    hint: Option<Area>,
    tag: Option<(Area, String)>,
    dash: Option<Area>,
    marks: Vec<Mark>,
    paper: Option<Mark>,
}

pub struct Capture {
    window: Cell<HWND>,
    writer: Cell<HWND>,
    bar: OnceCell<Rc<Bar>>,
    frame: Arc<TileFrame>,
    /// Ban thu nho khi anh to hon man hinh.
    shown: Option<TileFrame>,
    screen: Area,
    s: Scale,
    view: View,
    reopened: bool,
    mosaics: Mosaics,
    state: RefCell<State>,
    look: RefCell<Look>,
    jobs: Sender<Job>,
}

// ---- Mo va dong ----

impl Capture {
    pub fn select(app: Arc<App>, frame: TileFrame, screen: Area, whole: bool) -> Result<Rc<Self>> {
        let capture = Self::open(app, frame, screen, None, Vec::new())?;
        if whole {
            capture.take_whole();
        }
        capture.present()?;
        Ok(capture)
    }

    pub fn edit(app: Arc<App>, frame: TileFrame, screen: Area, shot: Shot, marks: Vec<Mark>) -> Result<Rc<Self>> {
        let capture = Self::open(app, frame, screen, Some(shot), marks)?;
        capture.show_bar()?;
        capture.note("Đã tự lưu", false);
        capture.present()?;
        Ok(capture)
    }

    fn open(app: Arc<App>, frame: TileFrame, screen: Area, shot: Option<Shot>, marks: Vec<Mark>) -> Result<Rc<Self>> {
        let reopened = shot.is_some();
        let (jobs, inbox) = channel();
        let probe = ui::open(Rc::new(Probe), "", WS_POPUP, WS_EX_TOOLWINDOW, Area::new(screen.x, screen.y, 1, 1), None)?;
        let s = Scale::of(probe);
        let _ = unsafe { DestroyWindow(probe) };
        let size = (frame.width as f32, frame.height as f32);
        let view = if reopened { fit(size, screen, s) } else { View::PLAIN };
        let shown = if view.scale < 1.0 {
            let scaled = |v: f32| ((v * view.scale).round() as u32).max(1);
            Some(shrink_frame(&frame, scaled(size.0), scaled(size.1))?)
        } else {
            None
        };
        let state = State {
            phase: if reopened { Phase::Mark } else { Phase::Select },
            crop: reopened.then_some(Rect { x: 0, y: 0, width: frame.width, height: frame.height }),
            marks,
            past: Vec::new(),
            future: Vec::new(),
            active: None,
            drag: None,
            pointer: None,
            hint: !reopened,
            dirty: false,
            writing: None,
        };
        let frame = Arc::new(frame);
        {
            let frame = frame.clone();
            std::thread::spawn(move || work(&app, &frame, shot, &inbox));
        }
        let capture = Rc::new(Self {
            window: Cell::default(),
            writer: Cell::default(),
            bar: OnceCell::new(),
            frame,
            shown,
            screen,
            s,
            view,
            reopened,
            mosaics: Mosaics::default(),
            state: RefCell::new(state),
            look: RefCell::default(),
            jobs,
        });
        let extended = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let window = ui::open(capture.clone(), "SnapBoard - Chụp", WS_POPUP | WS_CLIPCHILDREN, extended, screen, None)?;
        capture.window.set(window);
        capture.look.replace(capture.look_now());
        Ok(capture)
    }

    /// Ve xong ca khung roi moi hien ra, nen khong nhay man hinh den.
    fn present(&self) -> Result<()> {
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
        let window = self.window.get();
        let cloak = |on: i32| unsafe { DwmSetWindowAttribute(window, DWMWA_CLOAK, (&raw const on).cast(), 4) };
        unsafe {
            let _ = cloak(1);
            let _ = ShowWindow(window, SW_SHOW);
            let _ = UpdateWindow(window);
            let _ = cloak(0);
            let _ = SetForegroundWindow(window);
        }
        ui::focus(window);
        self.place_bar();
        Ok(())
    }

    pub fn destroy(&self) {
        // Thanh cong cu thuoc ve cua so nay nen Windows dong no theo.
        let _ = unsafe { DestroyWindow(self.window.get()) };
    }

    pub fn owns(&self, root: HWND) -> bool {
        root == self.window.get() || self.bar.get().is_some_and(|b| b.window.get() == root)
    }

    fn take_whole(&self) {
        self.take_shot(Rect { x: 0, y: 0, width: self.frame.width, height: self.frame.height });
    }

    fn take_shot(&self, rect: Rect) {
        self.update(|st| {
            st.crop = Some(rect);
            st.phase = Phase::Mark;
            st.hint = false;
        });
        if let Err(error) = self.show_bar() {
            eprintln!("{error:#}");
        }
        self.note("Đang lưu…", false);
        let _ = self.jobs.send(Job::Begin(rect));
    }

    pub fn finish(&self, copy: bool) {
        if self.state.borrow().phase == Phase::Closing {
            return;
        }
        self.commit_text();
        if self.state.borrow().phase == Phase::Select {
            return shell().close_capture();
        }
        self.state.borrow_mut().phase = Phase::Closing;
        self.save();
        let _ = self.jobs.send(Job::Finish { copy });
    }

    /// Luu hay copy hong: o lai de nguoi dung thay loi va thu lai.
    fn stay(&self, error: &str) {
        self.state.borrow_mut().phase = Phase::Mark;
        self.note(error, true);
    }

    // ---- Luu ----

    fn note(&self, text: &str, bad: bool) {
        if let Some(bar) = self.bar.get() {
            bar.note(text, bad);
        }
    }

    fn queue_save(&self) {
        self.state.borrow_mut().dirty = true;
        self.note("Đang lưu…", false);
        unsafe { SetTimer(Some(self.window.get()), SAVE_TIMER, 600, None) };
    }

    fn save(&self) {
        let _ = unsafe { KillTimer(Some(self.window.get()), SAVE_TIMER) };
        let mut st = self.state.borrow_mut();
        if let (true, Some(crop)) = (st.dirty, st.crop) {
            st.dirty = false;
            let _ = self.jobs.send(Job::Save(st.marks.clone(), crop));
        }
    }

    fn saved(&self) {
        if !self.state.borrow().dirty {
            self.note("Đã tự lưu", false);
        }
    }

    // ---- Lich su thao tac ----

    fn change(&self, edit: impl FnOnce(&mut State)) {
        self.update(|st| {
            st.past.push(st.marks.clone());
            st.future.clear();
            edit(st);
        });
        self.queue_save();
        self.sync_bar();
    }

    fn travel(&self, forward: bool) {
        let moved = self.update(|st| {
            let (from, to) = if forward { (&mut st.future, &mut st.past) } else { (&mut st.past, &mut st.future) };
            let Some(marks) = from.pop() else { return false };
            to.push(std::mem::replace(&mut st.marks, marks));
            st.active = None;
            true
        });
        if moved {
            self.queue_save();
            self.sync_bar();
        }
    }

    fn remove_active(&self) {
        if let Some(index) = self.state.borrow().active {
            // Khong giu `borrow` khi goi `change`.
            on_ui(move |shell| {
                if let Some(capture) = shell.capture() {
                    capture.change(|st| {
                        if index < st.marks.len() {
                            st.marks.remove(index);
                        }
                        st.active = None;
                    });
                }
            });
        }
    }

    // ---- Thanh cong cu ----

    fn show_bar(&self) -> Result<()> {
        let bar = Bar::open(self.window.get(), self.s, self.screen)?;
        self.bar.set(bar).ok().context("thanh cong cu da mo")?;
        self.sync_bar();
        self.place_bar();
        Ok(())
    }

    fn sync_bar(&self) {
        let Some(bar) = self.bar.get() else { return };
        let (pen, st) = (shell().pen.get(), self.state.borrow());
        let mark = st.writing.as_ref().map(|w| &w.mark).or(st.active.and_then(|i| st.marks.get(i)));
        let (color, size) = mark.map_or((pen.color, pen.size), |m| (m.color, m.size));
        bar.sync(pen.tool, color, size, !st.past.is_empty(), !st.future.is_empty());
    }

    /// Duoi vung chon; khong du cho thi len tren; van khong du thi nam sat day man hinh.
    fn place_bar(&self) {
        let (Some(bar), Some(hole)) = (self.bar.get(), self.look.borrow().hole) else { return };
        let (gap, edge) = (self.s.px(10.0), self.s.px(8.0));
        let (w, h) = (bar.width, self.s.px(52.0));
        let (below, above) = (hole.bottom() + gap, hole.y - h - gap);
        let y = if below + h <= self.screen.h - edge {
            below
        } else if above >= edge {
            above
        } else {
            self.screen.h - h - edge * 2
        };
        let x = (hole.right() - w).min(self.screen.w - w - edge).max(edge);
        bar.place(self.screen.x + x, self.screen.y + y);
    }

    fn command(&self, id: u16) {
        match id {
            10..20 => self.set_tool(TOOLS[(id - 10) as usize].0),
            20..30 => self.restyle(|color, _| *color = COLORS[(id - 20) as usize].1),
            30..40 => self.restyle(|_, size| *size = (id - 29) as u8),
            40 => self.travel(false),
            41 => self.travel(true),
            42 => self.finish(false),
            43 => self.finish(true),
            _ => {}
        }
    }

    fn set_tool(&self, tool: Tool) {
        self.commit_text();
        shell().pen.set(Pen { tool, ..shell().pen.get() });
        if tool != Tool::Select {
            self.update(|st| st.active = None);
        }
        self.sync_bar();
    }

    /// Doi mau hoac co net: ap cho chu dang go, hoac net dang chon, va nho cho net sau.
    fn restyle(&self, set: impl Fn(&mut u32, &mut u8)) {
        let mut pen = shell().pen.get();
        set(&mut pen.color, &mut pen.size);
        shell().pen.set(pen);
        let active = {
            let st = self.state.borrow();
            st.active.filter(|i| st.marks.get(*i).is_some_and(|m| !matches!(m.shape, Shape::Blur { .. })))
        };
        if self.state.borrow().writing.is_some() {
            self.update(|st| {
                if let Some(w) = &mut st.writing {
                    set(&mut w.mark.color, &mut w.mark.size);
                }
            });
            self.place_writer();
        } else if let Some(index) = active {
            return self.change(|st| {
                let mark = &mut st.marks[index];
                set(&mut mark.color, &mut mark.size);
            });
        }
        self.sync_bar();
    }
}

fn fit(size: Point, screen: Area, s: Scale) -> View {
    // Chua cho cho thanh cong cu o duoi; anh nho giu dung co that.
    let (margin, foot) = (48.0 * s.0, 96.0 * s.0);
    let (w, h) = (screen.w as f32, screen.h as f32);
    let scale = ((w - margin * 2.0) / size.0).min((h - margin - foot) / size.1).min(1.0);
    let x = ((w - size.0 * scale) / 2.0).round();
    let y = (margin + (h - margin - foot - size.1 * scale) / 2.0).round();
    View { x, y, scale }
}

struct Probe;
impl Window for Probe {
    fn message(&self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<isize> {
        None
    }
}

// ---- Luong luu anh ----

enum Job {
    Begin(Rect),
    Recrop { rect: Rect, start: Rect },
    Save(Vec<Mark>, Rect),
    Finish { copy: bool },
}

/// Lam lan luot tung viec, nen ban cu khong bao gio ghi de len ban moi.
fn work(app: &Arc<App>, frame: &TileFrame, shot: Option<Shot>, jobs: &Receiver<Job>) {
    let tell = |act: Box<dyn FnOnce(&Capture) + Send>| {
        on_ui(move |shell| {
            if let Some(capture) = shell.capture() {
                act(&capture);
            }
        })
    };
    let fail = |error: anyhow::Error| {
        eprintln!("{error:#}");
        tell(Box::new(move |c| c.note(&error.to_string(), true)));
    };
    let mut id = shot.map(|s| s.id);
    let mut unsaved: Option<(Vec<Mark>, Rect)> = None;
    let save = |id: &Option<String>, unsaved: &mut Option<(Vec<Mark>, Rect)>| -> Result<()> {
        if let (Some(id), Some((marks, crop))) = (id, &unsaved) {
            app.save_shot(id, frame, *crop, marks)?;
            *unsaved = None;
        }
        Ok(())
    };
    let mut begin_error = None;
    for job in jobs {
        match job {
            Job::Begin(rect) => match app.begin_shot(frame, rect) {
                Ok(shot) => {
                    id = Some(shot.id);
                    tell(Box::new(Capture::saved));
                }
                Err(error) => {
                    begin_error = Some(error.to_string());
                    fail(error);
                }
            },
            Job::Recrop { rect, start } => {
                if let Some(id) = &id
                    && let Err(error) = app.recrop_shot(id, frame, rect)
                {
                    tell(Box::new(move |c| c.update(|st| st.crop = Some(start))));
                    fail(error);
                }
            }
            Job::Save(marks, crop) => {
                unsaved = Some((marks, crop));
                match save(&id, &mut unsaved) {
                    Ok(()) => tell(Box::new(Capture::saved)),
                    Err(error) => fail(error),
                }
            }
            Job::Finish { copy } => {
                let done = save(&id, &mut unsaved).and_then(|()| match (&id, copy) {
                    (Some(id), true) => app.copy_shot(id),
                    (None, true) => anyhow::bail!("{}", begin_error.clone().unwrap_or_default()),
                    _ => Ok(()),
                });
                match done {
                    Ok(()) => return on_ui(|shell| shell.close_capture()),
                    Err(error) => tell(Box::new(move |c| c.stay(&error.to_string()))),
                }
            }
        }
    }
}

// ---- Hien thi ----

impl Capture {
    /// Sua trang thai roi ve lai dung phan khac di.
    fn update<T>(&self, edit: impl FnOnce(&mut State) -> T) -> T {
        let result = edit(&mut self.state.borrow_mut());
        let new = self.look_now();
        let old = self.look.replace(new.clone());
        for area in self.difference(&old, &new) {
            ui::refresh(self.window.get(), Some(area));
        }
        if old.hole != new.hole {
            self.place_bar();
        }
        result
    }

    fn on_screen(&self, rect: Rect) -> Area {
        let ((x1, y1), (x2, y2)) = (
            self.view.point(rect.x as f32, rect.y as f32),
            self.view.point((rect.x + rect.width) as f32, (rect.y + rect.height) as f32),
        );
        let (x, y) = (x1.round() as i32, y1.round() as i32);
        Area::new(x, y, x2.round() as i32 - x, y2.round() as i32 - y)
    }

    fn look_now(&self) -> Look {
        let (st, s) = (self.state.borrow(), self.s);
        let rect = match (&st.drag, st.crop) {
            (Some(Drag::Pick { rect, .. }), _) => *rect,
            (_, crop) => crop,
        };
        let hole = rect.map(|r| self.on_screen(r));
        let mut marks = Vec::new();
        let rewriting = st.writing.as_ref().and_then(|w| w.index);
        if st.crop.is_some() {
            marks.extend(st.marks.iter().enumerate().filter(|(i, _)| Some(*i) != rewriting).map(|(_, m)| m.clone()));
            if let Some(Drag::Draw { draft: Some(draft), .. }) = &st.drag {
                marks.push(draft.clone());
            }
        }
        let tag = rect.zip(hole).map(|(r, hole)| {
            let text = format!("{} × {}", r.width, r.height);
            let width = text_size(&text, s.font(12.0, false)).0 + s.px(16.0);
            let y = if hole.y - s.px(30.0) >= s.px(8.0) { hole.y - s.px(30.0) } else { hole.y + s.px(8.0) };
            (Area::new(hole.x.max(s.px(8.0)), y, width, s.px(24.0)), text)
        });
        let active = st.active.and_then(|i| st.marks.get(i)).filter(|_| st.writing.is_none());
        Look {
            hole,
            dim: !self.reopened,
            handles: st.phase != Phase::Select && !self.reopened,
            cross: st.pointer.filter(|_| st.phase == Phase::Select && rect.is_none()),
            hint: st.hint.then(|| self.hint_area()),
            tag,
            dash: active.map(|m| self.view.bounds(m.bounds()).area().grow(s.px(4.0))),
            marks,
            paper: st.writing.as_ref().map(|w| w.mark.clone()),
        }
    }

    fn difference(&self, old: &Look, new: &Look) -> Vec<Area> {
        let s = self.s;
        let mut dirty = Vec::new();
        if old.hole != new.hole || old.handles != new.handles {
            let (a, b) = (old.hole.unwrap_or_default(), new.hole.unwrap_or_default());
            dirty.extend(a.minus(&b));
            dirty.extend(b.minus(&a));
            for area in [a, b] {
                dirty.extend(area.ring(s.px(8.0)));
            }
        }
        if old.tag != new.tag {
            dirty.extend(old.tag.iter().chain(&new.tag).map(|t| t.0.grow(1)));
        }
        if old.hint != new.hint {
            dirty.extend(old.hint.iter().chain(&new.hint).map(|a| a.grow(1)));
        }
        if old.cross != new.cross {
            for (x, y) in [old.cross, new.cross].into_iter().flatten() {
                dirty.extend([Area::new(x, 0, 1, self.screen.h), Area::new(0, y, self.screen.w, 1)]);
            }
        }
        if old.dash != new.dash {
            dirty.extend(old.dash.iter().chain(&new.dash).flat_map(|a| a.ring(s.px(3.0))));
        }
        if old.paper != new.paper {
            dirty.extend(old.paper.iter().chain(&new.paper).map(|m| self.paper_area(m).grow(s.px(6.0))));
        }
        // So buoc phu thuoc cac buoc truoc no, nen so ca so lan net.
        let numbered = |look: &Look| {
            let mut step = 0;
            look.marks
                .iter()
                .map(|m| {
                    step += u32::from(m.shape == Shape::Step);
                    (m.clone(), if m.shape == Shape::Step { step } else { 0 })
                })
                .collect::<Vec<_>>()
        };
        let (a, b) = (numbered(old), numbered(new));
        for i in 0..a.len().max(b.len()) {
            if a.get(i) != b.get(i) {
                for (mark, _) in a.get(i).iter().chain(&b.get(i)) {
                    dirty.extend(mark.pieces(self.view));
                }
            }
        }
        dirty
    }

    fn paint(&self) {
        let look = self.look.borrow();
        ui::paint(self.window.get(), TILE as i32, |canvas| self.draw(canvas, &look));
    }

    fn draw(&self, canvas: &mut Canvas, look: &Look) {
        let (s, area) = (self.s, canvas.area);
        canvas.clear(EMPTY);
        let shown = self.shown.as_ref().unwrap_or(&self.frame);
        shown.read(area.x - self.view.x as i32, area.y - self.view.y as i32, area.w as u32, canvas.pixels());
        let hole = look.hole.unwrap_or_default();
        if !look.marks.is_empty()
            && let Some(inside) = area.clip(&hole)
        {
            let draw = |target: &mut Canvas| marks::draw(target, &self.frame, self.view, look.marks.iter(), &self.mosaics);
            if inside == area {
                draw(canvas);
            } else if let Ok(mut part) = Canvas::new(inside) {
                part.copy_from(canvas);
                draw(&mut part);
                canvas.copy_from(&part);
            }
        }
        if look.dim {
            for part in area.minus(&hole) {
                canvas.dim(part);
            }
        }
        if look.hole.is_some() {
            for edge in hole.grow(s.px(2.0)).minus(&hole) {
                canvas.fill_area(edge, color::PRIMARY);
            }
            if look.handles {
                for (x, y) in handles(hole) {
                    if Area::new(x, y, 1, 1).grow(s.px(7.0)).clip(&area).is_some() {
                        let dot = circle(x as f32, y as f32, 4.5 * s.0);
                        canvas.fill(&dot, color::SURFACE);
                        canvas.stroke(&dot, color::PRIMARY, 1.5 * s.0, None);
                    }
                }
            }
        }
        if let Some((x, y)) = look.cross {
            canvas.blend(Area::new(x, 0, 1, self.screen.h), Ink(0xFFFFFF, 0.75));
            canvas.blend(Area::new(0, y, self.screen.w, 1), Ink(0xFFFFFF, 0.75));
        }
        if let Some(box_) = look.dash.filter(|d| d.grow(s.px(3.0)).clip(&area).is_some()) {
            self.draw_dash(canvas, box_, [(0xFFFFFF, 0.0), (color::PRIMARY, 5.0)]);
        }
        if let Some(mark) = &look.paper {
            let paper = self.paper_area(mark);
            if paper.grow(s.px(6.0)).clip(&area).is_some() {
                let radius = 6.0 * mark.unit * self.view.scale;
                let shape = rounded(paper.x as f32, paper.y as f32, paper.w as f32, paper.h as f32, radius);
                canvas.fill(&shape, mark.color);
                self.draw_dash(canvas, paper.grow(s.px(3.0)), [(0xFFFFFF, 0.0), (0x000000, 5.0)]);
            }
        }
        if let Some((place, text)) = look.tag.as_ref().filter(|(place, _)| place.clip(&area).is_some()) {
            self.draw_label(canvas, *place);
            ui::centered(canvas, text, *place, s.font(12.0, false), 0xFFFFFF);
        }
        if let Some(place) = look.hint.filter(|place| place.clip(&area).is_some()) {
            self.draw_hint(canvas, place);
        }
    }

    fn draw_label(&self, canvas: &mut Canvas, a: Area) {
        canvas.fill(&rounded(a.x as f32, a.y as f32, a.w as f32, a.h as f32, 8.0 * self.s.0), Ink(color::TOAST, 0.9));
    }

    fn draw_dash(&self, canvas: &mut Canvas, a: Area, passes: [(u32, f32); 2]) {
        let (x1, y1, x2, y2) = (a.x as f32, a.y as f32, a.right() as f32, a.bottom() as f32);
        let Some(path) = polygon(&[(x1, y1), (x2, y1), (x2, y2), (x1, y2)], true) else { return };
        for (ink, offset) in passes {
            let k = self.s.0;
            canvas.stroke(&path, ink, 1.5 * k, Some((5.0 * k, 5.0 * k, offset * k)));
        }
    }

    fn hint_parts(&self) -> (Vec<(&'static str, bool, i32)>, i32) {
        let s = self.s;
        let mut total = s.px(16.0);
        let texts = [("Kéo để chọn vùng", false), ("Enter", true), ("cả màn hình", false), ("Esc", true), ("thoát", false)];
        let parts = texts.map(|(text, key)| {
            if key {
                total += s.px(10.0);
            }
            let x = total;
            let font = s.font(if key { 12.0 } else { 14.0 }, !key);
            total += text_size(text, font).0 + s.px(if key { 18.0 } else { 4.0 });
            (text, key, x)
        });
        (parts.to_vec(), total + s.px(12.0))
    }

    fn hint_area(&self) -> Area {
        let width = self.hint_parts().1;
        Area::new((self.screen.w - width) / 2, self.s.px(32.0), width, self.s.px(40.0))
    }

    fn draw_hint(&self, canvas: &mut Canvas, place: Area) {
        let s = self.s;
        self.draw_label(canvas, place);
        for (text, key, x) in self.hint_parts().0 {
            let font = s.font(if key { 12.0 } else { 14.0 }, !key);
            let width = text_size(text, font).0;
            if key {
                let chip = Area::new(place.x + x, place.y + s.px(10.0), width + s.px(12.0), s.px(20.0));
                let shape = rounded(chip.x as f32, chip.y as f32, chip.w as f32, chip.h as f32, 5.0 * s.0);
                canvas.fill(&shape, Ink(0xFFFFFF, 0.16));
                ui::centered(canvas, text, chip, font, 0xFFFFFF);
            } else {
                ui::line(canvas, text, Area::new(place.x + x, place.y, width + s.px(2.0), place.h), font, 0xFFFFFF);
            }
        }
    }
}

/// Tam nut keo, theo chieu kim dong ho tu goc tren trai.
fn handles(a: Area) -> [(i32, i32); 8] {
    let (cx, cy, r, b) = (a.x + a.w / 2, a.y + a.h / 2, a.right(), a.bottom());
    [(a.x, a.y), (cx, a.y), (r, a.y), (r, cy), (r, b), (cx, b), (a.x, b), (a.x, cy)]
}

fn resized(index: usize, start: Rect, (x, y): Point, limit: (u32, u32)) -> Rect {
    let (mut x1, mut y1) = (start.x as i32, start.y as i32);
    let (mut x2, mut y2) = (x1 + start.width as i32, y1 + start.height as i32);
    let (x, y) = (x.round() as i32, y.round() as i32);
    match index {
        0 | 6 | 7 => x1 = x.min(x2 - 8).max(0),
        2..=4 => x2 = x.max(x1 + 8).min(limit.0 as i32),
        _ => {}
    }
    match index {
        0..=2 => y1 = y.min(y2 - 8).max(0),
        4..=6 => y2 = y.max(y1 + 8).min(limit.1 as i32),
        _ => {}
    }
    Rect { x: x1 as u32, y: y1 as u32, width: (x2 - x1) as u32, height: (y2 - y1) as u32 }
}

fn pixel_rect(a: Point, b: Point, limit: (u32, u32)) -> Rect {
    let edge = |v: f32, limit: u32| (v.round().max(0.0) as u32).min(limit);
    let (x1, x2) = (edge(a.0.min(b.0), limit.0), edge(a.0.max(b.0), limit.0));
    let (y1, y2) = (edge(a.1.min(b.1), limit.1), edge(a.1.max(b.1), limit.1));
    Rect { x: x1, y: y1, width: x2 - x1, height: y2 - y1 }
}

// ---- Chuot ----

impl Capture {
    fn unit(&self) -> f32 {
        self.s.0 / self.view.scale
    }

    fn top_mark(&self, st: &State, (x, y): Point) -> Option<usize> {
        st.marks.iter().rposition(|m| m.hit(x, y, 5.0 * self.unit()))
    }

    fn handle_at(&self, st: &State, (x, y): (i32, i32)) -> Option<usize> {
        let crop = st.crop.filter(|_| st.phase == Phase::Mark && !self.reopened)?;
        let near = |(hx, hy): &(i32, i32)| ((x - hx) as f32).hypot((y - hy) as f32) <= 10.0 * self.s.0;
        handles(self.on_screen(crop)).iter().position(near)
    }

    fn press(&self, at: (i32, i32)) {
        let p = self.view.image(at.0, at.1);
        let pen = shell().pen.get();
        let phase = self.state.borrow().phase;
        if phase == Phase::Closing {
            return;
        }
        unsafe { SetCapture(self.window.get()) };
        if phase == Phase::Select {
            return self.update(|st| {
                st.hint = false;
                st.drag = Some(Drag::Pick { from: p, rect: None });
            });
        }
        if self.state.borrow().writing.is_some() {
            return self.commit_text();
        }
        let handle = self.handle_at(&self.state.borrow(), at);
        let Some(crop) = self.state.borrow().crop else { return };
        if let Some(index) = handle {
            self.state.borrow_mut().drag = Some(Drag::Handle { index, start: crop });
            return;
        }
        if !inside(crop, p) {
            self.update(|st| st.active = None);
            return self.sync_bar();
        }
        let base = |shape| Mark { shape, x: p.0, y: p.1, color: pen.color, size: pen.size, unit: self.unit() };
        match pen.tool {
            Tool::Select => {
                let found = self.top_mark(&self.state.borrow(), p);
                self.update(|st| {
                    st.active = found;
                    st.drag = found.map(|_| Drag::Move { last: p, before: st.marks.clone(), moved: false });
                });
                self.sync_bar();
            }
            Tool::Step => self.change(|st| {
                st.marks.push(base(Shape::Step));
                st.active = Some(st.marks.len() - 1);
            }),
            Tool::Text => self.start_text(base(Shape::Text { text: String::new() }), None),
            Tool::Arrow => self.begin_draw(base(Shape::Arrow { x2: p.0, y2: p.1 })),
            Tool::Box => self.begin_draw(base(Shape::Box { w: 0.0, h: 0.0 })),
            Tool::Blur => self.begin_draw(base(Shape::Blur { w: 0.0, h: 0.0 })),
        }
    }

    fn begin_draw(&self, base: Mark) {
        self.state.borrow_mut().drag = Some(Drag::Draw { base, draft: None });
    }

    fn point(&self, at: (i32, i32)) {
        let p = self.view.image(at.0, at.1);
        let limit = (self.frame.width, self.frame.height);
        self.update(|st| {
            st.pointer = Some(at);
            let (crop, active) = (st.crop, st.active);
            match &mut st.drag {
                None => {}
                Some(Drag::Pick { from, rect }) => *rect = Some(pixel_rect(*from, p, limit)),
                Some(Drag::Handle { index, start }) => st.crop = Some(resized(*index, *start, p, limit)),
                Some(Drag::Move { last, moved, .. }) => {
                    if let Some(mark) = active.and_then(|i| st.marks.get_mut(i)) {
                        mark.shift(p.0 - last.0, p.1 - last.1);
                        *last = p;
                        *moved = true;
                    }
                }
                Some(Drag::Draw { base, draft }) => {
                    let shape = match base.shape {
                        Shape::Arrow { .. } => Shape::Arrow { x2: p.0, y2: p.1 },
                        _ => {
                            let Some(crop) = crop else { return };
                            let (x, y, w, h) = clipped((base.x, base.y), p, crop);
                            let shape = if matches!(base.shape, Shape::Box { .. }) { Shape::Box { w, h } } else { Shape::Blur { w, h } };
                            *draft = Some(Mark { shape, x, y, ..base.clone() });
                            return;
                        }
                    };
                    *draft = Some(Mark { shape, ..base.clone() });
                }
            }
        });
    }

    fn release(&self) {
        let _ = unsafe { ReleaseCapture() };
        let Some(done) = self.update(|st| st.drag.take()) else { return };
        match done {
            Drag::Pick { rect: Some(rect), .. } if rect.width >= 8 && rect.height >= 8 => self.take_shot(rect),
            Drag::Pick { .. } => self.update(|st| st.hint = true),
            Drag::Handle { start, .. } => {
                let crop = self.state.borrow().crop;
                if let Some(rect) = crop.filter(|c| *c != start) {
                    let _ = self.jobs.send(Job::Recrop { rect, start });
                    self.queue_save();
                }
            }
            Drag::Move { before, moved: true, .. } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.past.push(before);
                    st.future.clear();
                }
                self.queue_save();
                self.sync_bar();
            }
            Drag::Draw { draft: Some(draft), base } => {
                let small = 6.0 * base.unit;
                let enough = match draft.shape {
                    Shape::Arrow { x2, y2 } => (x2 - draft.x).hypot(y2 - draft.y) >= small * 2.0,
                    _ => draft.bounds().w >= small && draft.bounds().h >= small,
                };
                if enough {
                    self.change(|st| {
                        st.marks.push(draft);
                        st.active = Some(st.marks.len() - 1);
                    });
                }
            }
            _ => {}
        }
    }

    fn double_press(&self, at: (i32, i32)) {
        self.press(at);
        let found = {
            let st = self.state.borrow();
            let text = |i: &usize| matches!(st.marks[*i].shape, Shape::Text { .. });
            st.active.filter(text).filter(|_| matches!(st.drag, Some(Drag::Move { .. })))
        };
        if let Some(index) = found {
            let mark = self.state.borrow().marks[index].clone();
            self.state.borrow_mut().drag = None;
            self.start_text(mark, Some(index));
        }
    }

    fn cursor(&self) -> PCWSTR {
        let st = self.state.borrow();
        let Some(at) = st.pointer else { return IDC_CROSS };
        if st.phase == Phase::Select {
            return IDC_CROSS;
        }
        if let Some(Drag::Handle { index, .. }) = st.drag {
            return resize_cursor(index);
        }
        if let Some(index) = self.handle_at(&st, at) {
            return resize_cursor(index);
        }
        let p = self.view.image(at.0, at.1);
        match shell().pen.get().tool {
            _ if !st.crop.is_some_and(|c| inside(c, p)) => IDC_ARROW,
            Tool::Select if self.top_mark(&st, p).is_some() => IDC_SIZEALL,
            Tool::Select => IDC_ARROW,
            Tool::Text => IDC_IBEAM,
            _ => IDC_CROSS,
        }
    }
}

fn resize_cursor(index: usize) -> PCWSTR {
    [IDC_SIZENWSE, IDC_SIZENS, IDC_SIZENESW, IDC_SIZEWE][index % 4]
}

fn inside(crop: Rect, (x, y): Point) -> bool {
    let (left, top) = (crop.x as f32, crop.y as f32);
    x >= left && y >= top && x <= left + crop.width as f32 && y <= top + crop.height as f32
}

/// Vung che va khung khong tran ra ngoai anh.
fn clipped(a: Point, b: Point, crop: Rect) -> (f32, f32, f32, f32) {
    let (left, top) = (crop.x as f32, crop.y as f32);
    let (x1, y1) = (a.0.min(b.0).max(left), a.1.min(b.1).max(top));
    let (x2, y2) = (a.0.max(b.0).min(left + crop.width as f32), a.1.max(b.1).min(top + crop.height as f32));
    (x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
}

// ---- Go chu ----

impl Capture {
    fn paper_area(&self, mark: &Mark) -> Area {
        self.view.bounds(mark.bounds()).area()
    }

    fn start_text(&self, mark: Mark, index: Option<usize>) {
        let style = ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL;
        let font = photo_font(mark.font_px() * self.view.scale);
        let Ok(writer) = ui::edit(self.window.get(), WRITER, style, "", font) else { return };
        if let Shape::Text { text } = &mark.shape {
            ui::set_text(writer, text);
        }
        self.writer.set(writer);
        self.update(|st| {
            st.writing = Some(Writing { mark, index });
            st.active = None;
        });
        self.place_writer();
        ui::show(writer, true);
        ui::focus(writer);
        ui::select(writer, i32::MAX, i32::MAX);
        self.sync_bar();
    }

    /// O go nam dung cho chu se nam trong anh, nen luu xong chu khong nhay.
    fn place_writer(&self) {
        let writer = self.writer.get();
        let text = ui::text_of(writer);
        let mark = self.update(|st| {
            let w = st.writing.as_mut()?;
            w.mark.shape = Shape::Text { text };
            Some(w.mark.clone())
        });
        let Some(mark) = mark else { return };
        let px = mark.font_px() * self.view.scale;
        let b = self.view.bounds(mark.bounds());
        let (x, y) = ((b.x + px * 0.5).round() as i32, (b.y + px * 0.3).round() as i32);
        let area = Area::new(x, y, (b.w - px * 0.5) as i32 - 2, (b.h - px * 0.35) as i32);
        unsafe {
            let font = WPARAM(crate::canvas::handle(photo_font(px)).0 as usize);
            SendMessageW(writer, WM_SETFONT, Some(font), None);
            SendMessageW(writer, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM(0)));
            ui::place(writer, area);
            // Chu vua go co the lam o cuon ngang truoc khi kip noi rong.
            SendMessageW(writer, WM_HSCROLL, Some(WPARAM(SB_LEFT.0 as usize)), None);
            SendMessageW(writer, WM_VSCROLL, Some(WPARAM(SB_TOP.0 as usize)), None);
        }
        ui::refresh(writer, None);
    }

    fn commit_text(&self) {
        let writer = self.writer.replace(HWND::default());
        if writer.is_invalid() {
            return;
        }
        let text = ui::text_of(writer).trim_end().to_owned();
        let writing = self.update(|st| st.writing.take());
        let _ = unsafe { DestroyWindow(writer) };
        ui::focus(self.window.get());
        let Some(Writing { mark, index }) = writing else { return };
        let empty = text.is_empty();
        let mark = Mark { shape: Shape::Text { text }, ..mark };
        let same = index.is_some_and(|i| self.state.borrow().marks.get(i) == Some(&mark));
        if !same && !(index.is_none() && empty) {
            self.change(|st| match index {
                None => {
                    st.marks.push(mark);
                    st.active = Some(st.marks.len() - 1);
                }
                Some(i) if empty => {
                    st.marks.remove(i);
                    st.active = None;
                }
                Some(i) => {
                    st.marks[i] = mark;
                    st.active = Some(i);
                }
            });
        }
        self.sync_bar();
    }

    // ---- Ban phim ----

    pub fn key(&self, message: &MSG) -> bool {
        if message.message != WM_KEYDOWN || self.state.borrow().phase == Phase::Closing {
            return false;
        }
        let (key, bits) = (message.wParam.0 as u16, ui::held_bits());
        let (ctrl, shift) = (bits & 3 == 2, bits & 4 != 0);
        if self.state.borrow().writing.is_some() {
            if key == VK_ESCAPE.0 || (key == VK_RETURN.0 && ctrl) {
                self.commit_text();
                return true;
            }
            return false;
        }
        if key == VK_ESCAPE.0 {
            self.finish(false);
            return true;
        }
        if self.state.borrow().phase == Phase::Select {
            if key == VK_RETURN.0 {
                self.take_whole();
            }
            return key == VK_RETURN.0;
        }
        let letter = key as u8 as char;
        match key {
            k if k == VK_RETURN.0 => self.finish(true),
            k if k == VK_DELETE.0 || k == VK_BACK.0 => self.remove_active(),
            k if k == VK_TAB.0 => {
                if let Some(bar) = self.bar.get() {
                    ui::move_focus(bar.window.get(), shift);
                }
            }
            _ if ctrl && letter == 'C' => self.finish(true),
            _ if ctrl && letter == 'Z' => self.travel(shift),
            _ if ctrl && letter == 'Y' => self.travel(true),
            _ if bits & !4 == 0 && key < 0x5B => match TOOLS.iter().find(|t| t.2 == letter) {
                Some(tool) => self.set_tool(tool.0),
                None => return false,
            },
            _ => return false,
        }
        true
    }
}

impl Window for Capture {
    fn message(&self, _: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        match message {
            WM_PAINT => self.paint(),
            WM_LBUTTONDOWN => self.press(ui::mouse(l)),
            WM_LBUTTONDBLCLK => self.double_press(ui::mouse(l)),
            WM_MOUSEMOVE => {
                let at = ui::mouse(l);
                // Windows gui lai tin nhan nay ca khi chuot dung yen.
                if self.state.borrow().pointer != Some(at) && self.state.borrow().phase != Phase::Closing {
                    self.point(at);
                }
            }
            WM_LBUTTONUP => self.release(),
            WM_RBUTTONDOWN if self.state.borrow().phase == Phase::Select => self.finish(false),
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize && HWND(w.0 as _) == self.window.get() => unsafe {
                SetCursor(LoadCursorW(None, self.cursor()).ok());
                return Some(1);
            },
            WM_TIMER if w.0 == SAVE_TIMER => self.save(),
            WM_COMMAND if w.0 & 0xFFFF == WRITER as usize => {
                if (w.0 >> 16) as u32 == EN_CHANGE && self.state.borrow().writing.is_some() {
                    self.place_writer();
                }
            }
            WM_CTLCOLOREDIT => {
                let st = self.state.borrow();
                let mark = &st.writing.as_ref()?.mark;
                let dc = HDC(w.0 as _);
                unsafe {
                    SetTextColor(dc, ui::colorref(mark.ink()));
                    SetBkColor(dc, ui::colorref(mark.color));
                    SetDCBrushColor(dc, ui::colorref(mark.color));
                    return Some(GetStockObject(DC_BRUSH).0 as isize);
                }
            }
            // Alt+F4 cung phai luu va don nhu bam Esc.
            WM_CLOSE => self.finish(false),
            _ => return None,
        }
        Some(0)
    }
}

// ---- Thanh cong cu ----

struct Bar {
    window: Cell<HWND>,
    s: Scale,
    width: i32,
    tools: Vec<Button>,
    colors: Vec<Button>,
    sizes: Vec<Button>,
    undo: Button,
    redo: Button,
    rules: Vec<i32>,
    note_area: Area,
    note: RefCell<(String, bool)>,
    rounded: bool,
    _tips: Tips,
}

struct BarWindow;

impl Bar {
    fn open(owner: HWND, s: Scale, screen: Area) -> Result<Rc<Self>> {
        let extended = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let start = Area::new(screen.x, screen.y, 10, 10);
        let window = ui::open(Rc::new(BarWindow), "Công cụ ghi chú", WS_POPUP | WS_CLIPCHILDREN, extended, start, Some(owner))?;
        let tips = Tips::new(window, s)?;
        let (mut x, mut rules) = (s.px(9.0), Vec::new());
        let height = s.px(36.0);
        let put = |button: &Button, x: &mut i32, width: i32, gap: f32| {
            button.place(Area::new(*x, s.px(8.0), width, height));
            button.show(true);
            *x += width + s.px(gap);
        };
        let close_set = |x: &mut i32, rules: &mut Vec<i32>| {
            rules.push(*x + s.px(4.0));
            *x += s.px(13.0);
        };
        let mut tools = Vec::new();
        for (i, (_, icon, key, name)) in TOOLS.iter().enumerate() {
            let button = Button::new(window, 10 + i as u16, Kind::Tool, icon, "", name)?;
            tips.add(&button, &format!("{name} ({key})"));
            put(&button, &mut x, height, 4.0);
            tools.push(button);
        }
        close_set(&mut x, &mut rules);
        let mut colors = Vec::new();
        for (i, (name, color, _)) in COLORS.iter().enumerate() {
            let button = Button::new(window, 20 + i as u16, Kind::Color(*color), "", "", name)?;
            tips.add(&button, name);
            put(&button, &mut x, s.px(30.0), 4.0);
            colors.push(button);
        }
        close_set(&mut x, &mut rules);
        let mut sizes = Vec::new();
        for (i, (name, dot)) in [("Nét nhỏ", 6.0), ("Nét vừa", 10.0), ("Nét lớn", 15.0)].into_iter().enumerate() {
            let button = Button::new(window, 30 + i as u16, Kind::Dot(dot), "", "", name)?;
            tips.add(&button, name);
            put(&button, &mut x, s.px(32.0), 4.0);
            sizes.push(button);
        }
        close_set(&mut x, &mut rules);
        let undo = Button::new(window, 40, Kind::Tool, "undo", "", "Hoàn tác")?;
        tips.add(&undo, "Hoàn tác (Ctrl+Z)");
        put(&undo, &mut x, height, 4.0);
        let redo = Button::new(window, 41, Kind::Tool, "redo", "", "Làm lại")?;
        tips.add(&redo, "Làm lại (Ctrl+Y)");
        put(&redo, &mut x, height, 4.0);
        close_set(&mut x, &mut rules);
        let note_area = Area::new(x, s.px(8.0), s.px(92.0), height);
        x += s.px(100.0);
        let close = Button::new(window, 42, Kind::Plain, "", "Đóng", "")?;
        tips.add(&close, "Đóng (Esc)");
        put(&close, &mut x, close.fit(s, 12.0), 8.0);
        let copy = Button::new(window, 43, Kind::Primary, "copy", "Copy", "")?;
        tips.add(&copy, "Copy rồi đóng (Enter)");
        put(&copy, &mut x, copy.fit(s, 12.0), 9.0);
        let bar = Rc::new(Self {
            window: Cell::new(window),
            s,
            width: x,
            tools,
            colors,
            sizes,
            undo,
            redo,
            rules,
            note_area,
            note: RefCell::default(),
            rounded: ui::round_corners(window),
            _tips: tips,
        });
        Ok(bar)
    }

    fn place(&self, x: i32, y: i32) {
        let area = Area::new(x, y, self.width, self.s.px(52.0));
        if ui::screen_area(self.window.get()) != area {
            ui::place(self.window.get(), area);
        }
        if !ui::is_visible(self.window.get()) {
            ui::show(self.window.get(), true);
        }
    }

    fn sync(&self, tool: Tool, color: u32, size: u8, undo: bool, redo: bool) {
        for (button, t) in self.tools.iter().zip(TOOLS) {
            button.set_on(t.0 == tool);
        }
        for (button, c) in self.colors.iter().zip(COLORS) {
            button.set_on(c.1 == color);
        }
        for (button, n) in self.sizes.iter().zip(1..) {
            button.set_on(n == size);
        }
        self.undo.set_enabled(undo);
        self.redo.set_enabled(redo);
    }

    fn note(&self, text: &str, bad: bool) {
        self.note.replace((text.to_owned(), bad));
        ui::refresh(self.window.get(), Some(self.note_area));
    }

    fn paint(&self) {
        let s = self.s;
        ui::paint(self.window.get(), 400, |canvas| {
            canvas.clear(color::SURFACE);
            for x in &self.rules {
                canvas.fill_area(Area::new(*x, s.px(8.0), s.px(1.0), s.px(36.0)), color::BORDER_STRONG);
            }
            let (text, bad) = &*self.note.borrow();
            let ink = if *bad { color::DANGER } else { color::MUTED };
            if *bad {
                use windows::Win32::Graphics::Gdi::{DT_END_ELLIPSIS, DT_NOPREFIX, DT_WORDBREAK, DT_EDITCONTROL};
                let format = DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS | DT_EDITCONTROL;
                canvas.text(text, self.note_area, s.font(11.0, false), ink, format);
            } else {
                ui::line(canvas, text, self.note_area, s.font(12.0, false), ink);
            }
            if !self.rounded {
                for edge in ui::client(self.window.get()).ring(1) {
                    canvas.fill_area(edge, color::BORDER_STRONG);
                }
            }
        });
    }
}

impl Window for BarWindow {
    fn message(&self, _: HWND, message: u32, w: WPARAM, _: LPARAM) -> Option<isize> {
        match message {
            // Bam nut khong lay tieu diem cua lop phu hay o dang go chu.
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as isize),
            WM_PAINT => shell().capture()?.bar.get()?.paint(),
            WM_COMMAND => shell().capture()?.command(w.0 as u16),
            _ => return None,
        }
        Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Rect = Rect { x: 100, y: 100, width: 200, height: 100 };

    #[test]
    fn keo_nut_goc_khong_lon_nguoc_va_khong_ra_ngoai() {
        let limit = (1000, 800);
        assert_eq!(resized(0, START, (50.4, 60.0), limit), Rect { x: 50, y: 60, width: 250, height: 140 });
        assert_eq!(resized(4, START, (5000.0, 5000.0), limit), Rect { x: 100, y: 100, width: 900, height: 700 });
        assert_eq!(resized(0, START, (999.0, 999.0), limit), Rect { x: 292, y: 192, width: 8, height: 8 });
        assert_eq!(resized(3, START, (0.0, 0.0), limit), Rect { x: 100, y: 100, width: 8, height: 100 });
        assert_eq!(resized(1, START, (0.0, -50.0), limit), Rect { x: 100, y: 0, width: 200, height: 200 });
    }

    #[test]
    fn khoanh_vung_theo_huong_nao_cung_duoc() {
        let rect = Rect { x: 10, y: 20, width: 90, height: 60 };
        assert_eq!(pixel_rect((100.0, 80.0), (10.0, 20.0), (500, 500)), rect);
        assert_eq!(pixel_rect((-40.0, 20.0), (100.0, 900.0), (500, 500)), Rect { x: 0, y: 20, width: 100, height: 480 });
    }

    #[test]
    fn khung_va_vung_che_nam_trong_anh() {
        assert_eq!(clipped((90.0, 90.0), (400.0, 150.0), START), (100.0, 100.0, 200.0, 50.0));
        let (.., w, h) = clipped((0.0, 0.0), (50.0, 50.0), START);
        assert_eq!((w, h), (0.0, 0.0));
    }

    #[test]
    fn anh_to_thu_vua_man_hinh_anh_nho_giu_nguyen() {
        let screen = Area::new(0, 0, 1920, 1080);
        let view = fit((3840.0, 2160.0), screen, Scale(1.0));
        assert!(view.scale < 0.45 && view.y >= 48.0);
        assert_eq!(fit((200.0, 100.0), screen, Scale(1.0)).scale, 1.0);
    }
}
