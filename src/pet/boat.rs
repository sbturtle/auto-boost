//! 종이배. 종이비행기로 접혀 날다가 깃발을 달고 내려앉는다.

use super::moves::*;
use super::{flip, Part, Pen, Pose, SIDES, WHITE};
use crate::gfx::{mix, rgb};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    /// 깃발을 올린 만큼(0~1)과 바람에 나부끼는 만큼
    Boat { flag: f32, wind: f32 },
    /// 종이비행기. 1 이면 왼쪽, -1 이면 오른쪽, 0 이면 앞을 본다.
    Plane(f32),
}

impl Default for Form {
    fn default() -> Self {
        Form::Boat { flag: 0.0, wind: 0.0 }
    }
}

pub const ACT: Act = Act { plan: Plan { turn: 2_070.0, lap: LAP, busy: BUSY }, pose, spray };
const BUSY: f32 = 3_000.0;
/// 한 바퀴 도는 시간
const LAP: f32 = 1_070.0;
/// 날아오른 높이
const HIGH: f32 = -16.6;

/// 하늘에서 도는 자리와, 앞을 보는 만큼
fn circle(t: f32) -> ((f32, f32), f32) {
    let (sin, cos) = (PI / 2.0 + (t - 560.0) / LAP * TAU).sin_cos();
    let k = ease(part(t, 560.0, 860.0)) * (1.0 - ease(part(t, 2_420.0, 2_700.0)));
    ((k * (17.0 * cos - 5.0), blend(HIGH, 4.6 * sin - 19.0, k)), sin)
}

/// 접히는 동안 옆으로 납작해진다
fn fold(k: f32) -> f32 {
    (k * PI * 0.72).cos().abs().max(0.1)
}

fn pose(Now { t, won, .. }: Now) -> Pose {
    let of = |form| Pose::of(Part::Boat(form));
    let paper = |plane| if plane { Form::Plane(1.0) } else { Form::default() };
    if t < 200.0 {
        let k = out(t / 200.0);
        return Pose { y: 2.4 * k, tall: 1.0 - 0.1 * k, ..of(Form::default()) };
    }
    if t < 560.0 {
        let k = part(t, 200.0, 560.0);
        return Pose { y: 2.4 - 19.0 * out(k), wide: fold(k), tilt: -10.0 * k, ..of(paper(k > 0.72)) };
    }
    if t < 2_700.0 {
        let ((x, y), sin) = circle(t);
        let cos = (PI / 2.0 + (t - 560.0) / LAP * TAU).cos();
        let size = 0.92 + 0.14 * sin;
        let tilt = if sin.abs() > 0.42 { sin.signum() * (6.0 - 12.0 * cos) } else { 16.0 * cos };
        return Pose { x, y, wide: size, tall: size, tilt, ..of(Form::Plane(sin)) };
    }
    if t < BUSY {
        let k = part(t, 2_700.0, BUSY);
        return Pose { y: HIGH * (1.0 - into(k)), wide: fold(0.4 + k), ..of(paper(k < 0.4)) };
    }
    let u = t - BUSY;
    let flag = if won { over(part(u, 180.0, 560.0)) * (1.0 - part(u, GLAD, GLAD + 250.0)) } else { 0.0 };
    let (y, tilt) = (4.6 * (-u / 190.0).exp() * (u / 75.0).sin(), 5.0 * (-u / 900.0).exp() * beat(u, 1.2));
    Pose { y, tilt, ..of(Form::Boat { flag, wind: 1.1 * beat(u, 1.7) }) }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    if span.once(201.0) {
        s.splash(5, 0.0);
    }
    for _ in span.every((560.0, 2_700.0), 90.0) {
        s.trail(circle(now.t).0);
    }
    for side in SIDES.into_iter().filter(|_| span.once(BUSY)) {
        s.splash(6, 9.0 * side);
    }
}

impl Pen<'_> {
    pub fn boat(&self, form: Form) {
        let light = mix(self.body, WHITE, 0.34);
        let (flag, wind) = match form {
            Form::Plane(face) => return self.plane(face, light),
            Form::Boat { flag, wind } => (flag, wind),
        };
        if flag > 0.02 {
            self.about((0.0, -18.0), 0.0, (1.0, flag), (0.0, 0.0), || {
                self.stroke(&[(0.0, -18.0), (0.0, -26.0)], 1.0, rgb(0x8A6A4F));
                // 위아래 변은 바람에 휘고 끝은 뾰족하다
                let edge = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
                    (0..=8).map(|i| i as f32 / 8.0).map(move |t| {
                        let at = |a: f32, b: f32, c: f32| blend(blend(a, b, t), blend(b, c, t), t);
                        (at(a.0, b.0, c.0), at(a.1, b.1, c.1))
                    })
                };
                let tip = (7.4, -23.6 - wind);
                let upper = edge((0.4, -26.0), (3.4, -26.4 + wind), tip);
                let lower = edge(tip, (3.6, -22.4 + wind), (0.4, -21.2));
                self.sharp(&upper.chain(lower).collect::<Vec<_>>(), rgb(0xFFC23D));
            });
        }
        // 몸통의 윗변은 가운데가 처져 있어서, 돛을 그 뒤까지 내려야 사이가 비지 않는다
        self.sharp(&[(0.0, -19.0), (-8.0, -4.0), (0.0, 0.0)], light);
        self.sharp(&[(0.0, -19.0), (8.0, -4.0), (0.0, 0.0)], self.shade);
        self.sharp(&[(-16.0, -6.4), (-10.0, 5.0), (10.0, 5.0), (16.0, -6.4), (0.0, -2.4)], self.body);
        self.sharp(&[(-16.0, -6.4), (-10.0, 5.0), (-3.0, 5.0)], light);
        self.sharp(&[(16.0, -6.4), (10.0, 5.0), (3.0, 5.0)], self.shade);
    }

    fn plane(&self, face: f32, light: crate::gfx::Color) {
        if face.abs() > 0.42 {
            let wide = face.signum() * (0.5 + 0.5 * face.abs());
            return self.g.moved((0.0, 0.0), 0.0, (wide, 1.0), || {
                self.sharp(&[(-13.0, 1.6), (11.0, -8.0), (4.4, 1.2)], light);
                self.sharp(&[(-13.0, 1.6), (4.4, 1.2), (1.0, 5.4)], self.shade);
                self.sharp(&[(-13.0, 1.6), (12.4, -3.4), (4.4, 1.2)], self.body);
            });
        }
        // 앞이나 뒤에서 본 모습
        for (side, c) in [(-1.0, light), (1.0, self.shade)] {
            self.sharp(&flip([(9.6, -4.0), (1.3, -1.6), (0.0, 0.8)], side), c);
        }
        self.sharp(&[(-1.5, -1.6), (1.5, -1.6), (0.0, 5.4)], self.body);
    }
}
