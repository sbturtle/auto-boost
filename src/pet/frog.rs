//! 개구리. 눈만 빼꼼 내밀고 있다가 연잎을 쓰고 나온다.

use super::moves::*;
use super::{Eye, Part, Pen, Pose, BLUSH, SIDES, WHITE};
use crate::gfx::{mix, rgb};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Form {
    /// 눈동자가 옆으로 간 만큼
    gaze: f32,
    /// 입을 벌리고 웃는지
    grin: bool,
    /// 쓰고 있는 연잎. 떨어진 만큼(0~1)과 흔들리는 만큼(도)이다.
    hat: Option<(f32, f32)>,
}

pub const ACT: Act = Act { plan: Plan { turn: 2_500.0, lap: 500.0, busy: BUSY }, pose, spray };
const BUSY: f32 = 3_000.0;

/// 물속에서 눈만 내민 깊이
const DEEP: f32 = 9.4;

fn pose(Now { t, all, won }: Now) -> Pose {
    let of = |form| Pose::of(Part::Frog(form));
    if t < 170.0 {
        let k = out(t / 170.0);
        return Pose { tall: 1.0 - 0.16 * k, wide: 1.0 + 0.08 * k, ..of(Form::default()) };
    }
    if t < 700.0 {
        let k = part(t, 170.0, 700.0);
        let y = if k < 0.4 { -14.0 * out(k / 0.4) } else { -14.0 + (14.0 + DEEP) * into(part(k, 0.4, 1.0)).powf(0.75) };
        return Pose { y, tall: 1.0 + 0.1 * hop(k), ..of(Form::default()) };
    }
    if t < BUSY {
        let u = all - 700.0;
        let eye = if u % 1_100.0 > 960.0 { Eye::Shut } else { Eye::Open };
        let form = Form { gaze: 1.2 * (u * 0.0042).sin(), ..Default::default() };
        return Pose { y: DEEP + 0.5 * beat(all, 0.9), eye, ripple: 0.7, ..of(form) };
    }
    let u = t - BUSY;
    let y = DEEP * (1.0 - over(part(u, 0.0, 480.0)));
    if !won {
        return Pose { y, ..of(Form::default()) };
    }
    let (grin, sway) = (u < GLAD, beat(u, 0.9));
    let fall = into(part(u, GLAD, GLAD + 420.0)).powf(0.6);
    let tilt = 2.4 * sway * part(u, 300.0, 700.0) * (1.0 - part(u, GLAD - 400.0, GLAD));
    let form = Form { gaze: 0.0, grin, hat: (fall < 1.0).then_some((fall, 4.0 * sway)) };
    Pose { y, tilt, eye: if grin { Eye::Glad } else { Eye::Open }, ..of(form) }
}

fn spray(_: Now, span: Span, s: &mut Spray) {
    for (at, x) in [(562.0, 7.0), (BUSY, 9.0)] {
        for side in SIDES.into_iter().filter(|_| span.once(at)) {
            s.splash(6, x * side);
        }
    }
    for n in span.every((700.0, BUSY), 210.0) {
        s.bubble((if n % 2 == 0 { 2.0 } else { -1.8 }, 0.6), 0.5);
    }
}

impl Pen<'_> {
    pub fn frog(&self, f: Form) {
        for side in SIDES {
            self.oval((5.9 * side, -11.6), (4.3, 4.3), self.body);
            self.oval((6.0 * side, 8.4), (4.0, 1.8), self.shade);
        }
        self.oval((0.0, 0.0), (10.8, 9.0), self.body);
        self.oval((0.0, -4.2), (12.4, 8.8), self.body);
        self.oval((0.0, 1.6), (8.2, 6.2), mix(self.body, WHITE, 0.55));
        for side in SIDES {
            let open = self.eye == Eye::Open;
            self.g.dot((5.9 * side, -12.0), 2.9, if open || self.dark() { WHITE } else { self.body });
            self.eye((5.9 * side + f.gaze, -12.0), 1.6);
            self.g.dot((8.4 * side, -5.4), 1.7, BLUSH);
        }
        if f.grin {
            let mouth = [(-4.0, -6.8), (0.0, -6.3), (4.0, -6.8), (2.6, -3.8), (0.0, -3.0), (-2.6, -3.8)];
            self.blob(&mouth, rgb(0xB5483F));
        } else {
            self.mouth((0.0, -6.6), 4.2, 2.0, 1.1);
        }
        if let Some((fall, sway)) = f.hat {
            let shift = (22.0 * fall, 24.0 * fall * fall);
            self.about((0.0, -16.0), sway + 60.0 * fall, (1.0, 1.0), shift, || self.lily());
        }
    }

    /// 꽃이 핀 연잎
    fn lily(&self) {
        let leaf = rgb(0x3F9A54);
        self.oval((0.0, -16.4), (10.6, 2.7), leaf);
        self.oval((-0.6, -17.0), (9.4, 2.0), rgb(0x5DB668));
        for tip in [(6.4, -18.1), (-7.4, -17.9), (1.2, -15.3)] {
            self.stroke(&[(-0.6, -17.0), tip], 0.5, leaf);
        }
        for (x, y, turn, c) in
            [(1.9, -19.4, -38.0, 0xFF9EB5), (6.1, -19.4, 38.0, 0xFF9EB5), (4.0, -20.4, 0.0, 0xFFC2D1)]
        {
            self.g.moved((x, y), f32::to_radians(turn), (1.0, 1.0), || {
                self.oval((0.0, 0.0), (1.35, 2.3), rgb(c));
            });
        }
        self.g.dot((4.0, -18.5), 1.0, rgb(0xFFD23F));
    }
}
