//! Bang chon nhanh: lich su clipboard, cum ghim, anh chup. Con tro luon nam o o tim, danh sach di bang phim.
//! Mo thi tao, dong thi huy, nen luc nam o khay khong giu lai dong nao.

use crate::canvas::{Area, Canvas, rounded, text_height, text_size};
use crate::keys;
use crate::shell::{on_ui, shell};
use crate::state::{App, List, TileSource};
use crate::ui::{self, Button, Kind, Scale, Scroller, Tips, Window, color};
use crate::when::{ago, day};
use crate::win::{self, Screen};
use anyhow::{Context, Result};
use snapboard_core::picture::Small;
use snapboard_core::store::{ClipKind, ClipRow, Shot, Snippet};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{DT_CENTER, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SIZE: (f32, f32) = (440.0, 600.0);
const LIST: (f32, f32) = (100.0, 548.0);
const TOAST_TIMER: usize = 1;
const TABS: [(List, &str, &str); 3] = [
    (List::Clips, "Clipboard", "Tìm trong clipboard"),
    (List::Snippets, "Cụm ghim", "Tìm cụm ghim"),
    (List::Shots, "Ảnh chụp", "Tìm ảnh theo ngày, ví dụ 24/12"),
];

mod id {
    pub const QUERY: u16 = 1;
    pub const SETTINGS: u16 = 2;
    pub const TABS: u16 = 3;
    pub const ADD: u16 = 6;
    pub const PASTE: u16 = 10;
    pub const COPY: u16 = 11;
    pub const PIN: u16 = 12;
    pub const EDIT: u16 = 13;
    pub const FOLDER: u16 = 14;
    pub const TRASH: u16 = 15;
    pub const UNDO: u16 = 16;
    pub const BACK: u16 = 20;
    pub const CANCEL: u16 = 21;
    pub const SAVE: u16 = 22;
    pub const GROUPS: u16 = 23;
    pub const CONTENT: u16 = 30;
    pub const TITLE: u16 = 31;
    pub const GROUP: u16 = 32;
}

enum Rows {
    Clips(Vec<ClipRow>),
    Snippets(Vec<Snippet>),
    Shots(Vec<Shot>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::Clips(rows) => rows.len(),
            Rows::Snippets(rows) => rows.len(),
            Rows::Shots(rows) => rows.len(),
        }
    }
    fn id(&self, index: usize) -> Option<&str> {
        match self {
            Rows::Clips(rows) => rows.get(index).map(|r| r.id.as_str()),
            Rows::Snippets(rows) => rows.get(index).map(|r| r.id.as_str()),
            Rows::Shots(rows) => rows.get(index).map(|r| r.id.as_str()),
        }
    }
}

/// Mot cho trong danh sach, toa do tinh tu dau danh sach.
struct Place {
    area: Area,
    row: Option<usize>,
    group: String,
}

struct Toast {
    text: String,
    undo: Option<(List, String)>,
}

/// Form dang mo; o day chi giu thu khong nam trong o nhap.
struct Form {
    id: Option<String>,
    groups: Vec<String>,
    error: String,
}

struct Controls {
    query: HWND,
    settings: Button,
    tabs: Vec<Button>,
    add: Button,
    paste: Button,
    copy: Button,
    pin: Button,
    edit: Button,
    folder: Button,
    trash: Button,
    undo: Button,
    back: Button,
    cancel: Button,
    save: Button,
    groups: Button,
    content: HWND,
    title: HWND,
    group: HWND,
    tips: Tips,
}

pub struct Board {
    app: Arc<App>,
    window: Cell<HWND>,
    s: Cell<Scale>,
    rounded: Cell<bool>,
    controls: OnceCell<Controls>,
    list: Cell<List>,
    rows: RefCell<Rows>,
    places: RefCell<Vec<Place>>,
    selected: Cell<usize>,
    hover: Cell<Option<usize>>,
    scroll: Scroller,
    /// None: tai khong duoc, dung thu lai mai.
    tiles: RefCell<HashMap<(TileSource, i64), Option<Rc<Small>>>>,
    wanted: RefCell<Vec<(TileSource, i64)>>,
    loading: Cell<bool>,
    toast: RefCell<Option<Toast>>,
    form: RefCell<Option<Form>>,
}

impl Board {
    pub fn open(app: Arc<App>) -> Result<Rc<Self>> {
        let board = Rc::new(Self {
            app,
            window: Cell::default(),
            s: Cell::new(Scale(1.0)),
            rounded: Cell::new(false),
            controls: OnceCell::new(),
            list: Cell::new(List::Clips),
            rows: RefCell::new(Rows::Clips(Vec::new())),
            places: RefCell::default(),
            selected: Cell::new(0),
            hover: Cell::new(None),
            scroll: Scroller::default(),
            tiles: RefCell::default(),
            wanted: RefCell::default(),
            loading: Cell::new(false),
            toast: RefCell::default(),
            form: RefCell::default(),
        });
        let at = win::cursor_screen().work;
        let style = WS_POPUP | WS_CLIPCHILDREN;
        let extended = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let window = ui::open(board.clone(), "SnapBoard", style, extended, Area::new(at.x, at.y, 10, 10), None)?;
        board.window.set(window);
        board.s.set(Scale::of(window));
        board.rounded.set(ui::round_corners(window));
        board.controls.set(board.create_controls()?).ok().context("bang da mo")?;
        Ok(board)
    }

    fn create_controls(&self) -> Result<Controls> {
        let (window, s) = (self.window.get(), self.s.get());
        let tips = Tips::new(window, s)?;
        let square = |id, kind, icon, name: &str, keys: &str| -> Result<Button> {
            let button = Button::new(window, id, kind, icon, "", name)?;
            tips.add(&button, &if keys.is_empty() { name.to_owned() } else { format!("{name} ({keys})") });
            Ok(button)
        };
        let text = s.font(14.0, false);
        let tab = |i: usize| Button::new(window, id::TABS + i as u16, Kind::Tab, "", TABS[i].1, "");
        let paste = Button::new(window, id::PASTE, Kind::Primary, "paste", "Dán", "")?;
        tips.add(&paste, "Dán (Enter)");
        Ok(Controls {
            query: ui::edit(window, id::QUERY, ES_AUTOHSCROLL, "", text)?,
            settings: square(id::SETTINGS, Kind::Ghost, "settings", "Cài đặt", "")?,
            tabs: vec![tab(0)?, tab(1)?, tab(2)?],
            add: Button::new(window, id::ADD, Kind::Link, "plus", "Thêm cụm", "")?,
            paste,
            copy: square(id::COPY, Kind::Ghost, "copy", "Copy", "Ctrl+C")?,
            pin: square(id::PIN, Kind::Ghost, "pin", "Ghim thành cụm hay dùng", "Ctrl+P")?,
            edit: square(id::EDIT, Kind::Ghost, "edit", "Sửa", "Ctrl+E")?,
            folder: square(id::FOLDER, Kind::Ghost, "folder", "Mở thư mục chứa ảnh", "")?,
            trash: square(id::TRASH, Kind::QuietDanger, "trash", "Xoá", "Delete")?,
            undo: Button::new(window, id::UNDO, Kind::Toast, "", "Hoàn tác", "")?.behind(color::TOAST),
            back: square(id::BACK, Kind::Ghost, "back", "Quay lại", "Esc")?,
            content: ui::edit(window, id::CONTENT, ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN, "", text)?,
            title: ui::edit(window, id::TITLE, ES_AUTOHSCROLL, "Bỏ trống thì lấy dòng đầu của nội dung", text)?,
            group: ui::edit(window, id::GROUP, ES_AUTOHSCROLL, "Ví dụ: Báo giá", text)?,
            groups: square(id::GROUPS, Kind::Ghost, "down", "Chọn nhóm đang có", "mũi tên xuống")?,
            cancel: Button::new(window, id::CANCEL, Kind::Plain, "", "Huỷ", "")?,
            save: Button::new(window, id::SAVE, Kind::Primary, "", "Lưu cụm", "")?,
            tips,
        })
    }

    fn controls(&self) -> &Controls {
        self.controls.get().expect("tao cung luc voi cua so")
    }

    pub fn window(&self) -> HWND {
        self.window.get()
    }

    pub fn is_editing(&self) -> bool {
        self.form.borrow().is_some()
    }

    /// Hien canh con tro, tron trong vung lam viec.
    pub fn present(&self, screen: &Screen) {
        let window = self.window.get();
        ui::place(window, Area::new(screen.work.x, screen.work.y, 10, 10));
        let s = Scale::of(window);
        self.s.set(s);
        let (w, h, gap) = (s.px(SIZE.0), s.px(SIZE.1), s.px(8.0));
        let fit = |at: i32, start: i32, length: i32, own: i32| (at + gap).min(start + length - own - gap).max(start + gap);
        let (work, (x, y)) = (screen.work, screen.cursor);
        ui::place(window, Area::new(fit(x, work.x, work.w, w), fit(y, work.y, work.h, h), w, h));
        self.arrange_controls();
        if !self.is_editing() {
            self.switch(self.list.get());
        }
        unsafe {
            let _ = ShowWindow(window, SW_SHOW);
            let _ = SetForegroundWindow(window);
        }
        if !self.is_editing() {
            ui::focus(self.controls().query);
        }
    }

    // ---- Du lieu ----

    fn load(&self, keep: bool) {
        if let Err(error) = self.try_load(keep) {
            self.say(&error.to_string(), None);
        }
    }

    fn try_load(&self, keep: bool) -> Result<()> {
        let (store, query) = (&self.app.store, ui::text_of(self.controls().query));
        let query = query.trim();
        let rows = match self.list.get() {
            List::Clips => Rows::Clips(store.list_clips(query, 200)?),
            List::Snippets => Rows::Snippets(store.list_snippets(query)?),
            List::Shots => {
                Rows::Shots(store.list_shots(60)?.into_iter().filter(|s| day(s.created_at).contains(query)).collect())
            }
        };
        let old = self.rows.replace(rows);
        let rows = self.rows.borrow();
        let selected = self.selected.get();
        let again = old.id(selected).filter(|_| keep).and_then(|id| (0..rows.len()).find(|i| rows.id(*i) == Some(id)));
        let selected = again.unwrap_or(if keep { selected.min(rows.len().saturating_sub(1)) } else { 0 });
        drop(rows);
        if !keep {
            self.scroll.set(0);
        }
        self.arrange_rows();
        self.select(selected);
        Ok(())
    }

    pub fn changed(&self, list: Option<List>) {
        if !self.is_editing() && ui::is_visible(self.window.get()) && list.is_none_or(|l| l == self.list.get()) {
            self.load(true);
        }
    }

    fn switch(&self, list: List) {
        if self.list.replace(list) != list {
            ui::set_text(self.controls().query, "");
        }
        for (button, tab) in self.controls().tabs.iter().zip(TABS) {
            button.set_on(tab.0 == list);
            if tab.0 == list {
                ui::set_cue(self.controls().query, tab.2);
            }
        }
        self.controls().add.show(list == List::Snippets);
        self.load(false);
        ui::focus(self.controls().query);
    }

    fn arrange_rows(&self) {
        let s = self.s.get();
        let (pad, gap) = (s.px(8.0), s.px(4.0));
        let width = s.px(SIZE.0);
        let mut places = Vec::new();
        let mut y = pad;
        match &*self.rows.borrow() {
            Rows::Shots(rows) => {
                let (w, h) = ((width - pad * 3) / 2, s.px(144.0));
                for row in 0..rows.len() {
                    let (column, line) = ((row % 2) as i32, (row / 2) as i32);
                    let area = Area::new(pad + column * (w + pad), pad + line * (h + pad), w, h);
                    places.push(Place { area, row: Some(row), group: String::new() });
                    y = area.bottom();
                }
            }
            rows => {
                let mut last = "";
                for row in 0..rows.len() {
                    if let Rows::Snippets(list) = rows
                        && list[row].group != last
                    {
                        last = &list[row].group;
                        let area = Area::new(pad, y, width - pad * 2, s.px(28.0));
                        places.push(Place { area, row: None, group: last.to_owned() });
                        y = area.bottom() + gap;
                    }
                    let area = Area::new(pad, y, width - pad * 2, s.px(52.0));
                    places.push(Place { area, row: Some(row), group: String::new() });
                    y = area.bottom() + gap;
                }
                y -= gap;
            }
        }
        self.scroll.total.set(if places.is_empty() { 0 } else { y + pad });
        self.scroll.by(0);
        self.places.replace(places);
    }

    fn select(&self, index: usize) {
        let count = self.rows.borrow().len();
        let index = index.min(count.saturating_sub(1));
        self.selected.set(index);
        let pad = self.s.get().px(8.0);
        let place = self.places.borrow().iter().find(|p| p.row == Some(index)).map(|p| p.area);
        if let Some(area) = place {
            // Muc dau tien thi cuon han len dau, de thay ca ten nhom.
            self.scroll.reveal(if index == 0 { 0 } else { area.y - pad }, area.bottom() + pad);
        }
        self.arrange_actions();
        ui::refresh(self.window.get(), Some(self.scroll.view.get()));
    }

    fn step(&self, delta: i32) {
        self.select((self.selected.get() as i32 + delta).max(0) as usize);
    }

    fn target(&self) -> Option<(List, String)> {
        Some((self.list.get(), self.rows.borrow().id(self.selected.get())?.to_owned()))
    }

    // ---- Viec lam voi mot dong ----

    fn try_out(&self, result: Result<()>) -> bool {
        if let Err(error) = &result {
            eprintln!("{error:?}");
            self.say(&error.to_string(), None);
        }
        result.is_ok()
    }

    fn paste(&self, plain: bool) {
        if let Some((list, id)) = self.target()
            && self.try_out(self.app.copy_item(list, &id, plain))
        {
            shell().paste_and_hide();
        }
    }

    fn copy(&self) {
        if let Some((list, id)) = self.target()
            && self.try_out(self.app.copy_item(list, &id, false))
        {
            self.say("Đã copy", None);
        }
    }

    fn remove(&self) {
        let Some((list, id)) = self.target() else { return };
        if self.try_out(self.app.delete_item(list, &id)) {
            self.load(true);
            match list {
                List::Shots => self.say("Ảnh đã vào Thùng rác", None),
                List::Clips => self.say("Đã xoá khỏi lịch sử", Some((list, id))),
                List::Snippets => self.say("Đã xoá cụm", Some((list, id))),
            }
        }
    }

    fn restore(&self) {
        let undo = self.toast.borrow_mut().take().and_then(|t| t.undo);
        self.hide_toast();
        if let Some((list, id)) = undo
            && self.try_out(self.app.restore_item(list, &id))
        {
            self.load(true);
        }
    }

    fn pin(&self) {
        let id = match &*self.rows.borrow() {
            Rows::Clips(rows) => rows.get(self.selected.get()).filter(|r| r.kind != ClipKind::Image).map(|r| r.id.clone()),
            _ => None,
        };
        let Some(id) = id else { return };
        match self.app.store.clip_content(&id) {
            Ok(clip) => self.open_form(None, &snapboard_core::text::title_from(&clip.text), &clip.text, ""),
            Err(error) => self.say(&error.to_string(), None),
        }
    }

    fn edit(&self) {
        let snippet = match &*self.rows.borrow() {
            Rows::Snippets(rows) => rows.get(self.selected.get()).cloned(),
            _ => None,
        };
        if let Some(s) = snippet {
            self.open_form(Some(s.id), &s.title, &s.content, &s.group);
        } else if let Some((List::Shots, id)) = self.target() {
            // Mo lop ghi chu se dong bang nay.
            self.try_out(shell().start_edit(&id));
        }
    }

    // ---- Thong bao ----

    fn say(&self, text: &str, undo: Option<(List, String)>) {
        let wait = if undo.is_some() { 7000 } else { 2500 };
        self.controls().undo.show(undo.is_some());
        self.toast.replace(Some(Toast { text: text.to_owned(), undo }));
        unsafe { SetTimer(Some(self.window.get()), TOAST_TIMER, wait, None) };
        ui::refresh(self.window.get(), Some(self.toast_area().grow(self.s.get().px(8.0))));
    }

    fn hide_toast(&self) {
        let _ = unsafe { KillTimer(Some(self.window.get()), TOAST_TIMER) };
        self.toast.take();
        self.controls().undo.show(false);
        ui::refresh(self.window.get(), Some(self.toast_area().grow(self.s.get().px(8.0))));
    }

    fn toast_area(&self) -> Area {
        let s = self.s.get();
        let width = s.px(SIZE.0 - 24.0);
        let toast = self.toast.borrow();
        let lines = toast.as_ref().map_or(0, |t| text_height(&t.text, s.font(14.0, false), width - s.px(28.0)));
        let height = s.px(44.0).max(if toast.as_ref().is_some_and(|t| t.undo.is_none()) { lines + s.px(24.0) } else { 0 });
        Area::new(s.px(12.0), s.px(SIZE.1 - 64.0) - height, width, height)
    }

    // ---- Form cum ghim ----

    fn open_form(&self, id: Option<String>, title: &str, content: &str, group: &str) {
        let c = self.controls();
        let groups = self.app.store.list_snippets("").unwrap_or_default().into_iter().map(|s| s.group);
        let groups: Vec<String> = groups.filter(|g| !g.is_empty()).collect::<BTreeSet<_>>().into_iter().collect();
        self.hide_toast();
        ui::set_text(c.content, content);
        ui::set_text(c.title, title);
        ui::set_text(c.group, group);
        self.form.replace(Some(Form { id, groups, error: String::new() }));
        self.arrange_controls();
        ui::focus(if content.is_empty() { c.content } else { c.title });
    }

    fn close_form(&self) {
        self.form.take();
        self.arrange_controls();
        self.load(true);
        ui::focus(self.controls().query);
    }

    fn submit(&self) {
        let c = self.controls();
        let id = self.form.borrow().as_ref().and_then(|f| f.id.clone());
        let saved = self.app.save_snippet(id, &ui::text_of(c.title), &ui::text_of(c.group), &ui::text_of(c.content));
        match saved {
            Ok(id) => {
                self.form.take();
                self.list.set(List::Snippets);
                ui::set_text(c.query, "");
                self.arrange_controls();
                self.switch(List::Snippets);
                let index = (0..self.rows.borrow().len()).find(|i| self.rows.borrow().id(*i) == Some(&id));
                self.select(index.unwrap_or(0));
                self.say("Đã lưu cụm", None);
            }
            Err(error) => {
                if let Some(form) = &mut *self.form.borrow_mut() {
                    form.error = error.to_string();
                }
                ui::refresh(self.window.get(), None);
                ui::focus(c.content);
            }
        }
    }

    fn pick_group(&self) {
        let groups = self.form.borrow().as_ref().map(|f| f.groups.clone()).unwrap_or_default();
        if groups.is_empty() {
            return;
        }
        let field = self.s.get().area(16.0, 416.0, 408.0, 40.0);
        let current = ui::text_of(self.controls().group);
        let items: Vec<(&str, bool)> = groups.iter().map(|g| (g.as_str(), *g == current)).collect();
        let at = ui::on_screen(self.window.get(), field.x, field.bottom() + 2);
        if let Some(index) = ui::menu(self.window.get(), &items, at, false) {
            ui::set_text(self.controls().group, &groups[index]);
        }
        ui::focus(self.controls().group);
        ui::select(self.controls().group, 0, -1);
    }

    // ---- Xep cho ----

    fn arrange_controls(&self) {
        let (c, s) = (self.controls(), self.s.get());
        let font = s.font(14.0, false);
        let editing = self.is_editing();
        self.scroll.view.set(s.area(0.0, LIST.0, SIZE.0, LIST.1 - LIST.0));
        ui::place_edit(c.query, s.area(12.0, 12.0, 372.0, 40.0), s.px(38.0), s.px(12.0), font);
        c.settings.place(s.area(392.0, 14.0, 36.0, 36.0));
        let mut x = s.px(12.0);
        for tab in &c.tabs {
            let width = tab.fit(s, 10.0);
            // Vach ke nam ngay duoi nut, khong bi nut che.
            tab.place(Area::new(x, s.px(60.0), width, s.px(LIST.0 - 1.0) - s.px(60.0)));
            tab.show(!editing);
            x += width + s.px(4.0);
        }
        let width = c.add.fit(s, 8.0);
        c.add.place(Area::new(s.px(SIZE.0 - 12.0) - width, s.px(63.0), width, s.px(32.0)));
        c.add.show(!editing && self.list.get() == List::Snippets);
        ui::show(c.query, !editing);
        c.settings.show(!editing);

        c.back.place(s.area(12.0, 12.0, 36.0, 36.0));
        // O nhieu dong: chua le ben trong khung, thanh cuon nam sat le phai.
        ui::place(c.content, s.area(28.0, 101.0, 384.0, 180.0));
        ui::place_edit(c.title, s.area(16.0, 334.0, 408.0, 40.0), s.px(12.0), s.px(12.0), font);
        ui::place_edit(c.group, s.area(16.0, 416.0, 408.0, 40.0), s.px(12.0), s.px(44.0), font);
        c.groups.place(s.area(388.0, 420.0, 32.0, 32.0));
        let (save, cancel) = (c.save.fit(s, 12.0), c.cancel.fit(s, 12.0));
        let y = s.px(556.0);
        c.save.place(Area::new(s.px(SIZE.0 - 12.0) - save, y, save, s.px(36.0)));
        c.cancel.place(Area::new(s.px(SIZE.0 - 20.0) - save - cancel, y, cancel, s.px(36.0)));
        for edit in [c.content, c.title, c.group] {
            ui::show(edit, editing);
        }
        for button in [&c.back, &c.save, &c.cancel] {
            button.show(editing);
        }
        c.groups.show(self.form.borrow().as_ref().is_some_and(|f| !f.groups.is_empty()));
        let undo = c.undo.fit(s, 10.0);
        c.undo.place(Area::new(s.px(SIZE.0 - 20.0) - undo, s.px(SIZE.1 - 102.0), undo, s.px(32.0)));
        self.arrange_actions();
        ui::refresh(self.window.get(), None);
    }

    fn arrange_actions(&self) {
        let (c, s) = (self.controls(), self.s.get());
        let (list, some) = (self.list.get(), self.rows.borrow().len() > 0 && !self.is_editing());
        let image = match &*self.rows.borrow() {
            Rows::Clips(rows) => rows.get(self.selected.get()).is_some_and(|r| r.kind == ClipKind::Image),
            _ => false,
        };
        let y = s.px(556.0);
        c.paste.place(Area::new(s.px(12.0), y, c.paste.fit(s, 14.0), s.px(36.0)));
        c.paste.show(some);
        let shown = [
            (&c.trash, true),
            (&c.folder, list == List::Shots),
            (&c.edit, list != List::Clips),
            (&c.pin, list == List::Clips && !image),
            (&c.copy, true),
        ];
        let mut x = s.px(SIZE.0 - 12.0);
        for (button, wanted) in shown {
            if some && wanted {
                x -= s.px(38.0);
                button.place(Area::new(x, y, s.px(38.0), s.px(36.0)));
                x -= s.px(4.0);
            }
            button.show(some && wanted);
        }
        let name = if list == List::Shots { "Sửa tiếp ghi chú" } else { "Sửa cụm" };
        c.edit.rename(name);
        c.tips.change(&c.edit, &format!("{name} (Ctrl+E)"));
    }

    // ---- Ve ----

    fn paint(&self) {
        ui::paint(self.window.get(), 300, |canvas| {
            canvas.clear(color::SURFACE);
            if self.is_editing() {
                self.draw_form(canvas);
            } else {
                self.draw_browse(canvas);
            }
            if !self.rounded.get() {
                for edge in ui::client(self.window.get()).ring(1) {
                    canvas.fill_area(edge, color::BORDER_STRONG);
                }
            }
        });
        self.fetch_tiles();
    }

    fn rule(&self, canvas: &mut Canvas, y: f32) {
        let s = self.s.get();
        canvas.fill_area(Area::new(0, s.px(y), s.px(SIZE.0), s.px(1.0).max(1)), color::BORDER_STRONG);
    }

    fn draw_browse(&self, canvas: &mut Canvas) {
        let s = self.s.get();
        ui::draw_field(canvas, s.area(12.0, 12.0, 372.0, 40.0), ui::has_focus(self.controls().query), s);
        ui::draw_icon(canvas, "search", s.area(24.0, 23.0, 18.0, 18.0), color::MUTED);
        self.rule(canvas, LIST.0 - 1.0);
        self.rule(canvas, LIST.1);
        let view = self.scroll.view.get();
        if let Some(part) = canvas.area.clip(&view)
            && let Ok(mut list) = Canvas::new(part)
        {
            list.clear(color::SURFACE);
            if self.rows.borrow().len() == 0 {
                self.draw_empty(&mut list, view);
            } else {
                self.draw_rows(&mut list, view);
            }
            canvas.copy_from(&list);
        }
        if let Some(toast) = &*self.toast.borrow() {
            self.draw_toast(canvas, toast);
        }
    }

    fn draw_rows(&self, canvas: &mut Canvas, view: Area) {
        let s = self.s.get();
        let rows = self.rows.borrow();
        for place in self.places.borrow().iter() {
            let area = Area { y: place.area.y + view.y - self.scroll.at.get(), ..place.area };
            if area.clip(&canvas.area).is_none() {
                continue;
            }
            let Some(index) = place.row else {
                let text = Area::new(area.x + s.px(8.0), area.y + s.px(8.0), area.w - s.px(16.0), s.px(20.0));
                ui::line(canvas, &place.group, text, s.font(12.0, true), color::MUTED);
                continue;
            };
            let selected = index == self.selected.get();
            let lit = selected || self.hover.get() == Some(index);
            if lit {
                let fill = if selected { color::SELECTED } else { color::BACKGROUND };
                ui::draw_box(canvas, area, 12.0, s, fill, None);
            }
            match &*rows {
                Rows::Clips(rows) => self.draw_clip(canvas, area, &rows[index], index, lit),
                Rows::Snippets(rows) => {
                    self.draw_text_row(canvas, area, s.px(8.0), &rows[index].title, &flat(&rows[index].content), index);
                }
                Rows::Shots(rows) => self.draw_shot(canvas, area, &rows[index]),
            }
        }
        self.scroll.draw(canvas, s);
    }

    fn draw_text_row(&self, canvas: &mut Canvas, area: Area, left: i32, main: &str, sub: &str, index: usize) {
        let s = self.s.get();
        let mut right = area.right() - s.px(8.0);
        if index < 9 {
            let text = format!("Ctrl {}", index + 1);
            let y = area.y + (area.h - s.px(20.0)) / 2;
            right -= ui::draw_chip(canvas, &text, (right, true), y, s, color::SURFACE, color::MUTED) + s.px(12.0);
        }
        let x = area.x + left;
        ui::line(canvas, main, Area::new(x, area.y + s.px(8.0), right - x, s.px(20.0)), s.font(14.0, true), color::FOREGROUND);
        ui::line(canvas, sub, Area::new(x, area.y + s.px(28.0), right - x, s.px(16.0)), s.font(12.0, false), color::MUTED);
    }

    fn draw_clip(&self, canvas: &mut Canvas, area: Area, clip: &ClipRow, index: usize, lit: bool) {
        let s = self.s.get();
        let tile = Area::new(area.x + s.px(8.0), area.y + s.px(7.0), s.px(38.0), s.px(38.0));
        ui::draw_box(canvas, tile, 8.0, s, if lit { color::SURFACE } else { color::BACKGROUND }, None);
        let files: Vec<&str> = clip.preview.split('\n').map(|p| p.rsplit('\\').next().unwrap_or(p)).collect();
        let (icon, main) = match clip.kind {
            ClipKind::Image => ("", format!("Ảnh {} × {}", clip.width, clip.height)),
            ClipKind::Files if files.len() > 1 => ("file", format!("{} tệp: {}", files.len(), files.join(", "))),
            ClipKind::Files => ("file", files[0].to_owned()),
            ClipKind::Text => ("text", flat(&clip.preview)),
        };
        if clip.kind == ClipKind::Image {
            self.draw_tile(canvas, TileSource::Clip(clip.id.clone()), 0, tile);
        } else {
            ui::draw_icon(canvas, icon, tile.center(s.px(18.0)), color::MUTED);
        }
        let when = ago(clip.used_at);
        let sub = if clip.source.is_empty() { when } else { format!("{} · {when}", clip.source) };
        self.draw_text_row(canvas, area, s.px(58.0), &main, &sub, index);
    }

    fn draw_shot(&self, canvas: &mut Canvas, area: Area, shot: &Shot) {
        let s = self.s.get();
        let picture = Area::new(area.x + s.px(6.0), area.y + s.px(6.0), area.w - s.px(12.0), s.px(112.0));
        ui::draw_box(canvas, picture, 8.0, s, color::BACKGROUND, Some(color::BORDER_STRONG));
        self.draw_tile(canvas, TileSource::Shot(shot.id.clone()), shot.updated_at, picture.grow(-s.px(1.0)));
        let line = Area::new(picture.x + s.px(2.0), picture.bottom() + s.px(4.0), picture.w - s.px(4.0), s.px(16.0));
        let font = s.font(12.0, false);
        ui::line(canvas, &ago(shot.created_at), line, font, color::MUTED);
        let size = format!("{} × {}", shot.width, shot.height);
        let width = text_size(&size, font).0 + s.px(2.0);
        ui::line(canvas, &size, Area::new(line.right() - width, line.y, width, line.h), font, color::MUTED);
    }

    fn draw_tile(&self, canvas: &mut Canvas, source: TileSource, version: i64, area: Area) {
        let key = (source, version);
        let found = self.tiles.borrow().get(&key).cloned();
        match found {
            Some(Some(image)) => {
                let (w, h) = (image.width as i32, image.height as i32);
                let place = Area::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h);
                let radius = 7.0 * self.s.get().0;
                canvas.image(&image, place, &rounded(place.x as f32, place.y as f32, w as f32, h as f32, radius));
            }
            Some(None) => {}
            None => {
                let mut wanted = self.wanted.borrow_mut();
                if !wanted.contains(&key) {
                    wanted.push(key);
                }
            }
        }
    }

    /// Doc anh nho o luong rieng: lan dau phai thu nho tu anh goc, co the mat ca tram mili giay.
    fn fetch_tiles(&self) {
        let wanted = self.wanted.take();
        if wanted.is_empty() || self.loading.replace(true) {
            return;
        }
        let (app, s) = (self.app.clone(), self.s.get());
        let width = (s.px(SIZE.0) - s.px(8.0) * 3) / 2 - s.px(14.0);
        std::thread::spawn(move || {
            let load = |source: &TileSource| match source {
                TileSource::Clip(_) => app.tile(source, s.px(38.0) as u32, s.px(38.0) as u32),
                TileSource::Shot(_) => app.tile(source, width as u32, s.px(110.0) as u32),
            };
            let loaded: Vec<_> = wanted.into_iter().map(|key| (load(&key.0).ok(), key)).collect();
            on_ui(move |shell| {
                if let Some(board) = shell.board() {
                    board.keep_tiles(loaded);
                }
            });
        });
    }

    fn keep_tiles(&self, loaded: Vec<(Option<Small>, (TileSource, i64))>) {
        let mut tiles = self.tiles.borrow_mut();
        // Chi giu vua du vai man danh sach; cuon xa thi doc lai tu dia.
        if tiles.len() + loaded.len() > 32 {
            tiles.clear();
        }
        tiles.extend(loaded.into_iter().map(|(image, key)| (key, image.map(Rc::new))));
        drop(tiles);
        self.loading.set(false);
        ui::refresh(self.window.get(), Some(self.scroll.view.get()));
    }

    fn draw_empty(&self, canvas: &mut Canvas, view: Area) {
        let s = self.s.get();
        let query = ui::text_of(self.controls().query).trim().to_owned();
        let (title, text) = match (self.list.get(), query.is_empty()) {
            (List::Shots, false) => (format!("Không thấy “{query}”"), "Gõ ngày chụp, ví dụ 24/12.".to_owned()),
            (_, false) => (format!("Không thấy “{query}”"), "Thử từ ngắn hơn. Gõ không dấu vẫn tìm được.".into()),
            (List::Clips, _) => (
                "Chưa có gì trong clipboard".into(),
                "Copy chữ, ảnh hay tệp ở bất kỳ đâu, chúng sẽ hiện ở đây.".into(),
            ),
            (List::Snippets, _) => (
                "Chưa có cụm nào".into(),
                "Bấm “Thêm cụm”, hoặc sang Clipboard chọn một dòng rồi bấm Ghim.".into(),
            ),
            (List::Shots, _) => {
                let labels = keys::labels(&self.app.settings().hotkey_region).join(" + ");
                let key = if labels.is_empty() { "phím chụp" } else { &labels };
                ("Chưa có ảnh nào".into(), format!("Bấm {key} để chụp vùng màn hình đầu tiên."))
            }
        };
        let width = view.w - s.px(80.0);
        let height = text_height(&text, s.font(14.0, false), width);
        let y = view.y + (view.h - s.px(28.0) - height) / 2;
        ui::centered(canvas, &title, Area::new(view.x + s.px(40.0), y, width, s.px(24.0)), s.font(16.0, true), color::FOREGROUND);
        let area = Area::new(view.x + s.px(40.0), y + s.px(28.0), width, height + s.px(4.0));
        canvas.text(&text, area, s.font(14.0, false), color::MUTED, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
    }

    fn draw_toast(&self, canvas: &mut Canvas, toast: &Toast) {
        let (s, area) = (self.s.get(), self.toast_area());
        ui::draw_box(canvas, area, 12.0, s, color::TOAST, None);
        let left = Area::new(area.x + s.px(14.0), area.y, area.w - s.px(28.0), area.h);
        if toast.undo.is_some() {
            let width = left.w - self.controls().undo.fit(s, 10.0);
            ui::line(canvas, &toast.text, Area { w: width, ..left }, s.font(14.0, false), color::SURFACE);
        } else {
            let font = s.font(14.0, false);
            let height = text_height(&toast.text, font, left.w);
            let text = Area::new(left.x, area.y + (area.h - height) / 2, left.w, height + s.px(4.0));
            canvas.text(&toast.text, text, font, color::SURFACE, DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
        }
    }

    fn draw_form(&self, canvas: &mut Canvas) {
        let (c, s) = (self.controls(), self.s.get());
        let form = self.form.borrow();
        let Some(form) = form.as_ref() else { return };
        let title = if form.id.is_some() { "Sửa cụm" } else { "Ghim cụm mới" };
        ui::line(canvas, title, s.area(56.0, 12.0, 360.0, 36.0), s.font(16.0, true), color::FOREGROUND);
        let fields = [("Nội dung", 64.0, 202.0, c.content), ("Tên cụm", 308.0, 40.0, c.title), ("Nhóm", 390.0, 40.0, c.group)];
        for (label, y, height, edit) in fields {
            ui::line(canvas, label, s.area(16.0, y, 408.0, 20.0), s.font(14.0, true), color::FOREGROUND);
            ui::draw_field(canvas, s.area(16.0, y + 26.0, 408.0, height), ui::has_focus(edit), s);
        }
        if !form.error.is_empty() {
            ui::line(canvas, &form.error, s.area(16.0, 468.0, 408.0, 20.0), s.font(14.0, false), color::DANGER);
        }
        self.rule(canvas, LIST.1);
    }

    // ---- Chuot va phim ----

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let view = self.scroll.view.get();
        if self.is_editing() || !view.has(x, y) {
            return None;
        }
        let y = y - view.y + self.scroll.at.get();
        self.places.borrow().iter().find(|p| p.area.has(x, y)).and_then(|p| p.row)
    }

    fn set_hover(&self, row: Option<usize>) {
        if self.hover.replace(row) != row {
            ui::refresh(self.window.get(), Some(self.scroll.view.get()));
        }
    }

    pub fn wheel(&self, delta: i32) {
        if !self.is_editing() && self.scroll.by(-delta * self.s.get().px(120.0) / 120) {
            self.hover.set(None);
            ui::refresh(self.window.get(), Some(self.scroll.view.get()));
        }
    }

    fn command(&self, command: u16) {
        match command {
            id::SETTINGS => shell().open_settings_from_board(),
            id::TABS..id::ADD => self.switch(TABS[(command - id::TABS) as usize].0),
            id::ADD => self.open_form(None, "", "", ""),
            id::PASTE => self.paste(false),
            id::COPY => self.copy(),
            id::PIN => self.pin(),
            id::EDIT => self.edit(),
            id::FOLDER => {
                if let Some((_, id)) = self.target() {
                    self.try_out(self.app.reveal_shot(&id));
                }
            }
            id::TRASH => self.remove(),
            id::UNDO => self.restore(),
            id::BACK | id::CANCEL => self.close_form(),
            id::SAVE => self.submit(),
            id::GROUPS => self.pick_group(),
            _ => {}
        }
    }

    pub fn key(&self, message: &MSG) -> bool {
        if message.message != WM_KEYDOWN {
            return false;
        }
        let (key, bits) = (VIRTUAL_KEY(message.wParam.0 as u16), ui::held_bits());
        let (ctrl, shift) = (bits & 3 == 2, bits & 4 != 0);
        let c = self.controls();
        if self.is_editing() {
            let in_line = ui::has_focus(c.title) || ui::has_focus(c.group);
            match key {
                VK_ESCAPE => self.close_form(),
                VK_RETURN if ctrl || in_line => self.submit(),
                VK_TAB => ui::move_focus(self.window.get(), shift),
                VK_DOWN if ui::has_focus(c.group) => self.pick_group(),
                _ => return false,
            }
            return true;
        }
        let list = self.list.get();
        let line = if list == List::Shots { 2 } else { 1 };
        let (start, end) = ui::selection(c.query);
        let length = unsafe { GetWindowTextLengthW(c.query) } as usize;
        if ctrl {
            match key.0 as u8 as char {
                'P' => self.pin(),
                'E' => self.edit(),
                'C' if start == end => self.copy(),
                '1'..='9' | 'a'..='i' => {
                    // Hang so o tren (0x31..) va ban phim so (0x61..).
                    let index = (key.0 as usize & 0x0F) - 1;
                    if index < self.rows.borrow().len() {
                        self.select(index);
                        self.paste(shift);
                    }
                }
                _ => return false,
            }
            return true;
        }
        match key {
            VK_DOWN => self.step(line),
            VK_UP => self.step(-line),
            VK_NEXT => self.step(8),
            VK_PRIOR => self.step(-8),
            VK_RIGHT if list == List::Shots && length == 0 => self.step(1),
            VK_LEFT if list == List::Shots && length == 0 => self.step(-1),
            VK_RETURN => self.paste(shift),
            VK_ESCAPE if length > 0 => ui::set_text(c.query, ""),
            VK_ESCAPE => shell().hide_board(),
            VK_TAB => {
                let at = TABS.iter().position(|t| t.0 == list).unwrap_or(0);
                self.switch(TABS[(at + if shift { 2 } else { 1 }) % 3].0);
            }
            VK_DELETE if start == length && end == length => self.remove(),
            _ => return false,
        }
        true
    }
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Window for Board {
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        // Tin nhan luc cua so dang duoc tao, chua co nut nao.
        self.controls.get()?;
        match message {
            WM_PAINT => self.paint(),
            // Huy cua so ngay giua luc Windows dang chuyen tieu diem thi cua so sap len truoc bi mat luot, nen lam sau.
            WM_ACTIVATE if w.0 & 0xFFFF == WA_INACTIVE as usize => on_ui(|shell| shell.leave_board()),
            WM_ACTIVATE => return None,
            WM_COMMAND => {
                let (command, code) = (w.0 as u16, (w.0 >> 16) as u32);
                match (command, code) {
                    (id::QUERY, EN_CHANGE) => {
                        if !self.is_editing() {
                            self.load(false);
                        }
                    }
                    (_, EN_SETFOCUS | EN_KILLFOCUS) => ui::refresh(window, None),
                    (id::QUERY | id::CONTENT..=id::GROUP, _) => {}
                    (command, 0) => self.command(command),
                    _ => {}
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = ui::mouse(l);
                if !self.is_editing() && self.scroll.press(x, y, self.s.get()) {
                    unsafe { SetCapture(window) };
                    ui::refresh(window, Some(self.scroll.view.get()));
                } else if let Some(row) = self.row_at(x, y) {
                    self.select(row);
                    if message == WM_LBUTTONDBLCLK {
                        self.paste(false);
                    }
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = ui::mouse(l);
                if let Some(moved) = self.scroll.drag(y, self.s.get()) {
                    if moved {
                        ui::refresh(window, Some(self.scroll.view.get()));
                    }
                } else {
                    ui::track_leave(window);
                    self.set_hover(self.row_at(x, y));
                }
            }
            WM_MOUSELEAVE => self.set_hover(None),
            WM_LBUTTONUP => {
                if self.scroll.release() {
                    let _ = unsafe { ReleaseCapture() };
                }
            }
            WM_TIMER if w.0 == TOAST_TIMER => self.hide_toast(),
            WM_CLOSE => shell().hide_board(),
            _ => return None,
        }
        Some(0)
    }
}
