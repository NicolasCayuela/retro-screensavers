//! Settings window and activation of a screensaver.
//!
//! The window draws its own controls (see `ui.rs`) and runs the live preview
//! in-process, so it needs no toolkit and no helper process.

use std::path::Path;
use std::process::{Child, Command};
use std::time::Instant;

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::lock;
use crate::rng::Rng;
use crate::savers::{self, Control, Setting, SAVERS};
use crate::settings::Settings;
use crate::system::{self, current_minutes, current_saver};
use crate::textures;
use crate::ui::{Align, Canvas, Font, Rect};
use crate::Effect;

/// Index of the "None" entry in the list.
const NONE: usize = SAVERS.len();
/// Index of the page about locking the PC.
const LOCK: usize = NONE + 1;

// Colours.
const BACK: u32 = 0x17191E;
const SIDE: u32 = 0x1F2228;
const RAISED: u32 = 0x2C3038;
const HOVER: u32 = 0x383D47;
const TRACK: u32 = 0x3D434E;
const TEXT: u32 = 0xF1F3F5;
const MUTED: u32 = 0x9BA3AF;
const ACCENT: u32 = 0x2DBFB3;
const ACCENT_HOVER: u32 = 0x4AD3C8;
const ON_ACCENT: u32 = 0x07211F;
const ERROR: u32 = 0xFF8A80;
const SELECTION: u32 = 0x1F6F69;
const CLOSE: u32 = 0xC42B1C;

/// Client size and preview, in units of 1/96 inch.
const SIZE: (i32, i32) = (1016, 672);
const PREVIEW: Rect = Rect { x: 392, y: 44, w: 604, h: 340 };

/// Height of the area that moves the window, which has no title bar.
const TOP: i32 = 34;

/// Height of the label above sliders and choices.
const CAPTION: i32 = 22;

/// Gallery of screensavers: panel width, columns, distance between cards.
const PANEL: i32 = 372;
const COLUMNS: i32 = 3;
const CARD: (i32, i32) = (116, 106);
const THUMB: Rect = Rect { x: 0, y: 0, w: 100, h: 56 };

const ICON: Rect = Rect { x: 20, y: 17, w: 24, h: 24 };

/// Asks the window to open a file dialog once it is done with this message.
const WM_PICK: u32 = WM_APP;
/// Asks an open window to show a screensaver, by its index.
const WM_SELECT: u32 = WM_APP + 1;
const FRAME_TIMER: usize = 1;
const RESTART_TIMER: usize = 2;

#[derive(Clone, Copy, PartialEq)]
enum Id {
    Saver(usize),
    /// Index into the options of the screensaver.
    Option(usize),
    Delay,
    Defaults,
    Test,
    Apply,
    Minimize,
    Close,
}

enum Kind {
    Card,
    /// Lowest and highest value, step, and how to show the current one.
    Slider(i32, i32, i32, String),
    Choice(&'static [&'static str]),
    Switch,
    Text(String),
    /// Folder or file to pick; shown like a text.
    Path(String),
    Button,
    /// Minimize or close, in the corner of the window.
    Corner,
}

struct Widget {
    id: Id,
    label: &'static str,
    rect: Rect,
    kind: Kind,
}

struct App {
    hwnd: HWND,
    canvas: Canvas,
    icon: HICON,
    settings: Settings,
    minutes: i32,
    /// The same as last applied.
    applied: (Settings, i32),
    /// Card on show, and the one Windows currently uses.
    saver: usize,
    active: Option<usize>,
    hover: Option<Id>,
    pressed: Option<Id>,
    focus: Id,
    /// Show the focus ring only once the keyboard is used.
    keyboard: bool,
    status: (String, bool),
    thumbs: Vec<Vec<u32>>,
    preview: Option<Box<dyn Effect>>,
    preview_size: (usize, usize),
    last_frame: Instant,
    rng: Rng,
    /// First half of a typed character.
    surrogate: u32,
    /// Position in the focused text field, in characters.
    caret: usize,
    /// The whole text is selected.
    all: bool,
    /// The chosen picture or folder does not exist.
    missing: bool,
    wheel: i32,
    test: Option<Child>,
}

/// Still picture for the list, drawn larger and averaged down.
fn thumbnail(saver: usize, w: usize, h: usize) -> Vec<u32> {
    let id = SAVERS[saver].id;
    if id == "pictures" {
        let picture = textures::landscape();
        let at = |i: usize| picture.sample((i % w) as f32 / w as f32, (i / w) as f32 / h as f32) & 0xFFFFFF;
        return (0..w * h).map(at).collect();
    }
    let mut settings = Settings::default();
    // Larger than usual, to be recognisable.
    for (key, value) in [
        ("flower_size", "100"), ("flying_size", "60"), ("text3d_size", "95"), ("logo_size", "60"), ("dvd_size", "45"),
        ("marquee_size", "28"), ("starfield_count", "150"), ("flywin_count", "120"),
    ] {
        settings.set(key, value);
    }
    let (k, secs) = match id {
        "pipes3d" => (3, 12.0),
        "maze3d" => (3, 1.5),
        "flower3d" => (3, 5.0),
        "flying3d" => (3, 9.0),
        "marquee" => (3, 4.5),
        "text3d" | "logo" => (3, 0.4),
        "dvd" => (3, 1.4),
        _ => (1, 3.0),
    };
    let mut rng = Rng::new(5);
    let mut fx = (SAVERS[saver].make)(w * k, h * k, &settings, &mut rng);
    for _ in 0..(secs * 10.0) as usize {
        fx.update(0.1, &mut rng);
    }
    let px = fx.pixels();
    let average = |i: usize, shift: u32| {
        let first = i / w * k * w * k + i % w * k;
        let sum: u32 = (0..k * k).map(|n| px[first + n / k * w * k + n % k] >> shift & 255).sum();
        sum / (k * k) as u32
    };
    (0..w * h).map(|i| average(i, 16) << 16 | average(i, 8) << 8 | average(i, 0)).collect()
}

/// Lets the user choose a folder or a picture.
fn pick(owner: HWND, folder: bool) -> Option<String> {
    unsafe {
        // Harmless when already done.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if folder {
            dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        } else {
            let kinds = w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff;*.ico");
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: kinds }]).ok()?;
        }
        dialog.Show(owner).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

fn clipboard(owner: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(owner).ok()?;
        let read = || {
            let data = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
            let text = PCWSTR(GlobalLock(data) as *const u16);
            let copy = (!text.is_null()).then(|| text.to_string().ok()).flatten();
            let _ = GlobalUnlock(data);
            copy
        };
        let text = read();
        let _ = CloseClipboard();
        text
    }
}

fn copy_to_clipboard(owner: HWND, text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(owner).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(data) = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2) {
            let to = GlobalLock(data) as *mut u16;
            if !to.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
                let _ = GlobalUnlock(data);
                // The clipboard owns the memory from here on.
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(data.0));
            }
        }
        let _ = CloseClipboard();
    }
}

/// What Windows currently shows when the PC is idle, as a card.
fn active() -> Option<usize> {
    current_saver().or(system::current_file().is_none().then_some(NONE))
}

/// Position of a character in a text, in bytes.
fn byte(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |(at, _)| at)
}

impl App {
    fn options(&self) -> &'static [Setting] {
        if self.saver == LOCK {
            return &savers::LOCK;
        }
        SAVERS.get(self.saver).map_or(&[], |s| s.options)
    }

    fn widgets(&self) -> Vec<Widget> {
        let mut out = Vec::new();
        let mut add = |id, label, [x, y, w, h]: [i32; 4], kind| {
            out.push(Widget { id, label, rect: Rect { x, y, w, h }, kind })
        };
        for (i, label) in SAVERS.iter().map(|s| s.title).chain(["None"]).enumerate() {
            let (column, row) = (i as i32 % COLUMNS, i as i32 / COLUMNS);
            let at = [13 + CARD.0 * column, 54 + CARD.1 * row, CARD.0 - 2, CARD.1 - 10];
            add(Id::Saver(i), label, at, Kind::Card);
        }
        add(Id::Saver(LOCK), "When locked", [13, 602, 3 * CARD.0 - 2, 48], Kind::Card);

        // Options fill two columns, row by row; long choices take a whole row.
        let mut cell = 0;
        for (i, option) in self.options().iter().enumerate() {
            let text = self.settings.text(option.key).to_string();
            let named = |empty: &str| {
                let name = Path::new(&text).file_name().map(|n| n.to_string_lossy().into_owned());
                name.unwrap_or(if text.is_empty() { empty.into() } else { text.clone() })
            };
            let (h, kind) = match option.control {
                Control::Number(min, max, step, _, unit) => (46, Kind::Slider(min, max, step, text + unit)),
                Control::Choice(names, _) => (52, Kind::Choice(names)),
                Control::Switch(_) => (46, Kind::Switch),
                Control::Text(..) => (52, Kind::Text(text)),
                Control::Folder => (52, Kind::Path(named("Your pictures folder"))),
                Control::Picture => (52, Kind::Path(named("Built-in logo"))),
            };
            let wide = matches!(kind, Kind::Choice(names) if names.len() > 5);
            if wide {
                cell += cell % 2;
            }
            let (x, y) = (PREVIEW.x + 314 * (cell % 2), 398 + 57 * (cell / 2));
            add(Id::Option(i), option.label, [x, y, if wide { 604 } else { 290 }, h], kind);
            cell += if wide { 2 } else { 1 };
        }

        if self.saver == LOCK {
            add(Id::Defaults, "Reset", [798, 602, 80, 36], Kind::Button);
        } else if self.saver != NONE {
            let unit = if self.minutes == 1 { "minute" } else { "minutes" };
            let shown = format!("{} {unit}", self.minutes);
            add(Id::Delay, "Start after", [392, 590, 230, 46], Kind::Slider(1, 60, 1, shown));
            add(Id::Defaults, "Reset", [648, 602, 80, 36], Kind::Button);
            add(Id::Test, "Full-screen test", [738, 602, 140, 36], Kind::Button);
        }
        add(Id::Apply, "Apply", [888, 602, 108, 36], Kind::Button);
        add(Id::Minimize, "", [SIZE.0 - 92, 0, 46, TOP], Kind::Corner);
        add(Id::Close, "", [SIZE.0 - 46, 0, 46, TOP], Kind::Corner);
        out
    }

    /// Slider position, chosen item, or switch state.
    fn value(&self, id: Id) -> i32 {
        match id {
            Id::Option(i) => self.settings.int(self.options()[i].key),
            _ => self.minutes,
        }
    }

    fn set_value(&mut self, id: Id, v: i32) {
        if self.value(id) == v {
            return;
        }
        if let Id::Option(i) = id {
            self.set_text(i, &v.to_string());
        } else {
            self.minutes = v;
            self.status.0.clear();
        }
    }

    fn set_text(&mut self, option: usize, text: &str) {
        self.settings.set(self.options()[option].key, text);
        self.status.0.clear();
        // Let a dragged slider settle first.
        unsafe { SetTimer(self.hwnd, RESTART_TIMER, 250, None) };
    }

    /// The text field that gets what is typed.
    fn field(&self) -> Option<usize> {
        match self.focus {
            Id::Option(i) if matches!(self.options().get(i)?.control, Control::Text(..)) => Some(i),
            _ => None,
        }
    }

    fn focus_on(&mut self, id: Id) {
        self.focus = id;
        self.all = false;
        if let Some(i) = self.field() {
            self.caret = self.settings.text(self.options()[i].key).chars().count();
        }
    }

    /// How far a long text is moved to the left to keep the caret in sight.
    fn text_offset(&self, text: &str, width: i32) -> i32 {
        (self.canvas.text_width(&text[..byte(text, self.caret)], Font::Body) - (width - 2)).max(0)
    }

    fn place_caret(&mut self, w: &Widget, x: i32) {
        let Kind::Text(text) = &w.kind else { return };
        let inner = text_area(w.rect);
        let x = x - inner.x + self.text_offset(text, inner.w);
        let far = |i: &usize| (self.canvas.text_width(&text[..byte(text, *i)], Font::Body) - x).abs();
        self.caret = (0..=text.chars().count()).min_by_key(far).unwrap_or(0);
        self.all = false;
    }

    fn typed(&mut self, c: u32) {
        let Some(i) = self.field() else { return };
        let mut text = self.settings.text(self.options()[i].key).to_string();
        let insert = match c {
            // Ctrl+A, C, X, V.
            1 => return self.all = !text.is_empty(),
            3 | 24 if !self.all => return,
            3 => return copy_to_clipboard(self.hwnd, &text),
            24 => {
                copy_to_clipboard(self.hwnd, &text);
                String::new()
            }
            22 => clipboard(self.hwnd).unwrap_or_default().replace("\r\n", " ").replace(['\r', '\n', '\t'], " "),
            // Backspace, and the word before with Ctrl.
            8 | 127 if !self.all => {
                let end = byte(&text, self.caret);
                let start = if c == 8 {
                    byte(&text, self.caret.saturating_sub(1))
                } else {
                    text[..end].trim_end().rfind(' ').map_or(0, |at| at + 1)
                };
                self.caret = text[..start].chars().count();
                text.replace_range(start..end, "");
                return self.set_text(i, &text);
            }
            8 | 127 => String::new(),
            // Characters outside the basic plane come in two halves.
            0xD800..=0xDBFF => return self.surrogate = c,
            0xDC00..=0xDFFF => {
                let c = 0x10000 + ((self.surrogate & 0x3FF) << 10) + (c & 0x3FF);
                char::from_u32(c).map_or(String::new(), String::from)
            }
            _ => match char::from_u32(c).filter(|c| !c.is_control()) {
                Some(c) => c.into(),
                None => return,
            },
        };
        if std::mem::take(&mut self.all) {
            text.clear();
            self.caret = 0;
        }
        text.insert_str(byte(&text, self.caret), &insert);
        self.set_text(i, &text);
        let length = self.settings.text(self.options()[i].key).chars().count();
        self.caret = (self.caret + insert.chars().count()).min(length);
    }

    /// Keys that move in a text field or change it; false for others.
    fn edit(&mut self, key: VIRTUAL_KEY) -> bool {
        let Some(i) = self.field() else { return false };
        let mut text = self.settings.text(self.options()[i].key).to_string();
        let n = text.chars().count();
        let (shift, control) = unsafe { (GetKeyState(VK_SHIFT.0 as i32) < 0, GetKeyState(VK_CONTROL.0 as i32) < 0) };
        self.caret = match key {
            VK_LEFT if self.all => 0,
            VK_RIGHT if self.all => n,
            VK_LEFT => self.caret.saturating_sub(1),
            VK_RIGHT => (self.caret + 1).min(n),
            VK_HOME | VK_UP => 0,
            VK_END | VK_DOWN => n,
            VK_DELETE if self.all => {
                self.typed(8);
                return true;
            }
            VK_DELETE => {
                text.replace_range(byte(&text, self.caret)..byte(&text, self.caret + 1), "");
                self.set_text(i, &text);
                return true;
            }
            VK_INSERT if shift || control => {
                self.typed(if shift { 22 } else { 3 });
                return true;
            }
            _ => return false,
        };
        self.all = false;
        true
    }

    fn restart_preview(&mut self) {
        let _ = unsafe { KillTimer(self.hwnd, RESTART_TIMER) };
        let r = self.canvas.scaled(PREVIEW);
        self.missing = self.options().iter().any(|o| {
            let path = self.settings.text(o.key);
            matches!(o.control, Control::Folder | Control::Picture) && !path.is_empty() && !Path::new(path).exists()
        });
        self.preview = None;
        if self.saver >= NONE {
            let _ = unsafe { KillTimer(self.hwnd, FRAME_TIMER) };
            return;
        }
        self.preview_size = (r.w as usize, r.h as usize);
        let (w, h) = self.preview_size;
        self.preview = Some((SAVERS[self.saver].make)(w, h, &self.settings, &mut self.rng));
        self.last_frame = Instant::now();
        unsafe { SetTimer(self.hwnd, FRAME_TIMER, 10, None) };
    }

    fn next_frame(&mut self) {
        let Some(fx) = &mut self.preview else { return };
        if unsafe { IsIconic(self.hwnd) }.as_bool() {
            self.last_frame = Instant::now();
            unsafe { SetTimer(self.hwnd, FRAME_TIMER, 500, None) };
            return;
        }
        let dt = self.last_frame.elapsed().as_secs_f64().min(0.25);
        self.last_frame = Instant::now();
        let changed = fx.update(dt, &mut self.rng);
        let wait = (fx.frame_secs() * 1000.0).max(10.0) as u32;
        unsafe { SetTimer(self.hwnd, FRAME_TIMER, wait, None) };
        if changed {
            self.draw_preview();
            let r = self.canvas.scaled(PREVIEW);
            let r = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
            let _ = unsafe { InvalidateRect(self.hwnd, Some(&r), false) };
        }
    }

    fn draw_preview(&mut self) {
        if let Some(fx) = &self.preview {
            let (w, h) = self.preview_size;
            self.canvas.image(PREVIEW, fx.pixels(), w, h, 10);
        }
    }

    /// Whether this page differs from what was last applied.
    fn changed(&self) -> bool {
        let (settings, minutes) = &self.applied;
        self.options().iter().any(|o| settings.text(o.key) != self.settings.text(o.key))
            || self.saver < NONE && self.minutes != *minutes
    }

    fn redraw(&mut self) {
        let changed = self.changed();
        self.canvas.clear(BACK);
        self.canvas.fill(Rect { x: 0, y: 0, w: PANEL, h: SIZE.1 }, 0, SIDE);
        let c = &mut self.canvas;
        c.icon(ICON, self.icon);
        c.text(Rect { x: 52, y: 10, w: PANEL - 64, h: 36 }, "Classic Screensavers", Font::Title, TEXT, Align::Left);
        if self.saver == NONE {
            c.fill(PREVIEW, 10, 0x0D0E11);
            c.text(PREVIEW, "The screen will stay as it is when you are away.", Font::Body, MUTED, Align::Center);
            if self.applied.0.on("lock_on") {
                let below = Rect { y: PREVIEW.y + 32, ..PREVIEW };
                c.text(below, "\"When locked\" does nothing without a screensaver.", Font::Body, MUTED, Align::Center);
            }
        } else if self.saver == LOCK {
            c.fill(PREVIEW, 10, 0x0D0E11);
            let hours = self.settings.int("lock_most");
            let lines = [
                ("Lock the PC, see the screensaver", Font::Title, TEXT),
                ("Press Win+L and it starts right away.", Font::Body, TEXT),
                (&*format!("After {hours} h the PC goes to sleep."), Font::Body, TEXT),
                ("On battery, the screen turns off as usual.", Font::Body, MUTED),
                ("The PC stays locked until you sign in again.", Font::Body, MUTED),
            ];
            for (i, (line, font, color)) in lines.into_iter().enumerate() {
                let y = PREVIEW.y + 82 + 34 * i as i32;
                c.text(Rect { y, h: 32, ..PREVIEW }, line, font, color, Align::Center);
            }
        } else {
            c.fill(Rect { x: PREVIEW.x, y: 576, w: 604, h: 1 }, 0, RAISED);
        }
        let line = Rect { x: PREVIEW.x, y: 643, w: 604, h: 22 };
        if self.status.0.is_empty() && changed {
            c.text(line, "Not applied yet", Font::Body, MUTED, Align::Right);
        } else {
            let color = if self.status.1 { ACCENT } else { ERROR };
            c.text(line, &self.status.0, Font::Body, color, Align::Right);
        }
        self.draw_preview();
        // The focused one comes last, as its ring reaches over its neighbours.
        let (last, others): (Vec<_>, Vec<_>) = self.widgets().into_iter().partition(|w| w.id == self.focus);
        for w in others.iter().chain(&last) {
            self.draw_widget(w);
        }
        let _ = unsafe { InvalidateRect(self.hwnd, None, false) };
    }

    fn draw_widget(&mut self, w: &Widget) {
        let r = w.rect;
        let hover = self.hover == Some(w.id);
        let value = if matches!(w.id, Id::Option(_) | Id::Delay) { self.value(w.id) } else { 0 };
        let typing = self.focus == w.id;
        let down = hover && self.pressed == Some(w.id);
        let offset = match &w.kind {
            Kind::Text(text) if typing => self.text_offset(text, text_area(r).w),
            _ => 0,
        };
        let key = self.option_key(w.id);
        let c = &mut self.canvas;
        if self.keyboard && self.focus == w.id {
            let ring = Rect { x: r.x - 4, y: r.y - 4, w: r.w + 8, h: r.h + 8 };
            c.fill(ring, 10, TEXT);
            let inner = Rect { x: r.x - 2, y: r.y - 2, w: r.w + 4, h: r.h + 4 };
            c.fill(inner, 8, if matches!(w.kind, Kind::Card) { SIDE } else { BACK });
        }
        let caption = Rect { h: 20, ..r };
        match &w.kind {
            Kind::Card => {
                let chosen = w.id == Id::Saver(self.saver);
                if chosen {
                    c.fill(r, 8, ACCENT);
                    c.fill(Rect { x: r.x + 2, y: r.y + 2, w: r.w - 4, h: r.h - 4 }, 6, RAISED);
                } else {
                    let rest = if w.id == Id::Saver(LOCK) { RAISED } else { SIDE };
                    c.fill(r, 8, if hover { HOVER } else { rest });
                }
                let color = if chosen || hover { TEXT } else { MUTED };
                if w.id == Id::Saver(LOCK) {
                    if self.applied.0.on("lock_on") {
                        let r = Rect { x: r.x + r.w - 44, y: r.y + 15, w: 32, h: 18 };
                        c.fill(r, 9, ACCENT);
                        c.text(r, "On", Font::Small, ON_ACCENT, Align::Center);
                    }
                    c.text(r, w.label, Font::Strong, color, Align::Center);
                    return;
                }
                let at = Rect { x: r.x + 7, y: r.y + 7, ..THUMB };
                if let Id::Saver(i @ 0..NONE) = w.id {
                    let size = c.scaled(THUMB);
                    c.image(at, &self.thumbs[i], size.w as usize, size.h as usize, 5);
                } else {
                    c.fill(at, 5, 0);
                }
                if w.id == Id::Saver(self.active.unwrap_or(usize::MAX)) {
                    let r = Rect { x: at.x + at.w - 48, y: at.y + 4, w: 44, h: 18 };
                    c.fill(r, 9, ACCENT);
                    c.text(r, "In use", Font::Small, ON_ACCENT, Align::Center);
                }
                let below = Rect { y: r.y + 66, h: 26, ..r };
                c.text(below, w.label, Font::Small, color, Align::Center);
            }
            Kind::Slider(min, max, _, shown) => {
                c.text(caption, w.label, Font::Body, MUTED, Align::Left);
                c.text(caption, shown, Font::Strong, TEXT, Align::Right);
                let x = (r.w - KNOB) * (value - min) / (max - min);
                let line = Rect { x: r.x, y: r.y + 33, w: r.w, h: 4 };
                c.fill(line, 2, TRACK);
                c.fill(Rect { w: x + KNOB / 2, ..line }, 2, ACCENT);
                let knob = if hover || self.pressed == Some(w.id) { ACCENT_HOVER } else { TEXT };
                c.fill(Rect { x: r.x + x, y: r.y + 35 - KNOB / 2, w: KNOB, h: KNOB }, KNOB / 2, knob);
            }
            Kind::Choice(items) => {
                c.text(caption, w.label, Font::Body, MUTED, Align::Left);
                let bar = Rect { y: r.y + 24, h: 28, ..r };
                c.fill(bar, 6, RAISED);
                let each = (r.w - 4) / items.len() as i32;
                for (i, item) in items.iter().enumerate() {
                    let cell = Rect { x: r.x + 2 + each * i as i32, y: bar.y + 2, w: each, h: 24 };
                    let on = i as i32 == value;
                    if on {
                        c.fill(cell, 5, ACCENT);
                    }
                    let (font, color) = if on { (Font::Strong, ON_ACCENT) } else { (Font::Body, TEXT) };
                    c.text(cell, item, font, color, Align::Center);
                }
            }
            Kind::Text(text) | Kind::Path(text) => {
                c.text(caption, w.label, Font::Body, MUTED, Align::Left);
                let field = matches!(w.kind, Kind::Text(_));
                let r = Rect { y: r.y + 24, h: 28, ..r };
                let edge = if field && typing { ACCENT } else if hover { HOVER } else { RAISED };
                c.fill(r, 6, edge);
                c.fill(Rect { x: r.x + 1, y: r.y + 1, w: r.w - 2, h: r.h - 2 }, 5, if field { SIDE } else { edge });
                let inner = text_area(w.rect);
                if !field {
                    let color = if self.missing { ERROR } else { TEXT };
                    let name = Rect { w: inner.w - 116, ..inner };
                    c.text(name, &if self.missing { format!("Not found: {text}") } else { text.clone() }, Font::Body, color, Align::Left);
                    c.text(inner, "Browse\u{2026}", Font::Strong, ACCENT, Align::Right);
                    if !self.settings.text(key).is_empty() {
                        c.text(Rect { w: inner.w - 70, ..inner }, "Clear", Font::Strong, ACCENT, Align::Right);
                    }
                } else if typing {
                    let caret = c.text_width(&text[..byte(text, self.caret)], Font::Body) - offset;
                    if self.all {
                        let w = (c.text_width(text, Font::Body) - offset).min(inner.w);
                        c.fill(Rect { y: inner.y + 5, h: 18, w, ..inner }, 0, SELECTION);
                    }
                    c.text_from(inner, text, Font::Body, TEXT, offset);
                    c.fill(Rect { x: inner.x + caret, y: inner.y + 6, w: 1, h: 16 }, 0, ACCENT);
                } else {
                    c.text(inner, text, Font::Body, TEXT, Align::Left);
                }
            }
            Kind::Switch => {
                let on = value != 0;
                let base = Rect { x: r.x, y: r.y + 13, w: 38, h: 20 };
                let color = match (on, hover) {
                    (true, false) => ACCENT,
                    (true, true) => ACCENT_HOVER,
                    (false, false) => TRACK,
                    (false, true) => HOVER,
                };
                c.fill(base, 10, color);
                let x = base.x + if on { 21 } else { 3 };
                c.fill(Rect { x, y: base.y + 3, w: 14, h: 14 }, 7, if on { ON_ACCENT } else { TEXT });
                c.text(Rect { x: r.x + 50, w: r.w - 50, ..r }, w.label, Font::Body, TEXT, Align::Left);
            }
            Kind::Button => {
                let (color, text) = match (w.id == Id::Apply, hover && !down) {
                    (true, _) if down => (SELECTION, TEXT),
                    (false, _) if down => (SIDE, TEXT),
                    (true, false) => (ACCENT, ON_ACCENT),
                    (true, true) => (ACCENT_HOVER, ON_ACCENT),
                    (false, false) => (RAISED, TEXT),
                    (false, true) => (HOVER, TEXT),
                };
                c.fill(r, 6, color);
                c.text(r, w.label, Font::Strong, text, Align::Center);
            }
            Kind::Corner => {
                if hover {
                    c.fill(r, 0, if w.id == Id::Close { CLOSE } else { HOVER });
                }
                let color = if hover { TEXT } else { MUTED };
                if w.id == Id::Close {
                    c.cross(r, 10, color);
                } else {
                    c.fill(Rect { x: r.x + 18, y: r.y + r.h / 2, w: 10, h: 1 }, 0, color);
                }
            }
        }
    }

    fn option_key(&self, id: Id) -> &'static str {
        let Id::Option(i) = id else { return "" };
        self.options()[i].key
    }

    /// Mouse position in layout units.
    fn point(&self, lp: LPARAM) -> (i32, i32) {
        let at = |v: isize| (v as i16 as f32 / self.canvas.scale) as i32;
        (at(lp.0), at(lp.0 >> 16))
    }

    fn hit(&self, (x, y): (i32, i32)) -> Option<Widget> {
        self.widgets().into_iter().find(|w| {
            let r = w.rect;
            (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
        })
    }

    fn drag(&mut self, x: i32) {
        let Some(w) = self.widgets().into_iter().find(|w| Some(w.id) == self.pressed) else { return };
        if let Kind::Slider(min, max, step, _) = w.kind {
            let t = (x - w.rect.x - KNOB / 2) as f32 / (w.rect.w - KNOB) as f32;
            let steps = (t.clamp(0.0, 1.0) * (max - min) as f32 / step as f32).round() as i32;
            self.set_value(w.id, min + steps * step);
        }
    }

    /// `x` is where a widget was clicked, if by mouse.
    fn activate(&mut self, w: &Widget, x: Option<i32>) {
        match w.id {
            Id::Saver(i) if i != self.saver => {
                self.saver = i;
                // The options of the previous one are gone.
                self.focus_on(w.id);
                self.status.0.clear();
                self.restart_preview();
            }
            Id::Option(_) => match &w.kind {
                Kind::Switch => self.set_value(w.id, 1 - self.value(w.id)),
                Kind::Choice(names) => {
                    let n = names.len() as i32;
                    let next = |x: i32| ((x - w.rect.x) * n / w.rect.w).clamp(0, n - 1);
                    self.set_value(w.id, x.map_or((self.value(w.id) + 1) % n, next));
                }
                Kind::Path(_) if x.is_some_and(|x| (w.rect.x + w.rect.w - 116..w.rect.x + w.rect.w - 74).contains(&x)) => {
                    let Id::Option(i) = w.id else { return };
                    self.set_text(i, "");
                }
                Kind::Path(_) => drop(unsafe { PostMessageW(self.hwnd, WM_PICK, WPARAM(0), LPARAM(0)) }),
                _ => {}
            },
            Id::Defaults => {
                for option in self.options() {
                    self.settings.set(option.key, &option.default());
                }
                self.minutes = if self.saver < NONE { 5 } else { self.minutes };
                self.status.0.clear();
                self.restart_preview();
            }
            // One at a time.
            Id::Test if self.test.as_mut().is_some_and(|t| matches!(t.try_wait(), Ok(None))) => {}
            Id::Test => {
                let started = system::install(&format!("{}.scr", SAVERS[self.saver].id)).and_then(|path| {
                    Command::new(path).arg("/s").env(Settings::ENV, self.settings.to_text()).spawn()
                });
                match started {
                    Ok(child) => self.test = Some(child),
                    Err(e) => self.status = (format!("Could not start: {e}"), false),
                }
            }
            Id::Apply => self.apply(),
            Id::Minimize | Id::Close => {
                let command = if w.id == Id::Close { SC_CLOSE } else { SC_MINIMIZE };
                let _ = unsafe { PostMessageW(self.hwnd, WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) };
            }
            _ => {}
        }
    }

    fn apply(&mut self) {
        // Saves this page only; another window may have changed the others.
        let mut saved = Settings::load();
        for option in self.options() {
            saved.set(option.key, self.settings.text(option.key));
        }
        let done = saved.save().map_err(|e| e.to_string());
        self.applied.0 = saved;
        if self.saver == LOCK {
            let on = self.settings.on("lock_on");
            let result = match done.and_then(|()| lock::enable(on).map_err(|e| e.message())) {
                Ok(()) if !on => ("Turned off.".into(), true),
                Ok(()) if lock::blocked() => ("Turned off in the Startup apps of Windows. Turn it on there.".into(), false),
                Ok(()) if system::current_file().is_none() => ("Saved. Now choose a screensaver and apply it.".into(), true),
                Ok(()) => ("Saved. Lock the PC to see it.".into(), true),
                Err(e) => (format!("Could not apply: {e}"), false),
            };
            self.status = result;
            // What Windows really does counts.
            self.applied.0.set("lock_on", if lock::enabled() { "1" } else { "0" });
            return;
        }
        let saver = SAVERS.get(self.saver);
        let id = saver.map_or("none", |s| s.id);
        let done = done.and_then(|()| system::apply(id, self.minutes as u32).map_err(|e| e.message()));
        self.active = active();
        if done.is_ok() && self.saver < NONE {
            self.applied.1 = self.minutes;
        }
        self.status = match (done, saver) {
            (Ok(()), Some(s)) => (format!("{} is now your screensaver.", s.title), true),
            (Ok(()), None) => ("Screensaver turned off.".into(), true),
            (Err(e), _) => (format!("Could not apply: {e}"), false),
        };
    }

    fn key(&mut self, key: VIRTUAL_KEY, repeated: bool) {
        if self.edit(key) {
            return;
        }
        let mut widgets = self.widgets();
        // The gallery is a single stop.
        widgets.retain(|w| !matches!(w.id, Id::Saver(i) if i != self.saver));
        let n = widgets.len();
        let at = widgets.iter().position(|w| w.id == self.focus).unwrap_or(0);
        let w = &widgets[at];
        match key {
            VK_ESCAPE if self.field().is_some() => return self.focus_on(Id::Saver(self.saver)),
            VK_ESCAPE => {
                let _ = unsafe { PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) };
                return;
            }
            VK_TAB => {
                self.keyboard = true;
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                return self.focus_on(widgets[(at + if back { n - 1 } else { 1 }) % n].id);
            }
            VK_SPACE | VK_RETURN if self.field().is_none() => {
                self.keyboard = true;
                if !repeated {
                    self.activate(w, None);
                }
                return;
            }
            _ => {}
        }
        if let Id::Saver(i) = w.id {
            let to = match key {
                VK_LEFT => i.saturating_sub(1),
                VK_RIGHT => i + 1,
                VK_UP if i == LOCK => NONE,
                VK_UP => i.saturating_sub(COLUMNS as usize),
                VK_DOWN => i + COLUMNS as usize,
                VK_HOME => 0,
                VK_END => LOCK,
                _ => return,
            };
            self.keyboard = true;
            let id = Id::Saver(to.min(LOCK));
            if let Some(w) = self.widgets().iter().find(|w| w.id == id) {
                self.activate(w, None);
            }
            return;
        }
        let steps = match (key, &w.kind) {
            (VK_LEFT, _) | (VK_UP, Kind::Choice(_)) | (VK_DOWN, Kind::Slider(..)) => -1,
            (VK_RIGHT, _) | (VK_DOWN, Kind::Choice(_)) | (VK_UP, Kind::Slider(..)) => 1,
            (VK_PRIOR, _) => 5,
            (VK_NEXT, _) => -5,
            (VK_HOME, _) => -1000,
            (VK_END, _) => 1000,
            _ => return,
        };
        self.keyboard = true;
        self.step(w, steps);
    }

    /// Moves a slider or a choice.
    fn step(&mut self, w: &Widget, steps: i32) {
        let (min, max, size) = match &w.kind {
            Kind::Slider(min, max, size, _) => (*min, *max, *size),
            Kind::Choice(items) => (0, items.len() as i32 - 1, 1),
            Kind::Switch => (0, 1, 1),
            _ => return,
        };
        self.set_value(w.id, (self.value(w.id) + steps * size).clamp(min, max));
    }

    /// Fits the window to another display or scaling.
    fn rescale(&mut self, scale: f32) {
        let Ok(canvas) = new_canvas(scale) else { return };
        self.canvas = canvas;
        let old = std::mem::replace(&mut self.icon, load_icon(&self.canvas));
        let _ = unsafe { DestroyIcon(old) };
        self.thumbs = thumbnails(&self.canvas);
        self.restart_preview();
        self.redraw();
    }

    fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) {
        match msg {
            WM_TIMER if wp.0 == FRAME_TIMER => return self.next_frame(),
            WM_TIMER => {
                let _ = unsafe { KillTimer(self.hwnd, RESTART_TIMER) };
                self.restart_preview();
            }
            WM_MOUSEMOVE => {
                let p = self.point(lp);
                let hover = self.hit(p).map(|w| w.id);
                // The button may have been released elsewhere.
                if wp.0 & VK_LBUTTON.0 as usize == 0 {
                    self.pressed = None;
                }
                if self.pressed.is_some() {
                    self.drag(p.0);
                } else if hover == self.hover {
                    return;
                }
                self.hover = hover;
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut track) };
            }
            WM_MOUSELEAVE => self.hover = None,
            WM_CAPTURECHANGED => self.pressed = None,
            WM_ACTIVATE => self.active = active(),
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                let _ = unsafe { ScreenToClient(self.hwnd, &mut p) };
                let [x, y] = [p.x, p.y].map(|v| (v as f32 / self.canvas.scale) as i32);
                let Some(w) = self.hit((x, y)).filter(|w| matches!(w.kind, Kind::Slider(..))) else { return };
                self.wheel += (wp.0 >> 16) as i16 as i32;
                let steps = self.wheel / WHEEL_DELTA as i32;
                self.wheel -= steps * WHEEL_DELTA as i32;
                self.step(&w, steps);
            }
            WM_LBUTTONDOWN => {
                let p = self.point(lp);
                self.keyboard = false;
                let Some(w) = self.hit(p) else { return self.redraw() };
                self.focus_on(w.id);
                self.place_caret(&w, p.0);
                if matches!(w.kind, Kind::Slider(..) | Kind::Choice(_)) && p.1 < w.rect.y + CAPTION {
                    return self.redraw();
                }
                self.pressed = Some(w.id);
                unsafe { SetCapture(self.hwnd) };
                self.drag(p.0);
            }
            WM_LBUTTONUP => {
                let p = self.point(lp);
                let pressed = self.pressed.take();
                if let Some(w) = self.hit(p).filter(|w| Some(w.id) == pressed) {
                    self.activate(&w, Some(p.0));
                }
            }
            WM_CHAR => self.typed(wp.0 as u32),
            WM_KEYDOWN => self.key(VIRTUAL_KEY(wp.0 as u16), lp.0 >> 30 & 1 == 1),
            _ => return,
        }
        self.redraw();
    }
}

const KNOB: i32 = 16;

/// Where the text of a field goes.
fn text_area(r: Rect) -> Rect {
    Rect { x: r.x + 10, y: r.y + 24, w: r.w - 20, h: 28 }
}

/// Scale and work area for the display a window is on. The window always
/// fits, also on a small display with large scaling.
unsafe fn display(hwnd: HWND) -> (f32, RECT) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
    let work = info.rcWork;
    (fitting(GetDpiForWindow(hwnd), work.right - work.left, work.bottom - work.top), work)
}

/// Largest scale up to the one of the display that fits into the work area.
fn fitting(dpi: u32, w: i32, h: i32) -> f32 {
    (dpi as f32 / 96.0).min(w as f32 / SIZE.0 as f32).min(h as f32 / SIZE.1 as f32).max(0.5)
}

fn new_canvas(scale: f32) -> Result<Canvas> {
    Canvas::new((SIZE.0 as f32 * scale) as i32, (SIZE.1 as f32 * scale) as i32, scale)
}

fn load_icon(canvas: &Canvas) -> HICON {
    let size = canvas.scaled(ICON);
    // Resource 1, embedded by build.rs.
    let load = |instance: HMODULE| unsafe {
        LoadImageW(instance, PCWSTR(1 as *const u16), IMAGE_ICON, size.w, size.h, LR_DEFAULTCOLOR)
    };
    HICON(unsafe { GetModuleHandleW(None) }.and_then(load).unwrap_or_default().0)
}

fn thumbnails(canvas: &Canvas) -> Vec<Vec<u32>> {
    let size = canvas.scaled(THUMB);
    (0..NONE).map(|i| thumbnail(i, size.w as usize, size.h as usize)).collect()
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let app = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        match msg {
            WM_PAINT if !app.is_null() => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                (*app).canvas.show(dc);
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE if !app.is_null() => {
                let (scale, work) = display(hwnd);
                if scale != (*app).canvas.scale {
                    (*app).rescale(scale);
                    let (w, h) = ((*app).canvas.w, (*app).canvas.h);
                    let mut r = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut r);
                    if msg == WM_DPICHANGED {
                        r = *(lp.0 as *const RECT);
                    }
                    let (x, y) = (r.left.min(work.right - w).max(work.left), r.top.min(work.bottom - h).max(work.top));
                    let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                return LRESULT(0);
            }
            WM_SELECT if !app.is_null() => {
                if let Some(w) = (*app).widgets().iter().find(|w| w.id == Id::Saver(wp.0)) {
                    (*app).activate(w, None);
                    (*app).redraw();
                }
                return LRESULT(0);
            }
            WM_PICK if !app.is_null() => {
                // The dialog runs its own message loop, so `app` must not be
                // borrowed meanwhile.
                let Id::Option(i) = (*app).focus else { return LRESULT(0) };
                if i >= (*app).options().len() {
                    return LRESULT(0);
                }
                let saver = (*app).saver;
                let folder = matches!((*app).options()[i].control, Control::Folder);
                if let Some(path) = pick(hwnd, folder).filter(|_| (*app).saver == saver) {
                    (*app).set_text(i, &path);
                    (*app).redraw();
                }
                return LRESULT(0);
            }
            // The whole window is ours to draw; Windows adds the shadow and
            // the round corners.
            WM_NCCALCSIZE if wp.0 != 0 => return LRESULT(0),
            // Would draw the title bar again.
            WM_NCACTIVATE => return DefWindowProcW(hwnd, msg, wp, LPARAM(-1)),
            WM_NCHITTEST if !app.is_null() => {
                let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                let _ = ScreenToClient(hwnd, &mut p);
                let p = [p.x, p.y].map(|v| (v as f32 / (*app).canvas.scale) as i32);
                let moves = p[1] < if p[0] < PANEL { 48 } else { TOP } && (*app).hit((p[0], p[1])).is_none();
                return LRESULT(if moves { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_DESTROY => PostQuitMessage(0),
            WM_TIMER | WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_KEYDOWN | WM_CHAR
            | WM_MOUSEWHEEL | WM_ACTIVATE | WM_CAPTURECHANGED
                if !app.is_null() =>
            {
                (*app).message(msg, wp, lp);
                if msg == WM_LBUTTONUP {
                    // Sends WM_CAPTURECHANGED at once.
                    let _ = ReleaseCapture();
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Opens the settings window. `saver` preselects a screensaver.
pub fn show(saver: Option<&str>) {
    let _ = unsafe { run(saver) };
}

unsafe fn run(saver: Option<&str>) -> Result<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = GetModuleHandleW(None)?;
    // Another version may be open while updating.
    let class = HSTRING::from(concat!("WinScreensaverSettings ", env!("CARGO_PKG_VERSION")));
    let class = PCWSTR(class.as_ptr());
    let saver = saver.and_then(savers::find);
    if let Ok(open) = FindWindowW(class, None) {
        if let Some(saver) = saver {
            let _ = PostMessageW(open, WM_SELECT, WPARAM(saver), LPARAM(0));
        }
        if IsIconic(open).as_bool() {
            let _ = ShowWindow(open, SW_RESTORE);
        }
        let _ = SetForegroundWindow(open);
        return Ok(());
    }
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance.into(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: class,
        ..Default::default()
    });

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let hwnd = CreateWindowExW(
        Default::default(), class, w!("Classic Screensavers"), style, 0, 0, 1, 1, None, None, instance, None,
    )?;
    let (scale, work) = display(hwnd);
    let canvas = new_canvas(scale)?;
    let (w, h) = (canvas.w, canvas.h);
    let (x, y) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);
    for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        let size = GetSystemMetrics(metric);
        // Resource 1, embedded by build.rs.
        if let Ok(icon) = LoadImageW(instance, PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
            SendMessageW(hwnd, WM_SETICON, WPARAM(kind as usize), LPARAM(icon.0 as isize));
        }
    }
    let dark = BOOL(1);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
    // Windows 11 only; Windows 10 keeps square corners.
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as *const _, 4);
    let edge = COLORREF(HOVER.swap_bytes() >> 8);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &edge as *const _ as *const _, 4);
    // Applies WM_NCCALCSIZE.
    SetWindowPos(hwnd, None, x, y, w, h, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE)?;
    // Test runs leave the background process alone.
    if std::env::var_os(Settings::ENV).is_none() {
        lock::repair();
    }
    let mut settings = Settings::load();
    // What Windows really does counts.
    settings.set("lock_on", if lock::enabled() { "1" } else { "0" });
    let minutes = current_minutes() as i32;
    let saver = saver.or_else(current_saver).unwrap_or(0);
    let mut app = App {
        hwnd,
        icon: load_icon(&canvas),
        thumbs: thumbnails(&canvas),
        canvas,
        applied: (settings.clone(), minutes),
        settings,
        minutes,
        saver,
        active: active(),
        hover: None,
        pressed: None,
        focus: Id::Saver(saver),
        keyboard: false,
        status: (String::new(), true),
        preview: None,
        preview_size: (0, 0),
        last_frame: Instant::now(),
        rng: Rng::from_time(),
        surrogate: 0,
        caret: 0,
        all: false,
        missing: false,
        wheel: 0,
        test: None,
    };
    app.restart_preview();
    app.redraw();
    // Only touched through this pointer while messages are dispatched.
    let app = Box::into_raw(Box::new(app));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize);
    let _ = ShowWindow(hwnd, SW_SHOW);

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_common_displays() {
        for (w, h) in [(1366, 768), (1920, 1080), (1920, 1200), (2560, 1440), (3840, 2160), (1080, 1920)] {
            for percent in [100, 125, 150, 175, 200, 250, 300] {
                let bar = 48 * percent / 100;
                let scale = fitting(96 * percent as u32 / 100, w, h - bar);
                let size = [SIZE.0, SIZE.1].map(|v| (v as f32 * scale) as i32);
                assert!(size[0] <= w && size[1] <= h - bar, "{w}x{h} at {percent}%");
                assert!(scale <= percent as f32 / 100.0);
            }
        }
        assert_eq!(fitting(120, 1920, 1020), 1.25);
    }
}
