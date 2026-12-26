//! One frame's light as the program computes it, without noise: tile PACK CLIP FRAME LOOK OUT.ppm
//! $COARSE: as the small eyes beside the big one are drawn.
//! CLIP `free` takes FRAME as yaw,pitch,lid and mixes. For comparing with the renders.
use stareback::grid::hex;
use stareback::real::lens::{Lens, Light, Part, Person, Pose, Room, Shot, COARSE, FINE};
use stareback::real::pack::Pack;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut pack = Pack::open(a[0].as_ref())?;
    let size = if std::env::var_os("COARSE").is_some() { COARSE } else { FINE };
    let mut lens = Lens::new(hex("#0b0e14"), size);
    let who = [("amber", Person::Amber), ("blue", Person::Blue), ("dark", Person::Dark), ("black", Person::Black)];
    let light = [("day", Light::Day), ("night", Light::Night), ("infrared", Light::Infrared)];
    let (w, l) = a[3].split_once('-').ok_or("LOOK is like amber-day")?;
    let of = |n: &str| who.iter().find(|x| x.0 == n).map(|x| x.1);
    lens.choose(&pack, of(w).ok_or("who?")?, light.iter().find(|x| x.0 == l).ok_or("light?")?.1)?;
    let (pose, gaze) = if a[1] == "free" {
        let v: Vec<f64> = a[2].split(',').map(|v| v.parse()).collect::<Result<_, _>>()?;
        (Pose::Free(v[0], v[1], v[2]), (v[0], v[1]))
    } else {
        let f = pack.clip(&a[1])[a[2].parse::<usize>()?].clone();
        (Pose::Stored(f.0), (f.1, f.2))
    };
    let grain = std::env::var("GRAIN").map_or(0.0, |g| g.parse().unwrap_or(0.0));
    let shot = Shot { pose, gain: 1.5, zoom: 1.0, grain, frame: 1 };
    let t = std::time::Instant::now();
    let room = Room::new();
    let mut said = format!("room {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    lens.shoot(&room, &mut pack, &shot, gaze, Part::All)?;
    let mut time = |what: &str, part: Part, turn: f64| -> Result<(), Box<dyn std::error::Error>> {
        let t = std::time::Instant::now();
        for k in 0..100 {
            let mut shot = shot.clone();
            if let Pose::Free(yaw, _, _) = &mut shot.pose {
                *yaw += turn * (k % 2) as f64;
            }
            lens.shoot(&room, &mut pack, &shot, gaze, part)?;
        }
        said += &format!(", {what} {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
        Ok(())
    };
    time("ball", Part::Ball, 0.2)?;
    time("all", Part::All, 0.2)?;
    time("grain alone", Part::All, 0.0)?;
    lens.shoot(&room, &mut pack, &shot, gaze, Part::All)?;
    println!("{said}");
    let mut out = format!("P6 {} {} 255\n", size.w, size.h).into_bytes();
    out.extend(lens.tile.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    Ok(std::fs::write(&a[4], out)?)
}
