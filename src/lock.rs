//! Shows the screensaver when the PC is locked, then lets the PC sleep.
//!
//! Windows starts the screensaver on a locked PC by itself, unless it turns
//! the display off first. A small process waits for the lock, starts the
//! screensaver at once, and has the PC sleep after the chosen time. Unlocking
//! puts everything back. The PC stays locked throughout.

use std::cell::Cell;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use windows::core::{w, Error, Result, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::settings::Settings;
use crate::system;

const CLASS: PCWSTR = w!("WinScreensaversLock");
const PROGRAM: &str = "screensaver-settings.exe";
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where the Startup page of Windows notes what the user turned off.
const RUN_BLOCKED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_VALUE: PCWSTR = w!("Classic Screensavers");

/// Idle seconds before the screensaver starts after locking.
const START: u32 = 1;
/// The same once it has started. Enough to sign in without being interrupted.
const START_AGAIN: u32 = 30;
/// If no screensaver has started by then, the display may turn off.
const GIVE_UP: Duration = Duration::from_secs(60);
const TIMER: usize = 1;

/// Power settings changed while locked, as (group, setting). In seconds, 0 is
/// never.
const DELAYS: [(GUID, GUID); 3] = [
    // Display off, on a locked PC and in general.
    (DISPLAY, GUID::from_u128(0x8ec4b3a5_6868_48c2_be75_4f3044be88a7)),
    (DISPLAY, GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e)),
    // Sleep.
    (GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20), GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da)),
];
const DISPLAY: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);

/// Whether the feature is on.
pub fn enabled() -> bool {
    system::registry_text(RUN, RUN_VALUE).is_some()
}

/// Whether the user turned it off on the Startup page of Windows.
pub fn blocked() -> bool {
    let mut data = [0u8; 12];
    let mut len = data.len() as u32;
    let ptr = data.as_mut_ptr() as *mut _;
    let kind = RRF_RT_REG_BINARY;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_BLOCKED, RUN_VALUE, kind, None, Some(ptr), Some(&mut len)) };
    r == ERROR_SUCCESS && data[0] & 1 == 1
}

/// Turns the feature on or off, now and at the next logons.
pub fn enable(on: bool) -> Result<()> {
    if !on {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, RUN_VALUE);
            stop()?;
            restore_note();
        }
        return Ok(());
    }
    // Always starts anew, so that an update takes effect.
    unsafe { stop()? };
    let program = system::install(PROGRAM).map_err(Error::from)?;
    let line = HSTRING::from(run_line(&program));
    let bytes = (line.len() as u32 + 1) * 2;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, RUN_VALUE, REG_SZ.0, Some(line.as_ptr() as *const _), bytes) }.ok()?;
    let mut command = Command::new(&program);
    // Neither the folder nor the console it was started from stays in use.
    command.arg("--watch-lock").creation_flags(DETACHED_PROCESS.0);
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command.spawn().map_err(Error::from)?;
    Ok(())
}

fn run_line(program: &std::path::Path) -> String {
    format!("\"{}\" --watch-lock", program.display())
}

/// Brings the background process up to date, when the settings window opens.
pub fn repair() {
    let running = unsafe { FindWindowW(CLASS, None) }.is_ok();
    if !enabled() {
        if !running {
            unsafe { restore_note() };
        }
        return;
    }
    let Some(folder) = std::env::var_os("LOCALAPPDATA") else { return };
    let program = PathBuf::from(folder).join("win-screensavers").join(PROGRAM);
    let same_file = || {
        let this = std::env::current_exe().and_then(std::fs::read).ok();
        this.is_some() && this == std::fs::read(&program).ok()
    };
    if !running || system::registry_text(RUN, RUN_VALUE) != Some(run_line(&program)) || !same_file() {
        let _ = enable(true);
    }
}

/// Ends the background process, which puts everything back first.
unsafe fn stop() -> Result<()> {
    let Ok(hwnd) = FindWindowW(CLASS, None) else { return Ok(()) };
    let mut id = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut id));
    let process = OpenProcess(PROCESS_SYNCHRONIZE, false, id);
    PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0))?;
    // Already gone if it cannot be opened.
    if let Ok(process) = process {
        let ended = WaitForSingleObject(process, 5000);
        let _ = CloseHandle(process);
        if ended != WAIT_OBJECT_0 {
            return Err(ERROR_TIMEOUT.into());
        }
    }
    Ok(())
}

/// Power settings of a locked PC, to put back after unlocking.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Before {
    /// Power plan they belong to.
    plan: u128,
    delays: [u32; 3],
}

impl Before {
    fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let plan = u128::from_str_radix(words.next()?, 16).ok()?;
        let delays: Option<Vec<u32>> = words.map(|v| v.parse().ok()).collect();
        Some(Before { plan, delays: delays?.try_into().ok()? })
    }

    fn to_text(self) -> String {
        let [a, b, c] = self.delays;
        format!("{:032x} {a} {b} {c}", self.plan)
    }
}

unsafe fn active_plan() -> Option<GUID> {
    let mut plan = std::ptr::null_mut();
    PowerGetActiveScheme(None, &mut plan).ok().ok()?;
    let copy = *plan;
    let _ = LocalFree(HLOCAL(plan as *mut _));
    Some(copy)
}

/// Delays of the active plan on mains power.
unsafe fn read_delays() -> Option<Before> {
    let plan = active_plan()?;
    let mut delays = [0; 3];
    let read = DELAYS.iter().zip(&mut delays).all(|((group, setting), value)| {
        PowerReadACValueIndex(None, Some(&plan), Some(group), Some(setting), value) == ERROR_SUCCESS
    });
    read.then_some(Before { plan: plan.to_u128(), delays })
}

unsafe fn write_delays(to: &Before) -> bool {
    let plan = GUID::from_u128(to.plan);
    let mut done = true;
    for ((group, setting), value) in DELAYS.iter().zip(to.delays) {
        done &= PowerWriteACValueIndex(None, &plan, Some(group), Some(setting), value) == ERROR_SUCCESS;
    }
    // Makes the new values count, unless another plan was chosen meanwhile.
    if active_plan() == Some(plan) {
        done &= PowerSetActiveScheme(None, Some(&plan)) == ERROR_SUCCESS;
    }
    done
}

/// Remembers the power settings in case the PC is switched off while locked.
fn note() -> io::Result<PathBuf> {
    let folder = std::env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(folder).join("win-screensavers").join("power-before-lock"))
}

/// Puts the power settings back; false if that has to be tried again.
unsafe fn restore_note() -> bool {
    let Ok(note) = note() else { return true };
    let Ok(text) = std::fs::read_to_string(&note) else { return true };
    if Before::parse(&text).is_some_and(|before| !write_delays(&before)) {
        return false;
    }
    std::fs::remove_file(note).is_ok()
}

/// Changes the idle time in use, but not the one stored for the user.
unsafe fn start_after(secs: u32) -> bool {
    SystemParametersInfoW(SPI_SETSCREENSAVETIMEOUT, secs, None, Default::default()).is_ok()
}

unsafe fn running() -> bool {
    let mut on = BOOL(0);
    let read = SystemParametersInfoW(SPI_GETSCREENSAVERRUNNING, 0, Some(&mut on as *mut _ as *mut _), Default::default());
    read.is_ok() && on.as_bool()
}

/// Whether someone sits at this session, rather than using it from afar.
unsafe fn at_the_console() -> bool {
    let mut session = 0;
    ProcessIdToSessionId(GetCurrentProcessId(), &mut session).is_ok() && session == WTSGetActiveConsoleSessionId()
}

unsafe fn on_mains() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    GetSystemPowerStatus(&mut power).is_ok() && power.ACLineStatus != 0
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Unlocked,
    /// Waiting for the screensaver to start.
    Starting(Instant),
    Locked,
    /// Something could not be put back yet.
    Restoring,
}

thread_local!(static STATE: Cell<State> = const { Cell::new(State::Unlocked) });

unsafe fn lock(hwnd: HWND) {
    restore(hwnd);
    // Without a screensaver, the display would stay on for nothing.
    if STATE.get() != State::Unlocked || !on_mains() || !at_the_console() || system::current_file().is_none() {
        return;
    }
    let Some(before) = read_delays() else { return };
    // Without the note, a power cut could leave the PC with these delays.
    if !note().is_ok_and(|n| system::replace(&n, before.to_text().as_bytes()).is_ok()) {
        return;
    }
    let secs = Settings::load().int("lock_most") as u32 * 3600;
    if write_delays(&Before { delays: [secs; 3], ..before }) {
        start_after(START);
        STATE.set(State::Starting(Instant::now()));
        SetTimer(hwnd, TIMER, 250, None);
    } else {
        restore(hwnd);
    }
}

/// Puts everything back, and tries again later if Windows refuses.
unsafe fn restore(hwnd: HWND) {
    let _ = KillTimer(hwnd, TIMER);
    let time = STATE.get() == State::Unlocked || start_after(system::chosen_timeout().unwrap_or(300));
    if restore_note() && time {
        STATE.set(State::Unlocked);
    } else {
        STATE.set(State::Restoring);
        SetTimer(hwnd, TIMER, 1000, None);
    }
}

unsafe fn started(hwnd: HWND) {
    if start_after(START_AGAIN) {
        let _ = KillTimer(hwnd, TIMER);
        STATE.set(State::Locked);
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_WTSSESSION_CHANGE => match wp.0 as u32 {
                WTS_SESSION_LOCK => lock(hwnd),
                // Another user, or this one from afar, should not get our delays.
                WTS_SESSION_UNLOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => restore(hwnd),
                _ => {}
            },
            WM_TIMER => match STATE.get() {
                State::Starting(_) if running() => started(hwnd),
                State::Starting(since) if since.elapsed() > GIVE_UP => restore(hwnd),
                State::Starting(_) => {
                    // Windows can refuse just after locking.
                    start_after(START);
                }
                State::Restoring => restore(hwnd),
                _ => drop(KillTimer(hwnd, TIMER)),
            },
            // Leaves time to sign in after waking up.
            WM_POWERBROADCAST if matches!(STATE.get(), State::Starting(_)) => match wp.0 as u32 {
                PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC => started(hwnd),
                _ => {}
            },
            WM_ENDSESSION if wp.0 != 0 => restore(hwnd),
            WM_DESTROY => {
                restore(hwnd);
                PostQuitMessage(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Waits for the PC to be locked. Runs until `enable(false)`.
pub fn watch() -> Result<()> {
    unsafe {
        if FindWindowW(CLASS, None).is_ok() {
            return Ok(());
        }
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        // Never shown; message-only windows do not hear about a shutdown.
        let hwnd = CreateWindowExW(
            Default::default(), CLASS, None, WS_OVERLAPPED, 0, 0, 0, 0, None, None, instance, None,
        )?;
        // Can still be closed if it was started as administrator.
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_CLOSE, MSGFLT_ALLOW, None);
        // After a crash while locked. The idle time is only put back if a
        // locked PC was left behind, as others may have changed it too.
        if note().is_ok_and(|n| n.exists()) {
            STATE.set(State::Restoring);
            restore(hwnd);
        }
        // Right after logon the service may not be ready.
        let mut tries = 0;
        while let Err(e) = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) {
            tries += 1;
            if tries > 60 {
                return Err(e);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = RegisterSuspendResumeNotification(HANDLE(hwnd.0), DEVICE_NOTIFY_WINDOW_HANDLE);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Before;

    #[test]
    fn only_complete_notes_are_used() {
        let before = Before { plan: 0x4e6b86c4_22f4, delays: [30, 600, 0] };
        assert_eq!(Before::parse(&before.to_text()), Some(before));
        for bad in ["", "30 0", "ab 30 600", "ab 30 600 x", "ab 1 2 3 4", "zz 1 2 3"] {
            assert_eq!(Before::parse(bad), None, "{bad}");
        }
    }
}
