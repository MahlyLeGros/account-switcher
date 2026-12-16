use std::{fs, path::Path, time::Instant};
use switcher_core::Store;
fn mesure<F: FnMut()>(mut essais: F) -> f64 {
    for _ in 0..5 {
        essais()
    }
    let mut temps = Vec::new();
    for _ in 0..31 {
        let start = Instant::now();
        essais();
        temps.push(start.elapsed());
    }
    temps.sort();
    temps[15].as_secs_f64() * 1000.0
}
fn lectures(s: &Store) {
    std::hint::black_box(s.enabled_launchers().unwrap());
    for id in ["epic", "riot", "steam", "battlenet", "ubisoft"] {
        std::hint::black_box(s.list(id).unwrap());
        std::hint::black_box(s.current(id));
    }
}
fn run(base: &Path) {
    for profils in [0, 5, 20, 50] {
        let dir = base.join(profils.to_string());
        for i in 0..profils {
            let profile = dir.join(format!("profiles/riot/p{i}"));
            fs::create_dir_all(profile.join("Data")).unwrap();
            fs::write(profile.join("format.txt"), b"2").unwrap();
            for j in 0..20 {
                fs::write(profile.join(format!("Data/f{j}.dpapi")), [0u8; 32]).unwrap();
            }
        }
        let s = Store::open(&dir).unwrap();
        s.set_enabled_launchers(&["riot".into()]).unwrap();
        let ouvertures = |n: usize| {
            for _ in 1..n {
                std::hint::black_box(Store::open(&dir).unwrap());
            }
            lectures(&Store::open(&dir).unwrap());
        };
        println!(
            "n={profils} 4x={:.3}ms 1x={:.3}ms lectures_seules={:.3}ms",
            mesure(|| ouvertures(4)),
            mesure(|| ouvertures(1)),
            mesure(|| lectures(&s))
        );
    }
}
fn main() {
    let temp = tempfile::tempdir().unwrap();
    run(temp.path());
}
