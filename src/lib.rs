//! Classic Windows screensavers. Each one implements [`Effect`] and is listed
//! in [`savers::SAVERS`].
//!
//! There is a single program: copied to `<id>.scr` it is that screensaver,
//! under any other name it is the settings window. Windows launches a `.scr`
//! with `/s` (run), `/c` (configure) or `/p <hwnd>` (preview).

pub mod config;
mod draw;
mod dvd;
mod flower;
mod flying;
mod glyphs;
mod images;
mod lines;
pub mod lock;
mod logo;
mod marquee;
mod maze;
mod pictures;
mod pipes;
mod raster;
pub mod rng;
pub mod runner;
pub mod savers;
pub mod settings;
pub mod system;
mod stars;
mod text3d;
mod textures;
mod ui;

use rng::Rng;

/// Rectangle as left, top, right, bottom.
pub type Area = [usize; 4];

/// One animated screensaver, drawing into its own `w * h` 0RGB buffer.
pub trait Effect {
    /// Advances the animation. Returns false when the picture is unchanged,
    /// so the runner can skip the copy to the screen.
    fn update(&mut self, dt: f64, rng: &mut Rng) -> bool;
    fn pixels(&self) -> &[u32];
    /// Areas changed by the last update; `None` means everything.
    fn dirty(&self) -> Option<&[Area]> {
        None
    }
    /// Seconds until the next update is worth doing.
    fn frame_secs(&self) -> f64 {
        1.0 / 120.0
    }
}
