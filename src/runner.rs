//! Screensaver window: fullscreen on every monitor, or embedded as the small
//! preview. Monitors of the same size show the same picture, others get their own.
//! It only wakes up when the effect has something new to show.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{RegisterPowerSettingNotification, POWERBROADCAST_SETTING};
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::UI::HiDpi::{
    GetWindowDpiAwarenessContext, SetProcessDpiAwarenessContext, SetThreadDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::rng::Rng;
use crate::savers::Saver;
use crate::settings::Settings;
use crate::Effect;

/// Mouse travel in pixels that ends the screensaver.
const MOUSE_SLACK: i32 = 8;
/// Milliseconds after which a mouse counts as resting again.
const MOUSE_REST: u32 = 1000;
/// Pictures per second to aim for.
const FASTEST: f64 = 120.0;

static QUIT: AtomicBool = AtomicBool::new(false);
static REARRANGE: AtomicBool = AtomicBool::new(false);
static REPAINT: AtomicBool = AtomicBool::new(false);
static PREVIEW: AtomicBool = AtomicBool::new(false);
static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
static SETTLED: AtomicBool = AtomicBool::new(false);
static MOUSE_X: AtomicI32 = AtomicI32::new(0);
static MOUSE_Y: AtomicI32 = AtomicI32::new(0);
static MOUSE_TIME: AtomicU32 = AtomicU32::new(0);

/// Runs a screensaver as asked for on the command line.
pub fn main_entry(saver: &'static Saver) {
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_lowercase()).collect();
    let first = args.first().map_or("", |a| a.trim_start_matches(['/', '-']));
    // The window handle comes as "/p 123" or "/p:123".
    let handle = || {
        let text = first.split_once(':').map(|x| x.1).or(args.get(1).map(|s| s.as_str()));
        text.and_then(|t| t.parse::<isize>().ok()).map(|h| HWND(h as *mut c_void))
    };
    match first.chars().next() {
        Some('s') => run(saver, None),
        Some('p') => {
            if let Some(parent) = handle() {
                run(saver, Some(parent));
            }
        }
        _ => crate::config::show(Some(saver.id)),
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let quit = || {
        if !PREVIEW.load(Relaxed) {
            QUIT.store(true, Relaxed);
        }
    };
    unsafe {
        match msg {
            // Repeats belong to a key that started the screensaver.
            WM_KEYDOWN | WM_SYSKEYDOWN if lp.0 & 1 << 30 == 0 => quit(),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => quit(),
            WM_MOUSEMOVE => {
                // A shaking desk must not add up to a real move.
                let time = GetMessageTime() as u32;
                if time.wrapping_sub(MOUSE_TIME.swap(time, Relaxed)) > MOUSE_REST || !SETTLED.load(Relaxed) {
                    note_mouse();
                }
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                if (p.x - MOUSE_X.load(Relaxed)).abs() + (p.y - MOUSE_Y.load(Relaxed)).abs() > MOUSE_SLACK {
                    quit();
                }
            }
            // Windows may still be shuffling focus just after the start.
            WM_ACTIVATEAPP if wp.0 == 0 && SETTLED.load(Relaxed) => quit(),
            // Already running: do not let Windows start another screensaver.
            WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_SCREENSAVE => return LRESULT(0),
            WM_POWERBROADCAST if wp.0 as u32 == PBT_POWERSETTINGCHANGE => {
                let setting = &*(lp.0 as *const POWERBROADCAST_SETTING);
                if setting.PowerSetting == GUID_SESSION_DISPLAY_STATUS {
                    DISPLAY_OFF.store(setting.Data[0] == 0, Relaxed);
                }
            }
            // A monitor was added, removed, turned or set to another resolution.
            WM_DISPLAYCHANGE => REARRANGE.store(true, Relaxed),
            WM_PAINT => REPAINT.store(true, Relaxed),
            WM_DESTROY => QUIT.store(true, Relaxed),
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

extern "system" fn add_monitor(_: HMONITOR, _: HDC, rect: *mut RECT, list: LPARAM) -> BOOL {
    unsafe { (*(list.0 as *mut Vec<RECT>)).push(*rect) };
    true.into()
}

/// A picture and the monitors that show it, in window coordinates.
struct Screen {
    effect: Box<dyn Effect>,
    w: i32,
    h: i32,
    monitors: Vec<RECT>,
    last: Instant,
    next: Instant,
    /// Show the whole picture, not just the changes.
    all: bool,
}

/// Groups monitors by size.
fn by_size(monitors: &[RECT]) -> Vec<((i32, i32), Vec<RECT>)> {
    let mut groups: Vec<((i32, i32), Vec<RECT>)> = Vec::new();
    for r in monitors {
        let size = (r.right - r.left, r.bottom - r.top);
        match groups.iter_mut().find(|g| g.0 == size) {
            Some(group) => group.1.push(*r),
            None => groups.push((size, vec![*r])),
        }
    }
    groups
}

fn screens(saver: &Saver, monitors: &[RECT], k: i32, settings: &Settings, rng: &mut Rng) -> Vec<Screen> {
    let screen = |((w, h), monitors): ((i32, i32), Vec<RECT>)| {
        let (w, h) = ((w / k).max(16), (h / k).max(16));
        let effect = (saver.make)(w as usize, h as usize, settings, rng);
        let now = Instant::now();
        Screen { effect, w, h, monitors, last: now, next: now, all: true }
    };
    by_size(monitors).into_iter().map(screen).collect()
}

/// The area all monitors span, and each of them relative to it.
unsafe fn desktop() -> ([i32; 4], Vec<RECT>) {
    let span = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
    let [x, y, w, h] = span;
    let mut monitors: Vec<RECT> = Vec::new();
    let _ = EnumDisplayMonitors(None, None, Some(add_monitor), LPARAM(&mut monitors as *mut _ as isize));
    for r in &mut monitors {
        *r = RECT { left: r.left - x, top: r.top - y, right: r.right - x, bottom: r.bottom - y };
    }
    if monitors.is_empty() {
        monitors.push(RECT { left: 0, top: 0, right: w, bottom: h });
    }
    (span, monitors)
}

unsafe fn note_mouse() {
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    MOUSE_X.store(p.x, Relaxed);
    MOUSE_Y.store(p.y, Relaxed);
}

/// Seconds between pictures of a fast effect: one for each refresh of the
/// screen, or fewer on very fast screens.
fn fast_interval() -> f64 {
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let _ = unsafe { DwmGetCompositionTimingInfo(None, &mut info) };
    let rate = info.rateRefresh;
    pace(if rate.uiDenominator == 0 { 0.0 } else { rate.uiNumerator as f64 / rate.uiDenominator as f64 })
}

fn pace(refresh: f64) -> f64 {
    let refresh = if (20.0..2000.0).contains(&refresh) { refresh } else { 60.0 };
    (refresh / FASTEST).round().max(1.0) / refresh
}

impl Screen {
    /// Copies what changed to the monitors.
    unsafe fn show(&mut self, dc: HDC) {
        let (w, h) = (self.w, self.h);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let all = std::mem::take(&mut self.all);
        let everything = [[0, 0, w as usize, h as usize]];
        for r in &self.monitors {
            let (tw, th) = (r.right - r.left, r.bottom - r.top);
            let dirty = self.effect.dirty().filter(|_| !all && (tw, th) == (w, h));
            for area in dirty.unwrap_or(&everything) {
                let [x0, y0, x1, y1] = area.map(|v| v as i32);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                // Pass only the changed rows to Windows, top-down.
                info.bmiHeader.biHeight = y0 - y1;
                let rows = &self.effect.pixels()[(y0 * w) as usize..(y1 * w) as usize];
                let to = if dirty.is_some() { [x0, y0, x1 - x0, y1 - y0] } else { [0, 0, tw, th] };
                StretchDIBits(
                    dc, r.left + to[0], r.top + to[1], to[2], to[3], x0, 0, x1 - x0, y1 - y0,
                    Some(rows.as_ptr() as *const c_void), &info, DIB_RGB_COLORS, SRCCOPY,
                );
            }
        }
    }
}

fn run(saver: &Saver, parent: Option<HWND>) {
    unsafe {
        if let Some(parent) = parent {
            // Measure in the same units as the window that shows the preview.
            SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(parent));
        } else {
            // Draw real pixels instead of being enlarged by Windows.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let instance = GetModuleHandleW(None).unwrap();
        let class = w!("WinScreensaver");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: class,
            ..Default::default()
        });

        let settings = Settings::load();
        let k = if parent.is_none() { saver.pixel_size(&settings) as i32 } else { 1 };
        let (hwnd, monitors) = if let Some(parent) = parent {
            PREVIEW.store(true, Relaxed);
            let mut r = RECT::default();
            if GetClientRect(parent, &mut r).is_err() {
                return;
            }
            let style = WS_CHILD | WS_VISIBLE;
            let hwnd = CreateWindowExW(
                Default::default(), class, PCWSTR::null(), style, 0, 0, r.right, r.bottom, parent, None, instance, None,
            );
            (hwnd, vec![r])
        } else {
            note_mouse();
            let ([x, y, w, h], monitors) = desktop();
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("Screensaver"), WS_POPUP | WS_VISIBLE, x, y, w, h, None, None,
                instance, None,
            );
            (hwnd, monitors)
        };
        let Ok(hwnd) = hwnd else { return };
        if parent.is_none() {
            ShowCursor(false);
            let _ = SetForegroundWindow(hwnd);
            let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), &GUID_SESSION_DISPLAY_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE);
        }
        let mut rng = Rng::from_time();
        let mut screens = screens(saver, &monitors, k, &settings, &mut rng);

        let start = Instant::now();
        let mut shown = monitors;
        let mut pace = fast_interval();
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    QUIT.store(true, Relaxed);
                }
                DispatchMessageW(&msg);
            }
            if QUIT.load(Relaxed) {
                return;
            }
            let now = Instant::now();
            if parent.is_none() && !SETTLED.load(Relaxed) && now - start > Duration::from_secs(1) {
                // Without focus, key presses would not end the screensaver.
                let _ = SetForegroundWindow(hwnd);
                SETTLED.store(true, Relaxed);
            }
            if DISPLAY_OFF.load(Relaxed) {
                // Nobody is watching: sleep until something happens.
                let _ = WaitMessage();
                continue;
            }
            if REARRANGE.swap(false, Relaxed) && parent.is_none() {
                let ([x, y, w, h], monitors) = desktop();
                // Windows may move the pointer along.
                note_mouse();
                pace = fast_interval();
                if monitors != shown {
                    let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
                    screens = self::screens(saver, &monitors, k, &settings, &mut rng);
                    shown = monitors;
                }
            }

            let all = REPAINT.swap(false, Relaxed);
            let (mut smooth, mut due) = (false, false);
            let mut wake = now + Duration::from_secs(1);
            for screen in &mut screens {
                // Fast effects follow the display's refresh, so allow for jitter.
                let fast = screen.effect.frame_secs() < 0.012;
                smooth |= fast;
                screen.all |= all;
                let mut changed = screen.all;
                let slack = if fast { pace / 3.0 } else { 0.0 };
                if now + Duration::from_secs_f64(slack) >= screen.next {
                    changed |= screen.effect.update((now - screen.last).as_secs_f64().min(0.25), &mut rng);
                    screen.last = now;
                    screen.next = (screen.next + Duration::from_secs_f64(screen.effect.frame_secs().max(if fast { pace } else { 0.0 }))).max(now);
                    due = true;
                }
                if changed {
                    let dc = GetDC(hwnd);
                    screen.show(dc);
                    ReleaseDC(hwnd, dc);
                }
                wake = wake.min(screen.next);
            }
            // DwmFlush sleeps until the next screen refresh. Should it ever not,
            // the loop must not spin.
            let before = Instant::now();
            let waited = smooth && DwmFlush().is_ok() && (due || before.elapsed() > Duration::from_micros(500));
            if !waited {
                let wait = wake.saturating_duration_since(Instant::now()).as_millis() as u32;
                MsgWaitForMultipleObjects(None, false, wait.max(1), QS_ALLINPUT);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_screen() {
        for (refresh, pictures) in [(60.0, 60.0), (120.0, 120.0), (144.0, 144.0), (165.0, 165.0), (240.0, 120.0), (0.0, 60.0)] {
            assert!((1.0 / pace(refresh) - pictures).abs() < 1e-6);
        }
    }

    /// Half-size pictures fill the monitor, each pixel four times.
    #[test]
    fn enlarged_picture() {
        let (w, h) = (640, 202);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let saver = &crate::savers::SAVERS[crate::savers::find("maze3d").unwrap()];
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, bitmap);
            let mut rng = Rng::new(1);
            let all = [RECT { left: 0, top: 0, right: w, bottom: h }];
            let mut screen = screens(saver, &all, 2, &Settings::default(), &mut rng).remove(0);
            (0..40).for_each(|_| _ = screen.effect.update(0.1, &mut rng));
            screen.show(dc);
            let _ = GdiFlush();
            let shown = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            for (i, p) in shown.iter().enumerate() {
                let (x, y) = (i % w as usize / 2, i / w as usize / 2);
                assert_eq!(p & 0xFFFFFF, screen.effect.pixels()[y * w as usize / 2 + x] & 0xFFFFFF, "{x} {y}");
            }
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap);
        }
    }

    #[test]
    fn monitors_of_the_same_size_share_a_picture() {
        let at = |left, top, w, h| RECT { left, top, right: left + w, bottom: top + h };
        // A portrait monitor on the left, a small one below, two equal ones.
        let monitors = [at(1080, 0, 1920, 1080), at(0, -200, 1080, 1920), at(3000, 40, 1920, 1080), at(1200, 1080, 1366, 768)];
        let sizes: Vec<_> = by_size(&monitors).iter().map(|g| (g.0, g.1.len())).collect();
        assert_eq!(sizes, [((1920, 1080), 2), ((1080, 1920), 1), ((1366, 768), 1)]);
    }

    /// Copies pictures to a bitmap that stands for the desktop, and checks
    /// every monitor shows its own whole picture after many partial updates.
    #[test]
    fn every_monitor_shows_its_picture() {
        let at = |left, top, w, h| RECT { left, top, right: left + w, bottom: top + h };
        let monitors = [at(200, 60, 320, 180), at(0, 0, 180, 320), at(520, 0, 320, 180), at(840, 100, 160, 100)];
        let (w, h) = (1000, 320);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        for saver in &crate::savers::SAVERS {
            if saver.id == "pictures" {
                continue;
            }
            unsafe {
                let dc = CreateCompatibleDC(None);
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                SelectObject(dc, bitmap);
                let mut rng = Rng::new(1);
                let mut screens = screens(saver, &monitors, 1, &Settings::default(), &mut rng);
                assert_eq!(screens.len(), 3);
                for _ in 0..60 {
                    for screen in &mut screens {
                        if screen.effect.update(0.05, &mut rng) || screen.all {
                            screen.show(dc);
                        }
                    }
                }
                let _ = GdiFlush();
                let desktop = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
                for screen in &screens {
                    for m in &screen.monitors {
                        for y in 0..screen.h {
                            let shown = &desktop[((m.top + y) * w + m.left) as usize..][..screen.w as usize];
                            let drawn = &screen.effect.pixels()[(y * screen.w) as usize..][..screen.w as usize];
                            let same = shown.iter().zip(drawn).all(|(a, b)| (a ^ b) & 0xFFFFFF == 0);
                            assert!(same, "{} at {m:?}, row {y}", saver.id);
                        }
                    }
                }
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap);
            }
        }
    }
}
