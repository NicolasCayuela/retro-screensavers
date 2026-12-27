//! Writes raw RGB frames of a screensaver, for making GIFs and checking the
//! rendering without opening a window.
//! Usage: dump_frames <id> <out> <w> <h> <fps> <frames> [seed] [key=value ...]
//! With `-` as output, prints frame times instead.

use std::io::{BufWriter, Write};

use win_screensavers::{rng::Rng, savers, settings::Settings};

fn dump(saver: &savers::Saver, settings: &Settings, out: &str, n: [usize; 5]) {
    let [w, h, fps, frames, seed] = n;
    let mut rng = Rng::new(seed as u64);
    let mut fx = (saver.make)(w, h, settings, &mut rng);
    if out == "-" {
        let mut times: Vec<u128> = (0..frames)
            .map(|_| {
                let start = std::time::Instant::now();
                fx.update(1.0 / fps as f64, &mut rng);
                start.elapsed().as_micros()
            })
            .collect();
        times.sort();
        let at = |percent: usize| times[(times.len() - 1) * percent / 100];
        println!("us/frame: best {}, median {}, 90% {}, worst {}", at(0), at(50), at(90), at(100));
        return;
    }
    let mut file = BufWriter::new(std::fs::File::create(out).unwrap());
    for _ in 0..frames {
        fx.update(1.0 / fps as f64, &mut rng);
        let bytes: Vec<u8> = fx.pixels().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        file.write_all(&bytes).unwrap();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize| args.get(i).map_or(1, |s| s.parse().expect("number"));
    let n = [num(2), num(3), num(4), num(5), num(6)];
    let mut settings = Settings::default();
    for (key, value) in args.iter().skip(7).filter_map(|a| a.split_once('=')) {
        settings.set(key, value);
    }
    let saver = &savers::SAVERS[savers::find(&args[0]).expect("unknown screensaver")];
    dump(saver, &settings, &args[1], n);
}
