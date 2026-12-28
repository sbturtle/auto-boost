//! 오리. 물 빠지는 욕조에서처럼 빙글빙글 돌다가 거품 모자를 쓴다.

use super::moves::*;
use super::{Eye, Part, Pen, Pose, BLUSH, ORANGE, SIDES};
use crate::gfx::rgb;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Form {
    /// 돌아선 만큼(도). 0 이면 왼쪽, 90 이면 앞을 본다.
    turn: f32,
    /// 거품 모자의 크기(0~1)
    foam: f32,
}

pub const ACT: Act = Act { plan: Plan { turn: 1_500.0, lap: LAP, busy: BUSY }, pose, spray };
const BUSY: f32 = 3_000.0;
/// 한 바퀴 도는 시간
const LAP: f32 = 500.0;

/// 0.5초 동안 빨라지고, 고르게 돌다가, 0.5초 동안 느려진다. 모두 다섯 바퀴다.
fn turned(t: f32) -> f32 {
    let speed = 360.0 / LAP;
    if t < 500.0 {
        speed * t * t / 1_000.0
    } else if t < BUSY - 500.0 {
        speed * (t - 250.0)
    } else {
        let left = (BUSY - t).max(0.0);
        1_800.0 - speed * left * left / 1_000.0
    }
}

fn pose(Now { t, won, .. }: Now) -> Pose {
    if t < BUSY {
        let turn = turned(t);
        let ((sin, cos), k) = (turn.to_radians().sin_cos(), part(t, 0.0, 500.0) * (1.0 - part(t, 2_600.0, BUSY)));
        let part = Part::Duck(Form { turn, foam: 0.0 });
        return Pose { x: 5.0 * sin * k, y: cos * k, tilt: 5.0 * sin * k, ripple: k, ..Pose::of(part) };
    }
    let u = t - BUSY;
    // 어지러워서 잠깐 비틀거린다
    let (tilt, y) = (9.0 * (-u / 420.0).exp() * beat(u, 2.4), -3.0 * hop(part(u, 0.0, 380.0)));
    let foam = if won { over(part(u, 60.0, 460.0)) * (1.0 - part(u, GLAD, GLAD + 350.0)) } else { 0.0 };
    let eye = if won && u < GLAD { Eye::Glad } else { Eye::Open };
    Pose { y, tilt, eye, ..Pose::of(Part::Duck(Form { turn: 0.0, foam })) }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    for _ in span.every((400.0, 2_700.0), 170.0) {
        s.drip(2, 10.0 * turned(now.t).to_radians().sin(), 0.8);
    }
    if now.won && span.once(BUSY) {
        s.splash(4, -4.0);
    }
    for _ in span.every((BUSY + 200.0, BUSY + 2_600.0), 520.0).filter(|_| now.won) {
        s.bubble((-6.0, -21.0), 1.0);
    }
}

impl Pen<'_> {
    pub fn duck(&self, f: Form) {
        let (sin, cos) = f.turn.to_radians().sin_cos();
        if cos.abs() > sin.abs() {
            let wide = cos.signum() * (0.55 + 0.45 * cos.abs());
            self.g.moved((0.0, 0.0), 0.0, (wide, 1.0), || self.duck_side(f.foam));
        } else if sin > 0.0 {
            self.g.moved((0.0, 0.0), 0.0, (0.8 + 0.2 * sin, 1.0), || self.duck_front(-4.4 * cos));
        } else {
            self.g.moved((0.0, 0.0), 0.0, (0.8 - 0.2 * sin, 1.0), || self.duck_back(4.4 * cos));
        }
    }

    fn duck_side(&self, foam: f32) {
        let beak = [(-10.6, -13.6), (-13.4, -12.8), (-16.8, -12.4), (-15.6, -10.2), (-12.6, -9.2), (-10.0, -9.8)];
        let body = [
            (-10.6, -1.5),
            (-8.0, 3.6),
            (-1.0, 5.6),
            (6.5, 4.4),
            (11.0, -0.6),
            (13.6, -8.2),
            (10.4, -7.2),
            (6.4, -4.6),
            (1.6, -5.4),
            (-4.0, -8.6),
            (-9.2, -6.4),
        ];
        let wing = [(-1.6, -1.8), (1.0, 1.4), (5.6, 1.0), (8.6, -2.8), (5.0, -2.6), (1.4, -3.6)];
        self.blob(&beak, ORANGE);
        self.blob(&body, self.body);
        self.oval((-5.6, -12.6), (6.6, 6.6), self.body);
        self.blob(&wing, self.shade);
        self.g.dot((-4.0, -10.2), 1.5, BLUSH);
        self.eye_on_body((-8.0, -13.8), 1.25);
        if foam > 0.02 {
            self.about((-5.6, -17.0), 0.0, (foam, foam), (0.0, 0.0), || self.foam());
        }
    }

    fn foam(&self) {
        let puffs = [
            (-9.6, -18.0, 2.1),
            (-1.6, -17.9, 2.2),
            (-7.4, -20.0, 2.5),
            (-3.8, -20.2, 2.6),
            (-5.6, -18.2, 2.9),
            (-5.9, -22.4, 1.9),
        ];
        // 테를 먼저 다 그려야 거품끼리 겹친 자리에 줄이 남지 않는다
        for (grow, c) in [(0.3, rgb(0xA9C6EE)), (-0.25, rgb(0xFFFFFF))] {
            for (x, y, r) in puffs {
                self.g.dot((x, y), r + grow, c);
            }
        }
    }

    fn duck_front(&self, shift: f32) {
        self.oval((0.0, -1.2), (8.8, 6.8), self.body);
        for side in SIDES {
            self.oval((7.6 * side, -1.6), (2.1, 3.6), self.shade);
        }
        self.oval((0.0, -12.6), (6.6, 6.6), self.body);
        self.g.moved((shift, 0.0), 0.0, (1.0, 1.0), || {
            for side in SIDES {
                self.eye_on_body((3.0 * side, -13.7), 1.25);
                self.g.dot((4.7 * side, -10.8), 1.4, BLUSH);
            }
            self.oval((0.0, -10.7), (2.9, 1.9), ORANGE);
        });
    }

    fn duck_back(&self, shift: f32) {
        self.oval((0.0, -1.2), (8.8, 6.8), self.body);
        self.oval((0.0, -12.6), (6.6, 6.6), self.body);
        self.g.moved((shift, 0.0), 0.0, (1.0, 1.0), || {
            self.blob(&[(-3.4, -3.4), (-1.6, -7.4), (0.0, -9.6), (1.6, -7.4), (3.4, -3.4), (0.0, -1.6)], self.shade);
        });
    }
}
