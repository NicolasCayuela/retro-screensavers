//! What this program changes in Windows: the copies of itself it installs,
//! and which screensaver the current user has.

use std::path::{Path, PathBuf};

use windows::core::{w, Error, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::savers;

const DESKTOP: PCWSTR = w!("Control Panel\\Desktop");
const SAVER_VALUE: PCWSTR = w!("SCRNSAVE.EXE");
const TIMEOUT_VALUE: PCWSTR = w!("ScreenSaveTimeOut");

/// Text stored in the current user's registry.
pub fn registry_text(key: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = size_of_val(&buf) as u32;
    let ptr = buf.as_mut_ptr() as *mut _;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_SZ, None, Some(ptr), Some(&mut len)) };
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
}

/// Replaces a file in one step, even if it is a program that is running.
pub fn replace(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let named = |end: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        PathBuf::from(name)
    };
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = named(&format!(".{}.new", std::process::id()));
    let done = std::fs::write(&new, content).and_then(|()| {
        std::fs::rename(&new, path).or_else(|_| {
            // A running program can be renamed, but not replaced.
            let old = named(".old");
            let _ = std::fs::remove_file(&old);
            std::fs::rename(path, &old)?;
            std::fs::rename(&new, path).inspect_err(|_| drop(std::fs::rename(&old, path)))
        })
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

/// Installs a copy of this program under another name, and returns its path.
/// The downloaded file can then be moved or deleted.
pub fn install(name: &str) -> std::io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    let folder = std::env::var_os("LOCALAPPDATA").ok_or(std::io::ErrorKind::NotFound)?;
    let path = PathBuf::from(folder).join("win-screensavers").join(name);
    let this = std::fs::read(program)?;
    if std::fs::read(&path).ok().as_ref() != Some(&this) {
        replace(&path, &this)?;
    }
    Ok(path)
}

/// File of the screensaver Windows starts, if any.
pub fn current_file() -> Option<PathBuf> {
    let mut on = BOOL(0);
    let ptr = &mut on as *mut _ as *mut _;
    unsafe { SystemParametersInfoW(SPI_GETSCREENSAVEACTIVE, 0, Some(ptr), Default::default()) }.ok()?;
    let path = PathBuf::from(registry_text(DESKTOP, SAVER_VALUE)?);
    (on.as_bool() && path.exists()).then_some(path)
}

/// Which of our screensavers that is.
pub fn current_saver() -> Option<usize> {
    // Turns a short file name back into the long one.
    let path = current_file()?;
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    // Windows has its own Mystify.
    let windows = std::env::var_os("SystemRoot").and_then(|p| std::fs::canonicalize(p).ok());
    if windows.is_some_and(|w| path.starts_with(w)) {
        return None;
    }
    savers::find(&path.file_stem()?.to_string_lossy())
}

/// Idle seconds before the screensaver starts, as chosen by the user. While
/// the PC is locked, the value in use is another one.
pub fn chosen_timeout() -> Option<u32> {
    registry_text(DESKTOP, TIMEOUT_VALUE)?.trim().parse().ok().filter(|&secs| secs > 0)
}

/// The same in minutes; 5 until one of ours is set.
pub fn current_minutes() -> u32 {
    let secs = current_saver().and_then(|_| chosen_timeout()).unwrap_or(300);
    (secs / 60).clamp(1, 60)
}

/// Makes `id` the current user's screensaver; "none" turns it off.
pub fn apply(id: &str, minutes: u32) -> Result<()> {
    unsafe {
        let notify = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
        if id == "none" {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, DESKTOP, SAVER_VALUE);
            return SystemParametersInfoW(SPI_SETSCREENSAVEACTIVE, 0, None, notify);
        }
        // Keeps a time the slider cannot show, such as 90 seconds.
        let same_time = current_saver().is_some() && current_minutes() == minutes;
        let path = HSTRING::from(install(&format!("{id}.scr")).map_err(Error::from)?.as_os_str());
        // Windows stores the short form, which has no spaces.
        let mut buf = [0u16; 512];
        let n = GetShortPathNameW(&path, Some(&mut buf)) as usize;
        let value: Vec<u16> =
            if n > 0 && n < buf.len() { buf[..=n].to_vec() } else { path.as_wide().iter().copied().chain([0]).collect() };
        RegSetKeyValueW(
            HKEY_CURRENT_USER, DESKTOP, SAVER_VALUE, REG_SZ.0, Some(value.as_ptr() as *const _), value.len() as u32 * 2,
        )
        .ok()?;
        if !same_time {
            SystemParametersInfoW(SPI_SETSCREENSAVETIMEOUT, minutes.clamp(1, 60) * 60, None, notify)?;
        }
        SystemParametersInfoW(SPI_SETSCREENSAVEACTIVE, 1, None, notify)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_files() {
        let folder = std::env::temp_dir().join(format!("win-screensavers-test-{}", std::process::id()));
        let path = folder.join("a.scr");
        replace(&path, b"one").unwrap();
        replace(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");

        // A copy that is running.
        let program = std::fs::read(r"C:\Windows\System32\ping.exe").unwrap();
        replace(&path, &program).unwrap();
        let quiet = std::process::Stdio::null();
        let mut child =
            std::process::Command::new(&path).args(["-n", "30", "127.0.0.1"]).stdout(quiet).spawn().unwrap();
        replace(&path, b"three").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"three");
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }
}
