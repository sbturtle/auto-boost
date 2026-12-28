//! 펭귄. 날개를 파닥이다가 만세를 한다.

use super::moves::*;
use super::{flip, Eye, Part, Pen, Pose, BLUSH, ORANGE, SIDES, WHITE};

/// 두 날개를 든 만큼(도)
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Form {
    left: f32,
    right: f32,
}

pub const ACT: Act = Act { plan: Plan { turn: 1_500.0, lap: FLAP, busy: BUSY }, pose, spray };
const BUSY: f32 = 3_000.0;
/// 날개를 한 번 파닥이는 시간
const FLAP: f32 = 300.0;

fn pose(Now { t, all, won }: Now) -> Pose {
    let of = |left, right| Pose::of(Part::Penguin(Form { left, right }));
    if t < BUSY {
        let k = part(t, 0.0, 200.0);
        let up = (1.0 - (t / FLAP * std::f32::consts::TAU).cos()) / 2.0;
        let (y, tilt) = ((0.8 - 3.2 * up) * k, 3.5 * beat(all, 0.8) * k);
        return Pose { y, tilt, ripple: k, ..of(82.0 * up * k, 82.0 * up * k) };
    }
    let u = t - BUSY;
    if !won {
        return of(0.0, 0.0);
    }
    if u < 130.0 {
        let k = out(u / 130.0);
        return Pose { tall: 1.0 - 0.12 * k, wide: 1.0 + 0.06 * k, ..of(10.0, 10.0) };
    }
    if u < 760.0 {
        let (k, arm) = (hop(part(u, 130.0, 760.0)), 82.0 * out(part(u, 130.0, 330.0)));
        return Pose { y: -16.0 * k, tall: 1.0 + 0.06 * k, eye: Eye::Glad, ..of(arm, arm) };
    }
    let up = 1.0 - ease(part(u, 2_600.0, 3_000.0));
    let sway = 13.0 * beat(u, 1.9) * (1.0 - part(u, 2_200.0, 2_600.0));
    let eye = if u < GLAD { Eye::Glad } else { Eye::Open };
    let tall = 1.0 - 0.1 * (-(u - 760.0) / 90.0).exp();
    Pose { tilt: sway * 0.25, tall, eye, ..of((78.0 + sway) * up, (78.0 - sway) * up) }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    let mut both = |count, x: f32| SIDES.into_iter().for_each(|side| s.splash(count, x * side));
    for n in 0..(BUSY / FLAP) as i32 {
        if span.once((n as f32 + 0.8) * FLAP) {
            both(3, 14.0);
        }
    }
    if now.won && span.once(BUSY + 760.0) {
        both(6, 8.0);
    }
}

impl Pen<'_> {
    pub fn penguin(&self, f: Form) {
        for (side, arm) in [(-1.0, f.left), (1.0, -f.right)] {
            let up = part(arm.abs(), 20.0, 80.0);
            let long = 1.0 + 0.34 * up;
            self.about((7.6 * side, -5.8), arm, (long, long), (0.0, -2.4 * up), || {
                let wing = [(7.4, -8.4), (11.4, -6.4), (14.2, -2.0), (12.0, -0.6), (7.6, -2.6)];
                self.blob(&flip(wing, side), self.shade);
            });
        }
        for side in SIDES {
            self.oval((3.9 * side, 6.2), (3.0, 1.5), ORANGE);
        }
        self.oval((0.0, -6.2), (9.6, 12.4), self.body);
        self.oval((0.0, -1.6), (6.9, 8.2), WHITE);
        for side in SIDES {
            self.oval((3.1 * side, -11.4), (3.9, 4.0), WHITE);
            self.g.dot((5.4 * side, -9.2), 1.35, BLUSH);
            self.eye((3.2 * side, -11.8), 1.3);
        }
        self.blob(&[(-2.0, -9.9), (0.0, -10.7), (2.0, -9.9), (0.0, -7.9)], ORANGE);
    }
}
