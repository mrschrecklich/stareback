//! The ways the big eye turns real for a while. What they show is in `real::turn`; here is only
//! when they may come.
use super::scene::*;
use crate::real::turn::Way;

struct TurnsReal(Meta, Way);

/// The length is a guess: `Engine` asks the turn itself.
const REAL: Meta = Meta { kind: Kind::Real, level: 1, length: 60.0, rest: 0.0, needs_eye: true, still: true, hooks: EYE, ..SCENE };

impl Scene for TurnsReal {
    fn meta(&self) -> &Meta {
        &self.0
    }

    fn real(&self) -> Option<Way> {
        Some(self.1)
    }
}

pub fn scenes() -> Vec<Box<dyn Scene>> {
    let one = |name, help, level, weight, way| -> Box<dyn Scene> {
        Box::new(TurnsReal(Meta { name, help, level, weight, ..REAL }, way))
    };
    vec![
        one("real-glitch", "it finds out that it can be real, and has to go back", 1, 3.0, Way::Glitch),
        one("real-changing", "its characters thin out until a real eye looks at you", 1, 2.0, Way::Changing),
        one("real-birth", "something presses against the slit of the eye, and loses", 2, 1.5, Way::Birth),
        one("real-hatching", "the eye becomes an egg, and something in it looks out", 2, 1.5, Way::Hatching),
    ]
}
