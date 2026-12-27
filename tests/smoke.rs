use win_screensavers::{rng::Rng, savers, settings::Settings};

const SIZES: [(usize, usize); 6] = [(320, 240), (320, 180), (198, 111), (120, 213), (66, 37), (16, 16)];

/// Runs a screensaver and checks its picture, and that nothing changes
/// outside the areas it reports.
fn exercise(id: &str, options: &[(&str, &str)], sizes: &[(usize, usize)], dt: f64, frames: usize) {
    let saver = &savers::SAVERS[savers::find(id).unwrap()];
    let mut settings = Settings::default();
    for (key, value) in options {
        settings.set(key, value);
        assert_eq!(settings.text(key), *value);
    }
    for (seed, &(w, h)) in sizes.iter().enumerate() {
        let mut rng = Rng::new(seed as u64);
        let mut fx = (saver.make)(w, h, &settings, &mut rng);
        let mut lit = false;
        let mut screen = fx.pixels().to_vec();
        for frame in 0..frames {
            if id == "pictures" {
                // They are loaded in the background.
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let changed = fx.update(dt, &mut rng);
            assert!(fx.frame_secs() > 0.0);
            let px = fx.pixels();
            assert_eq!(px.len(), w * h);
            lit |= px.iter().any(|&p| p != 0);
            // Comparing every picture would be slow.
            if frame < 200 {
                if changed {
                    for &[x0, y0, x1, y1] in fx.dirty().unwrap_or(&[[0, 0, w, h]]) {
                        assert!(x1 <= w && y1 <= h, "{id}: area outside the picture");
                        for y in y0..y1 {
                            screen[y * w + x0.min(x1)..y * w + x1].copy_from_slice(&px[y * w + x0.min(x1)..y * w + x1]);
                        }
                    }
                }
                assert!(screen == px, "{id} {options:?} {w}x{h}: change not reported in frame {frame}");
            }
        }
        assert!(lit, "{id} {options:?} {w}x{h}: nothing drawn");
    }
}

/// Lowest, highest and in-between values of one option.
fn each(id: &str, key: &str, values: &[&str]) {
    for value in values {
        exercise(id, &[(key, value)], &SIZES, 0.1, 150);
    }
}

#[test]
fn pipes() {
    for joints in ["0", "1", "2"] {
        exercise("pipes3d", &[("pipes_joints", joints)], &SIZES[..4], 0.25, 1500);
    }
}

#[test]
fn maze() {
    exercise("maze3d", &[], &SIZES, 0.1, 1500);
    exercise("maze3d", &[("maze_size", "5"), ("maze_speed", "400")], &SIZES[..1], 0.1, 4000);
}

#[test]
fn flower() {
    each("flower3d", "flower_shape", &["0", "1", "2", "3", "4"]);
    each("flower3d", "flower_size", &["20", "100"]);
}

#[test]
fn flying() {
    each("flying3d", "flying_style", &["0", "1", "2", "3", "4", "5"]);
    each("flying3d", "flying_size", &["10", "60"]);
}

#[test]
fn text() {
    each("text3d", "text3d_motion", &["0", "1", "2", "3"]);
    each("text3d", "text3d_size", &["20", "95", "100"]);
    each("text3d", "text3d_text", &["i", "\u{e9}\u{4e2d}"]);
    // Too small to see at 16 pixels.
    exercise("text3d", &[("text3d_text", "WWWWWWWWWWWWWWWW")], &SIZES[..4], 0.1, 150);
    each("text3d", "text3d_clock", &["1"]);
}

#[test]
fn empty_text() {
    for (id, key) in [("text3d", "text3d_text"), ("marquee", "marquee_text")] {
        let mut settings = Settings::default();
        settings.set(key, "");
        let mut rng = Rng::new(1);
        let mut fx = (savers::SAVERS[savers::find(id).unwrap()].make)(320, 240, &settings, &mut rng);
        for _ in 0..100 {
            fx.update(0.1, &mut rng);
        }
        assert!(fx.pixels().iter().any(|&p| p != fx.pixels()[0]), "{id}: the default text is missing");
    }
}

/// Screens far from the usual shape.
#[test]
fn long_screens() {
    for saver in savers::SAVERS.iter().filter(|s| s.id != "pictures") {
        exercise(saver.id, &[], &[(480, 100), (100, 480)], 0.1, 150);
    }
}

#[test]
fn stars() {
    each("starfield", "starfield_count", &["10", "400"]);
    each("flywin", "flywin_count", &["10", "400"]);
}

#[test]
fn lines() {
    each("mystify", "mystify_lines", &["1", "30"]);
    each("mystify", "mystify_speed", &["25", "400"]);
    each("beziers", "beziers_style", &["0", "1"]);
}

#[test]
fn flat() {
    each("marquee", "marquee_size", &["3", "28", "40"]);
    each("marquee", "marquee_place", &["1"]);
    each("logo", "logo_motion", &["0", "1"]);
    each("logo", "logo_size", &["5", "60"]);
}

#[test]
fn pictures() {
    let folder = std::env::temp_dir().join(format!("win-screensavers-test-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("inner")).unwrap();
    for name in ["a.png", "inner/b.PNG"] {
        std::fs::copy("assets/logo.png", folder.join(name)).unwrap();
    }
    std::fs::write(folder.join("broken.jpg"), "not a picture").unwrap();
    let path = folder.to_str().unwrap();
    exercise("pictures", &[("pictures_folder", path), ("pictures_secs", "3")], &SIZES, 0.1, 400);
    std::fs::remove_dir_all(&folder).unwrap();
    // A folder that does not exist shows a message.
    exercise("pictures", &[("pictures_folder", path)], &SIZES, 0.1, 50);
}

#[test]
fn dvd() {
    each("dvd", "dvd_size", &["5", "15", "50"]);
    each("dvd", "dvd_text", &["", "i", "WWWWWWWWWWWW"]);
    each("dvd", "dvd_colors", &["0"]);
    exercise("dvd", &[("dvd_speed", "400")], &SIZES, 0.25, 3000);
}
