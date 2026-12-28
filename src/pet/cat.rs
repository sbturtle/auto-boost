//! 고양이. 물에 젖은 몸을 부르르 털고 뽀송뽀송해진다.

use super::moves::*;
use super::{flip, Eye, Part, Pen, Pose, BLUSH, SIDES, WHITE};
use crate::gfx::{alpha, mix, rgb};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Form {
    /// 몸을 터는 만큼(-1~1)과, 한 박자 늦게 따라오는 꼬리와 귀
    shake: f32,
    lag: f32,
    /// 귀를 눕힌 만큼(0~1)
    flat: f32,
    /// 털이 부푼 만큼(0~1)
    fluff: f32,
    /// 고개와 꼬리를 까딱인 만큼(도)
    nod: f32,
    wag: f32,
    /// 뽀송뽀송해진 뒤로 흐른 시간. 그동안 둘레가 반짝인다.
    shine: f32,
}

pub const ACT: Act = Act { plan: Plan { turn: DIP + LAP, lap: LAP, busy: BUSY }, pose, spray };
const BUSY: f32 = DIP + LAP * 2.0;
/// 물에 잠겼다 나오는 때
const DIP: f32 = 380.0;
/// 부르르 털고 잠깐 숨을 고르는 시간
const LAP: f32 = 1_310.0;

/// 지금 얼마나 세게 터는지(0~1)
fn force(t: f32) -> f32 {
    let u = (t - DIP) / LAP % 1.0;
    part(u, 0.0, 0.12) * (1.0 - ease(part(u, 0.5, 0.8)))
}

fn pose(Now { t, all, won }: Now) -> Pose {
    let of = |form| Pose::of(Part::Cat(form));
    if t < DIP {
        let k = out(part(t, 0.0, DIP));
        let eye = if t > 110.0 { Eye::Tight } else { Eye::Open };
        return Pose { y: 4.6 * k, eye, ..of(Form { flat: k, ..Default::default() }) };
    }
    if t < BUSY {
        let (hard, wet) = (force(t), 1.0 - out(part(all - DIP, 0.0, 240.0)));
        let swing = (t - DIP) / 1_000.0 * std::f32::consts::TAU * 5.2;
        let form = Form {
            shake: hard * swing.sin(),
            lag: hard * (swing - 1.0).sin(),
            flat: wet + 0.35 * hard * (1.0 - wet),
            ..Default::default()
        };
        let eye = if hard > 0.12 || all - DIP < 60.0 { Eye::Tight } else { Eye::Open };
        return Pose { y: 4.6 * wet - 0.7 * hard, eye, ripple: 0.35 + 0.55 * hard, ..of(form) };
    }
    if !won {
        return of(Form::default());
    }
    let u = t - BUSY;
    let calm = 1.0 - part(u, GLAD - 400.0, GLAD);
    let form = Form {
        fluff: over(part(u, 40.0, 440.0)) * (1.0 - ease(part(u, GLAD, GLAD + 340.0))),
        nod: 3.5 * beat(u, 0.7) * part(u, 400.0, 800.0) * calm,
        wag: 6.0 * beat(u, 0.9) * calm,
        shine: u,
        ..Default::default()
    };
    let eye = if u < GLAD { Eye::Glad } else { Eye::Open };
    Pose { y: -3.0 * hop(part(u, 0.0, 400.0)), eye, ..of(form) }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    for side in SIDES {
        if span.once(90.0) {
            s.splash(6, 10.0 * side);
        }
        if now.won && span.once(BUSY) {
            s.splash(4, 11.0 * side);
        }
    }
    if force(now.t) > 0.45 {
        for n in span.every((DIP, BUSY), 48.0) {
            let side = if n % 2 == 0 { -1.0 } else { 1.0 };
            s.shed((9.5 * side, -13.0 + (n % 3) as f32 * 2.4), 2.6 * side);
        }
    }
}

impl Pen<'_> {
    pub fn cat(&self, f: Form) {
        // 꼬리와 몸은 튜브 뒤에 있다
        self.turned((8.0, -1.0), 20.0 * f.lag + f.wag, || self.cat_tail(f.fluff));
        self.turned((0.0, 1.0), -4.5 * f.shake, || self.oval((0.0, -2.0), (7.4, 6.4), self.body));
        self.turned((0.0, -4.0), 17.0 * f.shake + f.nod, || self.cat_head(f));
        // 물에 뜨게 해 주는 튜브
        self.turned((0.0, 1.0), -4.5 * f.shake, || {
            self.oval((0.0, 0.6), (13.6, 5.2), rgb(0xFF6F7D));
            for (x, y, wide) in [(-9.6, 0.8, 1.3), (0.0, 1.8, 1.6), (9.6, 0.8, 1.3)] {
                self.oval((x, y), (wide, 3.6), alpha(WHITE, 0.92));
            }
        });
        if f.shine > 0.0 && self.rim.is_none() {
            let k = part(f.shine, 200.0, 500.0) * (1.0 - part(f.shine, GLAD - 400.0, GLAD));
            for (x, y, r, late) in [(-17.4, -17.6, 2.6, 0.0), (22.6, -22.0, 2.3, 0.9), (-21.0, -9.6, 1.7, -1.2)] {
                let r = r * k * (f.shine / 300.0 - late).sin();
                if r > 0.05 {
                    self.star((x, y), r);
                }
            }
        }
    }

    fn star(&self, (x, y): (f32, f32), r: f32) {
        let n = r * 0.28;
        let points = [(0.0, -r), (n, -n), (r, 0.0), (n, n), (0.0, r), (-n, n), (-r, 0.0), (-n, -n)];
        self.sharp(&points.map(|(a, b)| (x + a, y + b)), rgb(0xFFC93C));
    }

    fn cat_tail(&self, fluff: f32) {
        if fluff < 0.3 {
            return self.flow(&[(8.0, -1.0), (12.6, -4.6), (13.4, -9.4), (15.8, -11.8)], 3.0, self.shade);
        }
        let size = 0.55 + 0.45 * fluff;
        self.about((9.0, -1.0), 0.0, (size, size), (0.0, 0.0), || {
            let tail = [
                (8.4, -3.0),
                (12.0, -5.6),
                (14.4, -9.6),
                (15.6, -13.4),
                (17.4, -19.8),
                (21.4, -13.6),
                (20.4, -6.6),
                (15.4, -1.4),
                (9.6, 0.0),
            ];
            self.blob(&tail, self.shade);
            for stripe in [[(14.6, -9.3), (17.2, -7.6), (20.2, -7.5)], [(15.7, -13.3), (18.2, -11.9), (21.0, -12.4)]] {
                self.flow(&stripe, 1.25, mix(self.body, WHITE, 0.1));
            }
        });
    }

    fn cat_head(&self, f: Form) {
        if f.fluff > 0.01 {
            let size = 0.7 + 0.3 * f.fluff;
            self.about((0.0, -10.0), 0.0, (size, size), (0.0, 0.0), || self.cat_fluff());
        }
        for side in SIDES {
            let (down, up) = (f.flat, f.fluff);
            let turn = -15.0 * f.lag + 24.0 * side * down;
            self.about((5.7 * side, -13.0), turn, (1.0, 1.0), (0.9 * side * up, 2.2 * down - 1.9 * up), || {
                self.sharp(&flip([(9.0, -10.4), (8.8, -19.0), (2.4, -15.6)], side), self.body);
                self.sharp(&flip([(7.7, -12.8), (7.6, -16.9), (4.6, -15.2)], side), rgb(0xFFB3B0));
            });
        }
        self.oval((0.0, -10.0), (9.6, 7.4), self.body);
        let at = |x: f32, y: f32, push: f32| (x + push * f.shake, y);
        for (x, long) in [(-2.4, 2.4), (0.0, 3.2), (2.4, 2.4)] {
            self.stroke(&[at(x, -16.8, 1.2), at(x, -16.8 + long, 1.2)], 1.2, self.shade);
        }
        self.g.moved((1.5 * f.shake, 0.0), 0.0, (1.0, 1.0), || {
            for side in SIDES {
                self.eye_on_body((3.9 * side, -10.4), 1.4);
                self.mouth((1.15 * side, -7.4), 1.15, 0.9, 0.75);
            }
            self.blob(&[(-1.0, -8.6), (1.0, -8.6), (0.0, -7.4)], rgb(0xE8736F));
        });
        for side in SIDES {
            self.g.dot(at(6.6 * side, -8.0, 0.5), 1.5, BLUSH);
        }
    }

    /// 부풀어 오른 볼과 이마의 털
    fn cat_fluff(&self) {
        let cheek = [
            (4.0, -15.0),
            (9.4, -14.4),
            (13.4, -13.6),
            (12.0, -11.0),
            (15.0, -9.0),
            (12.4, -7.0),
            (13.6, -3.8),
            (9.0, -3.0),
            (4.0, -3.0),
        ];
        for side in SIDES {
            self.blob(&flip(cheek, side), self.body);
        }
        let top = [(-3.6, -15.4), (-2.6, -18.4), (-0.9, -17.6), (0.4, -20.0), (1.6, -17.7), (3.2, -18.2), (3.6, -15.4)];
        self.blob(&top, self.body);
        self.oval((0.0, -13.0), (10.0, 5.2), self.body);
    }
}
