//! 고래. 물을 힘껏 뿜고 무지개를 띄운다.

use super::moves::*;
use super::{Eye, Part, Pen, Pose, BLUSH, WHITE};
use crate::gfx::{alpha, mix, rgb};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Form {
    /// 평소처럼 물을 조금 뿜는지
    spout: bool,
    /// 힘껏 뿜는 물줄기의 높이(0~1)
    jet: f32,
    /// 무지개를 그린 만큼과 흐려진 만큼(0~1)
    bow: f32,
    faded: f32,
    /// 꼬리와 지느러미를 흔든 만큼(도)
    tail: f32,
    fin: f32,
}

impl Form {
    /// 자는 동안에는 물을 뿜지 않는다
    pub fn resting(awake: bool) -> Self {
        Form { spout: awake, ..Default::default() }
    }
}

pub const ACT: Act = Act { plan: Plan { turn: 2_700.0, lap: 500.0, busy: BUSY }, pose, spray };
const BUSY: f32 = 3_000.0;

fn jet(t: f32, all: f32) -> f32 {
    let k = over(part(t, 460.0, 760.0)) * (1.0 - into(part(t, 2_820.0, BUSY)));
    k * (0.88 + 0.12 * beat(all, 4.4))
}

fn pose(Now { t, all, won }: Now) -> Pose {
    let of = |form| Pose::of(Part::Whale(form));
    if t < 460.0 {
        // 숨을 들이마시며 부푼다
        let k = out(part(t, 0.0, 460.0));
        let form = Form { tail: -14.0 * k, ..Default::default() };
        return Pose { y: 2.6 * k, wide: 1.0 + 0.06 * k, tall: 1.0 - 0.08 * k, ..of(form) };
    }
    if t < BUSY {
        let sway = beat(all, 2.2);
        let form = Form { jet: jet(t, all), tail: 13.0 * sway, fin: 12.0 * sway, ..Default::default() };
        let (wide, tall) = (1.0 - 0.025 * sway, 1.0 + 0.035 * sway);
        return Pose { y: 1.4 + 1.1 * sway, wide, tall, ripple: 0.8, ..of(form) };
    }
    let u = t - BUSY;
    if !won {
        return of(Form { spout: true, ..Default::default() });
    }
    let form = Form {
        spout: u >= GLAD,
        bow: ease(part(u, 120.0, 900.0)),
        faded: part(u, GLAD - 500.0, GLAD),
        tail: 10.0 * beat(u, 1.1) * (1.0 - part(u, GLAD - 500.0, GLAD)),
        ..Default::default()
    };
    let eye = if u < GLAD { Eye::Glad } else { Eye::Open };
    Pose { y: -4.0 * hop(part(u, 0.0, 420.0)), eye, ..of(form) }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    for _ in span.every((0.0, 460.0), 120.0) {
        s.bubble((-15.0, 1.0), 0.5);
    }
    for n in span.every((460.0, 2_850.0), 55.0) {
        let side = if n % 2 == 0 { -1.0 } else { 1.0 };
        s.shed((-4.4 + 5.0 * side, -14.0 - 15.0 * jet(now.t, now.all)), side);
    }
    if now.won && span.once(BUSY) {
        s.splash(5, 4.0);
    }
}

impl Pen<'_> {
    pub fn whale(&self, f: Form) {
        if f.bow > 0.01 && f.faded < 1.0 {
            self.rainbow(f.bow, 1.0 - f.faded);
        }
        let water = rgb(0x6DB8FF);
        if f.jet > 0.03 {
            let y = -12.6 - 15.0 * f.jet;
            self.stroke(&[(-4.4, -12.0), (-4.4, y)], 3.2, water);
            self.stroke(&[(-4.4, -12.0), (-4.4, y + 1.5)], 1.2, rgb(0xCBE5FF));
            for side in [-1.0, 1.0] {
                // 꼭대기에서 양옆으로 갈라져 떨어진다
                let wide = 6.6 * f.jet;
                let bend = |x: f32, dy: f32| (-4.4 + x * side, y + dy);
                self.flow(&[bend(0.0, 0.0), bend(wide * 0.42, -2.3), bend(wide + 1.2, 3.4)], 1.9, water);
            }
        } else if f.spout {
            self.flow(&[(-4.6, -13.0), (-5.0, -16.6), (-7.4, -18.6), (-10.0, -17.2)], 1.5, water);
            self.flow(&[(-4.2, -13.0), (-3.8, -16.6), (-1.4, -18.6), (1.2, -17.2)], 1.5, water);
        }
        self.turned((12.0, -7.0), f.tail, || {
            let tail =
                [(11.4, -8.4), (8.6, -13.6), (11.4, -14.4), (13.6, -12.4), (16.2, -15.0), (18.0, -13.0), (14.8, -8.0)];
            self.blob(&tail, self.body);
        });
        let body = [
            (-14.6, -2.6),
            (-13.4, -9.0),
            (-7.6, -12.6),
            (-0.6, -11.6),
            (5.4, -7.0),
            (10.2, -6.4),
            (12.8, -10.4),
            (15.0, -8.6),
            (13.4, -1.4),
            (6.0, 4.6),
            (-6.0, 5.6),
        ];
        self.blob(&body, self.body);
        let belly = [(-14.0, -1.8), (-6.0, -1.0), (4.0, -1.8), (7.0, 1.6), (-3.0, 5.4), (-11.6, 3.6)];
        self.blob(&belly, mix(self.body, WHITE, 0.72));
        self.turned((0.0, -2.0), f.fin, || {
            self.blob(&[(-1.6, -2.4), (3.4, -3.2), (5.4, 0.2), (1.6, 1.6)], self.shade);
        });
        self.eye_on_body((-8.6, -5.4), 1.35);
        self.g.dot((-5.8, -3.6), 1.5, BLUSH);
    }

    /// 왼쪽 물에서 솟아 등 뒤로 넘어가는 무지개를 `drawn` 만큼 그린다
    fn rainbow(&self, drawn: f32, clear: f32) {
        if self.rim.is_some() {
            return;
        }
        for (i, c) in [0xFF7A7A, 0xFFAE4A, 0xFFDF5E, 0x7BD389, 0x5EB2FF, 0xA98BFF].into_iter().enumerate() {
            let r = 19.4 - 1.3 * i as f32;
            const LEG: f32 = 13.0;
            let arch = std::f32::consts::PI * r;
            let end = drawn * (LEG * 2.0 + arch);
            let at = |s: f32| match s {
                s if s < LEG => (1.0 - r, 7.0 - s),
                s if s < LEG + arch => {
                    let (sin, cos) = ((s - LEG) / r).sin_cos();
                    (1.0 - r * cos, -6.0 - r * sin)
                }
                s => (1.0 + r, -6.0 + s - LEG - arch),
            };
            let line: Vec<_> = (0..=32).map(|k| at(end * k as f32 / 32.0)).collect();
            self.stroke(&line, 1.4, alpha(rgb(c), 0.95 * clear));
        }
    }
}
