//! The list of screensavers and their settings. The settings window and the
//! settings file are both built from it.

use crate::dvd::Dvd;
use crate::flower::Flower;
use crate::flying::Flying;
use crate::lines::Lines;
use crate::logo::Logo;
use crate::marquee::Marquee;
use crate::maze::MazeSaver;
use crate::pictures::Pictures;
use crate::pipes::Pipes;
use crate::rng::Rng;
use crate::settings::Settings;
use crate::stars::Stars;
use crate::text3d::Text3d;
use crate::Effect;

type Make = fn(usize, usize, &Settings, &mut Rng) -> Box<dyn Effect>;

pub struct Saver {
    /// File name without `.scr`, and start of its setting keys.
    pub id: &'static str,
    pub title: &'static str,
    pub options: &'static [Setting],
    pub make: Make,
}

pub struct Setting {
    /// Key in the settings file.
    pub key: &'static str,
    pub label: &'static str,
    pub control: Control,
}

pub enum Control {
    /// Lowest, highest, step, default, unit.
    Number(i32, i32, i32, i32, &'static str),
    /// Names, and the default one.
    Choice(&'static [&'static str], i32),
    Switch(bool),
    /// Longest length in characters, default.
    Text(usize, &'static str),
    /// Empty stands for the user's pictures folder.
    Folder,
    /// Path of a picture; empty stands for the built-in one.
    Picture,
}

use Control::*;

const fn setting(key: &'static str, label: &'static str, control: Control) -> Setting {
    Setting { key, label, control }
}

const fn speed(key: &'static str) -> Setting {
    setting(key, "Speed", Number(25, 400, 25, 100, "%"))
}

pub static SAVERS: [Saver; 13] = [
    Saver {
        id: "pipes3d",
        title: "3D Pipes",
        options: &[
            speed("pipes_speed"),
            setting("pipes_count", "Pipes per scene", Number(1, 10, 1, 5, "")),
            setting("pipes_joints", "Joints", Choice(&["Elbows", "Balls", "Mixed"], 0)),
        ],
        make: |w, h, s, r| Box::new(Pipes::new(w, h, s, r)),
    },
    Saver {
        id: "maze3d",
        title: "3D Maze",
        options: &[
            speed("maze_speed"),
            setting("maze_size", "Maze size", Number(5, 30, 1, 10, " cells")),
            setting("maze_objects", "Rat, signs and solids", Switch(true)),
            setting("maze_sharp", "Full resolution (uses more CPU)", Switch(false)),
        ],
        make: |w, h, s, r| Box::new(MazeSaver::new(w, h, s, r)),
    },
    Saver {
        id: "flower3d",
        title: "3D Flower Box",
        options: &[
            speed("flower_speed"),
            setting("flower_size", "Size", Number(20, 100, 5, 50, "%")),
            setting("flower_shape", "Shape", Choice(&["Cube", "Tetra", "Pyramid", "Tube", "Spring"], 0)),
            setting("flower_cycle", "Changing colors", Switch(false)),
        ],
        make: |w, h, s, r| Box::new(Flower::new(w, h, s, r)),
    },
    Saver {
        id: "flying3d",
        title: "3D Flying Objects",
        options: &[
            setting("flying_style", "Object", Choice(&["Flag", "Ribbon", "Two ribbons", "Twist", "Splash", "Explode"], 0)),
            speed("flying_speed"),
            setting("flying_size", "Size", Number(10, 60, 5, 20, "%")),
        ],
        make: |w, h, s, r| Box::new(Flying::new(w, h, s, r)),
    },
    Saver {
        id: "text3d",
        title: "3D Text",
        options: &[
            setting("text3d_text", "Text", Text(16, "OpenGL")),
            setting("text3d_clock", "Show", Choice(&["Text", "Clock"], 0)),
            speed("text3d_speed"),
            setting("text3d_size", "Size", Number(20, 100, 5, 40, "%")),
            setting("text3d_motion", "Motion", Choice(&["Spin", "Seesaw", "Wobble", "Tumble"], 0)),
            setting("text3d_color", "Color", Choice(&["Silver", "Gold", "Blue", "Changing"], 0)),
        ],
        make: |w, h, s, r| Box::new(Text3d::new(w, h, s, r)),
    },
    Saver {
        id: "starfield",
        title: "Starfield",
        options: &[
            speed("starfield_speed"),
            setting("starfield_count", "Stars", Number(10, 400, 10, 50, "")),
        ],
        make: |w, h, s, r| Box::new(Stars::starfield(w, h, s, r)),
    },
    Saver {
        id: "flywin",
        title: "Flying Windows",
        options: &[speed("flywin_speed"), setting("flywin_count", "Windows", Number(10, 400, 10, 100, ""))],
        make: |w, h, s, r| Box::new(Stars::windows(w, h, s, r)),
    },
    Saver {
        id: "mystify",
        title: "Mystify",
        options: &[
            speed("mystify_speed"),
            setting("mystify_shapes", "Shapes", Number(1, 5, 1, 2, "")),
            setting("mystify_lines", "Lines per shape", Number(1, 30, 1, 8, "")),
        ],
        make: |w, h, s, r| Box::new(Lines::mystify(w, h, s, r)),
    },
    Saver {
        id: "beziers",
        title: "Beziers",
        options: &[
            speed("beziers_speed"),
            setting("beziers_shapes", "Loops", Number(1, 5, 1, 1, "")),
            setting("beziers_style", "Style", Choice(&["Windows XP", "Windows 98"], 0)),
        ],
        make: |w, h, s, r| Box::new(Lines::beziers(w, h, s, r)),
    },
    Saver {
        id: "marquee",
        title: "Marquee",
        options: &[
            setting("marquee_text", "Text", Text(200, "Your text goes here.")),
            speed("marquee_speed"),
            setting("marquee_size", "Text size", Number(3, 40, 1, 4, "%")),
            setting("marquee_place", "Position", Choice(&["Centered", "Random"], 0)),
            setting("marquee_color", "Colors", Choice(&["Classic", "Green", "White"], 0)),
        ],
        make: |w, h, s, r| Box::new(Marquee::new(w, h, s, r)),
    },
    Saver {
        id: "logo",
        title: "Jumping Logo",
        options: &[
            setting("logo_file", "Picture", Picture),
            setting("logo_size", "Size", Number(5, 60, 5, 15, "%")),
            setting("logo_motion", "Motion", Choice(&["Jump", "Bounce"], 0)),
            setting("logo_secs", "Time between jumps", Number(2, 60, 1, 10, " s")),
        ],
        make: |w, h, s, r| Box::new(Logo::new(w, h, s, r)),
    },
    Saver {
        id: "dvd",
        title: "DVD Logo",
        options: &[
            setting("dvd_text", "Text", Text(12, "DVD")),
            speed("dvd_speed"),
            setting("dvd_size", "Size", Number(5, 50, 1, 17, "%")),
            setting("dvd_colors", "New color at every bounce", Switch(true)),
        ],
        make: |w, h, s, r| Box::new(Dvd::new(w, h, s, r)),
    },
    Saver {
        id: "pictures",
        title: "My Pictures",
        options: &[
            setting("pictures_folder", "Folder", Folder),
            setting("pictures_secs", "Time per picture", Number(3, 180, 1, 6, " s")),
            setting("pictures_size", "Largest size", Number(25, 100, 5, 90, "%")),
            setting("pictures_effects", "Transition effects", Switch(true)),
        ],
        make: |w, h, s, r| Box::new(Pictures::new(w, h, s, r)),
    },
];

/// Options for showing the screensaver on a locked PC, see `lock.rs`.
pub static LOCK: [Setting; 2] = [
    setting("lock_on", "Show the screensaver when I lock the PC", Switch(false)),
    setting("lock_most", "Then sleep after", Number(1, 12, 1, 3, " h")),
];

pub fn find(id: &str) -> Option<usize> {
    SAVERS.iter().position(|s| s.id.eq_ignore_ascii_case(id))
}

impl Saver {
    /// Screen pixels per rendered pixel when fullscreen.
    pub fn pixel_size(&self, s: &Settings) -> usize {
        if self.id == "maze3d" && !s.on("maze_sharp") { 2 } else { 1 }
    }
}
