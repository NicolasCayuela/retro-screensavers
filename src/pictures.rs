//! My Pictures Slideshow: the user's own pictures with simple transitions.

use std::fs::File;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_SYSTEM,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use crate::glyphs;
use crate::images;
use crate::rng::Rng;
use crate::settings::Settings;
use crate::{Area, Effect};

/// Seconds a transition takes.
const CHANGE: f64 = 1.2;
/// Seconds before its turn that the next picture is loaded.
const AHEAD: f64 = 2.0;
/// Seconds until an empty or unreachable folder is looked at again.
const RETRY: u64 = 30;
/// Most files to choose from and folders to look at.
const MOST_FILES: usize = 5000;
const MOST_FOLDERS: usize = 5000;
/// Small pictures are enlarged at most this much.
const GROW: f64 = 2.0;
const KINDS: [&str; 13] =
    ["jpg", "jpeg", "jpe", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "heif", "avif"];

/// What the loading thread found.
enum Found {
    /// A picture, and whether there are others.
    Picture(Vec<u32>, bool),
    Nothing,
}

pub struct Pictures {
    w: usize,
    h: usize,
    shown: Vec<u32>,
    /// Pictures before and after the transition, only during it.
    from: Vec<u32>,
    to: Vec<u32>,
    folder: PathBuf,
    /// Asks for the next picture, and brings it.
    ask: Sender<()>,
    found: Receiver<Found>,
    asked: bool,
    next: Option<Vec<u32>>,
    /// Whether `shown` is a picture and not empty or a message.
    any: bool,
    many: bool,
    effects: bool,
    effect: usize,
    every: f64,
    /// Seconds since the picture was complete, negative during a transition.
    time: f64,
    everything: [Area; 1],
}

fn default_folder() -> Option<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0 as *const _));
        path
    }
}

/// Random choice of the pictures in a folder and the folders in it.
fn find_pictures(root: &Path, rng: &mut Rng) -> Vec<PathBuf> {
    let (mut folders, mut looked) = (vec![root.to_path_buf()], 0);
    let (mut files, mut seen, mut online) = (Vec::new(), 0, Vec::new());
    while !folders.is_empty() && looked < MOST_FOLDERS {
        let folder = folders.swap_remove(rng.below(folders.len()));
        looked += 1;
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            // Links to folders are left out, so there are no endless loops.
            let (Ok(kind), Ok(data)) = (entry.file_type(), entry.metadata()) else { continue };
            let is = |attribute: u32| data.file_attributes() & attribute != 0;
            if is(FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k))) {
                if is(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0) {
                    if online.len() < MOST_FILES {
                        online.push(path);
                    }
                    continue;
                }
                seen += 1;
                if files.len() < MOST_FILES {
                    files.push(path);
                } else if let Some(file) = files.get_mut(rng.below(seen)) {
                    *file = path;
                }
            }
        }
    }
    // Pictures that are only in the cloud are downloaded when there is
    // nothing else to show.
    if files.is_empty() {
        files = online;
    }
    rng.shuffle(&mut files);
    files
}

/// Runs on its own thread, so that a slow drive or a large picture never
/// holds up the screen.
fn load(folder: PathBuf, [w, h]: [usize; 2], size: f32, mut rng: Rng, asked: Receiver<()>, bring: Sender<Found>) {
    let max = [w, h].map(|v| ((v as f32 * size) as usize).max(1));
    let (mut files, mut at) = (Vec::new(), 0);
    while asked.recv().is_ok() {
        if files.is_empty() {
            files = find_pictures(&folder, &mut rng);
        }
        // A drive that is gone has only files that cannot be opened.
        let mut tries = 20;
        let mut found = Found::Nothing;
        while tries > 0 && !files.is_empty() {
            at %= files.len();
            match images::load(&files[at], max, GROW) {
                Ok(image) => {
                    let mut out = vec![0; w * h];
                    let (left, top) = ((w - image.w) / 2, (h - image.h) / 2);
                    for (row, line) in image.px.chunks(image.w).enumerate() {
                        let at = (top + row) * w + left;
                        out[at..at + image.w].copy_from_slice(line);
                    }
                    at += 1;
                    found = Found::Picture(out, files.len() > 1);
                    break;
                }
                // Not a picture after all.
                Err(_) if File::open(&files[at]).is_ok() => {
                    files.swap_remove(at);
                }
                Err(_) => {
                    at += 1;
                    tries -= 1;
                }
            }
        }
        if matches!(found, Found::Nothing) {
            files.clear();
        }
        if bring.send(found).is_err() {
            return;
        }
    }
}

impl Pictures {
    pub fn new(w: usize, h: usize, s: &Settings, rng: &mut Rng) -> Self {
        let folder = s.text("pictures_folder");
        let folder = if folder.is_empty() { default_folder().unwrap_or_default() } else { folder.into() };
        let (ask, asked) = channel();
        let (bring, found) = channel();
        let (place, size, own) = (folder.clone(), s.factor("pictures_size"), Rng::new(rng.next_u64()));
        std::thread::spawn(move || load(place, [w, h], size, own, asked, bring));
        let _ = ask.send(());
        let mut show = Pictures {
            w,
            h,
            shown: vec![0; w * h],
            from: Vec::new(),
            to: Vec::new(),
            folder,
            ask,
            found,
            asked: true,
            next: None,
            any: false,
            many: true,
            effects: s.on("pictures_effects"),
            effect: 0,
            every: s.int("pictures_secs") as f64,
            time: 0.0,
            everything: [[0, 0, w, h]],
        };
        // Usually there is something to show at once.
        if let Ok(found) = show.found.recv_timeout(Duration::from_millis(150)) {
            show.take(found, rng);
        }
        show
    }

    /// Handles an answer of the loading thread. Returns true if the picture
    /// changed.
    fn take(&mut self, found: Found, rng: &mut Rng) -> bool {
        self.asked = false;
        match found {
            Found::Picture(picture, many) => {
                self.many = many;
                if self.any {
                    self.next = Some(picture);
                    return false;
                }
                self.shown = picture;
                self.any = true;
            }
            // Keep the last picture when a drive is gone.
            Found::Nothing if self.any => {
                self.time = self.every - AHEAD - RETRY as f64;
                return false;
            }
            Found::Nothing => self.message(rng),
        }
        self.time = 0.0;
        true
    }

    /// Every time at another place, to spare the screen.
    fn message(&mut self, rng: &mut Rng) {
        let height = (self.h / 30).max(9);
        let line = |text: &str| glyphs::label(text, "Segoe UI", height, 400);
        let mut folder: Vec<char> = self.folder.display().to_string().chars().collect();
        let mut lines = [line("There are no pictures in"), line(&folder.iter().collect::<String>())];
        // The end of a long path says the most.
        while lines[1].w > self.w && folder.len() > 4 {
            folder.drain(..(folder.len() / 10).max(1));
            lines[1] = line(&format!("...{}", folder.iter().collect::<String>()));
        }
        self.shown.fill(0);
        let width = lines[0].w.max(lines[1].w);
        let mut top = rng.below(self.h.saturating_sub(lines[0].h + lines[1].h) + 1);
        let left = rng.below(self.w.saturating_sub(width) + 1);
        for label in lines {
            let left = left + (width - label.w) / 2;
            for y in 0..label.h.min(self.h.saturating_sub(top)) {
                for x in 0..label.w.min(self.w.saturating_sub(left)) {
                    self.shown[(top + y) * self.w + left + x] = label.cover[y * label.w + x] as u32 * 0x010101;
                }
            }
            top += label.h;
        }
    }

    /// Shows the transition at `k` in 0..1.
    fn blend(&mut self, k: f32) {
        let (w, h) = (self.w, self.h);
        let (x, y) = ((k * w as f32) as usize, (k * h as f32) as usize);
        let (from, to) = (&self.from, &self.to);
        for (row, line) in self.shown.chunks_mut(w).enumerate() {
            let (old, new) = (&from[row * w..][..w], &to[row * w..][..w]);
            match self.effect {
                0 => {
                    let k = (k * 256.0) as u32;
                    for ((p, &a), &b) in line.iter_mut().zip(old).zip(new) {
                        let part = |mask: u32| ((a & mask) * (256 - k) >> 8 & mask) + ((b & mask) * k >> 8 & mask);
                        *p = part(0xFF00FF) + part(0x00FF00);
                    }
                }
                // Uncover from the left, or from the top.
                1 => {
                    line[..x].copy_from_slice(&new[..x]);
                    line[x..].copy_from_slice(&old[x..]);
                }
                2 => line.copy_from_slice(if row < y { new } else { old }),
                // Push in from the right.
                3 => {
                    line[..w - x].copy_from_slice(&old[x..]);
                    line[w - x..].copy_from_slice(&new[..x]);
                }
                // Blinds.
                _ => {
                    let strip = (h / 12).max(1);
                    let open = (row % strip) as f32 / (strip as f32) < k;
                    line.copy_from_slice(if open { new } else { old });
                }
            }
        }
    }
}

impl Effect for Pictures {
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool {
        self.time += dt;
        if !self.to.is_empty() {
            if self.time < 0.0 {
                let k = (1.0 + self.time / CHANGE) as f32;
                self.blend(k * k * (3.0 - 2.0 * k));
            } else {
                self.shown = std::mem::take(&mut self.to);
                self.from = Vec::new();
            }
            return true;
        }
        if self.asked {
            if let Ok(found) = self.found.try_recv() {
                return self.take(found, rng);
            }
        } else if self.next.is_none() && self.many {
            let wait = if self.any { self.every - AHEAD } else { RETRY as f64 };
            if self.time >= wait {
                self.asked = self.ask.send(()).is_ok();
            }
        }
        if self.time < self.every {
            return false;
        }
        let Some(next) = self.next.take() else { return false };
        if self.effects {
            self.from = self.shown.clone();
            self.to = next;
            self.effect = rng.below(5);
            self.time = -CHANGE;
            false
        } else {
            self.shown = next;
            self.time = 0.0;
            true
        }
    }

    fn pixels(&self) -> &[u32] {
        &self.shown
    }

    fn dirty(&self) -> Option<&[Area]> {
        Some(&self.everything)
    }

    fn frame_secs(&self) -> f64 {
        // The runner caps the time it reports, so look several times.
        if self.to.is_empty() { 0.2 } else { 1.0 / 120.0 }
    }
}
