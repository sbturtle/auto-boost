//! 비오리. 잠수해서 물고기를 물고 온다. 색을 바꾸면 머리 색이 바뀐다.

use super::moves::*;
use super::{Eye, Part, Pen, Pose, INK, WHITE};
use crate::gfx::{mix, rgb, Color};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Float,
    /// 물고기를 물고 있다
    Fish,
    /// 물구나무선 뒷모습. 발을 이만큼(도) 젓는다.
    Dive(f32),
    /// 물속에 들어가서 보이지 않는다
    Under,
}

pub const ACT: Act = Act { plan: Plan { turn: 2_700.0, lap: 500.0, busy: 3_700.0 }, pose, spray };

fn pose(Now { t, all, won }: Now) -> Pose {
    let of = |form| Pose::of(Part::Biori(form));
    let kick = beat(all, 2.7) * 15.0;
    if t < 260.0 {
        // 숨을 들이쉬고
        let k = out(part(t, 0.0, 260.0));
        return Pose { y: -3.0 * k, tilt: 9.0 * k, ..of(Form::Float) };
    }
    if t < 700.0 {
        let q = part(t, 260.0, 700.0);
        let k = into(q);
        return Pose { x: -4.0 * k, y: -3.0 + 24.0 * k, tilt: 9.0 - 88.0 * ease(q), ..of(Form::Float) };
    }
    if t < 2_800.0 {
        let up = over(part(t, 700.0, 1_020.0));
        return Pose { y: 15.0 * (1.0 - up), tilt: beat(all, 1.2) * 3.0, ripple: 1.0, ..of(Form::Dive(kick)) };
    }
    if t < 3_120.0 {
        return Pose { y: 19.0 * into(part(t, 2_800.0, 3_120.0)), ..of(Form::Dive(kick)) };
    }
    if t < 3_700.0 {
        return of(Form::Under);
    }
    let k = 1.0 - over(part(t, 3_700.0, 4_160.0));
    let (form, eye) = if won && t < 3_700.0 + GLAD { (Form::Fish, Eye::Glad) } else { (Form::Float, Eye::Open) };
    Pose { y: 25.0 * k, tilt: -14.0 * k, eye, ..of(form) }
}

fn spray(_: Now, span: Span, s: &mut Spray) {
    for (at, count, x) in [(533.0, 8, -3.0), (2_800.0, 4, 0.0), (3_760.0, 9, -2.0)] {
        if span.once(at) {
            s.splash(count, x);
        }
    }
    for _ in span.every((3_120.0, 3_700.0), 150.0) {
        s.bubble((-2.0, 1.0), 1.0);
    }
}

const BEAK: Color = rgb(0xF2594B);
const BACK: Color = rgb(0x52667F);
const TAIL: Color = rgb(0xA3B0C0);
const CHEST: Color = rgb(0xFFF7F2);

impl Pen<'_> {
    pub fn biori(&self, form: Form) {
        // 흰 배는 밝은 하늘에 묻히므로 늘 옅은 테를 두른다
        let edge = mix(CHEST, rgb(0x3D5C8F), 0.32);
        let feather = mix(BACK, WHITE, 0.4);
        match form {
            Form::Under => return,
            Form::Dive(kick) => return self.biori_tail(kick, edge, feather),
            Form::Float | Form::Fish => {}
        }
        self.blob(&[(9.0, -6.6), (13.4, -10.4), (15.0, -9.0), (14.2, -4.6), (10.0, -1.0)], TAIL);
        let chest = [
            (-11.0, -2.2),
            (-9.2, 3.6),
            (-1.0, 5.8),
            (6.2, 4.8),
            (11.0, 1.2),
            (12.4, -4.0),
            (9.6, -7.8),
            (4.8, -9.2),
            (-0.6, -9.0),
            (-5.0, -9.0),
            (-8.8, -7.4),
            (-10.8, -5.0),
        ];
        self.edged(&chest, CHEST, edge);
        let back = [(0.8, -8.6), (4.8, -9.9), (9.4, -8.7), (13.2, -6.0), (11.6, -3.1), (6.8, -2.4), (2.4, -4.2)];
        self.blob(&back, BACK);
        self.flow(&[(4.2, -4.7), (7.4, -4.5), (10.4, -5.4)], 0.75, feather);
        let beak = [
            (-11.4, -14.6),
            (-14.4, -12.9),
            (-17.4, -12.4),
            (-19.6, -12.1),
            (-20.5, -10.8),
            (-19.3, -9.9),
            (-16.0, -10.1),
            (-11.4, -9.7),
        ];
        self.blob(&beak, BEAK);
        // 뒤로 뻗친 머리깃까지 한 모양이다
        let head = [
            (-12.7, -13.8),
            (-11.5, -17.8),
            (-8.4, -20.8),
            (-4.0, -22.0),
            (0.6, -21.1),
            (4.3, -18.9),
            (6.9, -16.1),
            (7.7, -14.4),
            (6.4, -13.9),
            (4.0, -13.8),
            (5.3, -11.9),
            (6.7, -9.6),
            (5.9, -8.7),
            (3.0, -9.0),
            (-0.8, -7.0),
            (-5.4, -5.9),
            (-9.8, -7.2),
            (-12.2, -10.0),
        ];
        self.blob(&head, self.body);
        self.flow(&[(-17.8, -10.9), (-14.8, -10.9), (-12.4, -11.4), (-11.2, -12.5)], 0.5, mix(BEAK, INK, 0.38));
        self.flow(&[(-8.6, -18.9), (-6.0, -20.1), (-3.0, -20.0)], 1.0, mix(self.body, WHITE, 0.42));
        self.eye_on_body((-8.6, -13.6), 1.75);
        self.g.dot((-5.0, -10.3), 1.8, Color { a: 0.9, ..rgb(0xFFA698) });
        if form == Form::Fish {
            self.g.moved((-20.6, -8.9), 0.17, (1.0, 1.0), || {
                let fish = rgb(0xFFC23D);
                self.blob(&[(2.6, 0.0), (5.6, -2.4), (5.2, 0.0), (5.6, 2.4)], mix(fish, rgb(0x3A2410), 0.16));
                self.oval((0.0, 0.0), (3.7, 2.1), fish);
                self.g.dot((-1.9, -0.4), 0.5, INK);
            });
        }
    }

    /// 물구나무서서 꼬리와 발만 내놓은 모습. 등은 왼쪽, 배와 발은 오른쪽이다.
    fn biori_tail(&self, kick: f32, edge: Color, feather: Color) {
        for (x, y, turn) in [(3.2, -6.4, 14.0 + kick), (5.6, -3.4, 52.0 - kick)] {
            self.g.moved((x, y), f32::to_radians(turn), (1.0, 1.0), || {
                self.stroke(&[(0.0, 0.0), (0.0, -3.4)], 1.3, BEAK);
                self.blob(&[(0.0, -2.8), (-2.7, -6.6), (-1.2, -7.0), (0.0, -7.6), (1.2, -7.0), (2.7, -6.6)], BEAK);
            });
        }
        self.blob(&[(-3.8, -6.8), (-6.4, -12.2), (-4.4, -14.0), (-0.6, -12.4), (1.4, -8.2), (-1.0, -6.0)], TAIL);
        let chest =
            [(-7.8, 4.0), (-7.6, -2.0), (-5.0, -7.0), (-0.4, -9.4), (4.2, -7.4), (7.0, -2.4), (7.4, 4.0), (0.0, 6.0)];
        self.edged(&chest, CHEST, edge);
        let back = [(-8.0, 4.0), (-7.9, -2.2), (-5.4, -7.2), (-1.6, -9.2), (-2.0, -5.0), (-3.4, -0.4), (-3.8, 4.0)];
        self.blob(&back, BACK);
        self.flow(&[(-4.9, -5.6), (-5.9, -2.6), (-5.9, 0.2)], 0.75, feather);
    }
}
