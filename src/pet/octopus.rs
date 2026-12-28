//! 숨바꼭질하는 문어. 위젯에서는 눈만 내놓고 숨어 있다가, 마우스를 올리면 들켜서 나오고, 치우면 다른 자리에 숨는다.
//! 부스트하는 동안에는 먹물을 터뜨리고 옮겨 다니며 숨고, 다 마치면 짠 하고 나타난다.

use super::moves::*;
use super::{flip, open, Eye, Part, Pen, Pet, Pose, BLUSH, INK, SIDES, WHITE};
use crate::gfx::{alpha, mix, rgb, Color};

/// 숨은 자리
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    /// 물속. 물 위에 떠 있을 때도 여기다.
    Sea,
    /// 위젯 뒤에서 위쪽 가장자리로. 위젯 왼쪽 끝에서 잰 가로 자리다.
    Top(f32),
    /// 단추 뒤에서 이 방향(도)으로. 0 이면 위쪽이다.
    Button(f32),
}

/// 숨는 순서. 물속은 캐릭터가 뜨는 자리에서 왼쪽으로 조금 옮긴 곳이다.
const SPOTS: [(Spot, f32); 4] =
    [(Spot::Top(47.0), 0.0), (Spot::Button(-42.0), 0.0), (Spot::Sea, -16.0), (Spot::Top(108.0), 0.0)];
/// 물속에 다 숨은 깊이와 눈만 내놓은 깊이
const SUNK: f32 = 25.0;
const PEEP: f32 = 7.6;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Form {
    pub spot: Spot,
    /// 내다보는 만큼과, 가장자리를 붙잡은 다리가 나온 만큼(0~1)
    pub peek: f32,
    pub grip: f32,
    /// 눈동자가 옆으로 간 만큼
    gaze: f32,
    /// 들켜서 놀랐는지
    shock: bool,
    blush: f32,
    /// 다리를 든 만큼(도)
    legs: (f32, f32),
    /// 입을 내민 만큼
    pout: f32,
    /// 먹물이 퍼지는 정도(0~1)
    ink: f32,
    /// 먹물 속으로 사라졌는지
    gone: bool,
}

impl Form {
    /// 물 위에 나와 있는 모습
    pub fn floating() -> Self {
        Form {
            spot: Spot::Sea,
            peek: 1.0,
            grip: 0.0,
            gaze: 0.0,
            shock: false,
            blush: 0.7,
            legs: (0.0, 0.0),
            pout: 0.0,
            ink: 0.0,
            gone: false,
        }
    }
}

fn of(form: Form) -> Pose {
    Pose::of(Part::Octopus(form))
}

/// 몇 번째 자리에서 이만큼 내다보는 모습
fn peeking(at: usize, peek: f32, form: Form) -> Pose {
    let (spot, x) = SPOTS[at % SPOTS.len()];
    let y = if spot == Spot::Sea { blend(SUNK, PEEP, peek) } else { 0.0 };
    Pose { x, y, ..of(Form { spot, peek, blush: 0.0, ..form }) }
}

/// 뒤에 숨을 위젯이 없는 창에서는 물속에서만 자리를 옮긴다
pub fn dive(pose: Pose) -> Pose {
    let Part::Octopus(form) = pose.part else { return pose };
    let x = match form.spot {
        Spot::Sea => return pose,
        Spot::Top(x) => (x - 124.0) / 2.0,
        Spot::Button(_) => 9.0,
    };
    let y = blend(SUNK, PEEP, form.peek);
    Pose { x, y, part: Part::Octopus(Form { spot: Spot::Sea, ..form }), ..pose }
}

/// 숨은 채 눈만 내놓은 모습
pub fn hide(at: usize, awake: bool) -> Pose {
    let pose = peeking(at, 1.0, Form { grip: 1.0, gaze: 0.9, ..Form::floating() });
    Pose { eye: if awake { Eye::Open } else { Eye::Shut }, ..pose }
}

/// 들켜서 깜짝 놀라 숨었다가 물 위로 튀어나온다
pub const FOUND: f32 = 900.0;

pub fn found(at: usize, t: f32) -> Pose {
    if t < 430.0 {
        let peek = (1.0 + 0.1 * out(part(t, 0.0, 90.0))) * (1.0 - into(part(t, 310.0, 430.0)));
        let grip = 1.0 - part(t, 350.0, 430.0);
        return peeking(at, peek, Form { grip, shock: t < 330.0, ..Form::floating() });
    }
    let (k, arm) = (over(part(t, 450.0, 800.0)), 30.0 * hop(part(t, 480.0, FOUND)));
    let y = SUNK * (1.0 - k) - 2.0 * hop(part(t, 640.0, FOUND));
    Pose { y, ..of(Form { legs: (arm, arm), blush: 0.7 * part(t, 600.0, 800.0), ..Form::floating() }) }
}

/// 물 위에 있다가 쏙 들어가 그 자리에 숨는다
pub const LEAVE: f32 = 800.0;

pub fn leave(at: usize, t: f32) -> Pose {
    if t < 300.0 {
        let form = Form { blush: 0.7 * (1.0 - part(t, 0.0, 200.0)), ..Form::floating() };
        return Pose { y: SUNK * into(part(t, 0.0, 300.0)), ..of(form) };
    }
    let (grip, gaze) = (part(t, 400.0, 520.0), 0.9 * part(t, 700.0, LEAVE));
    peeking(at, over(part(t, 470.0, 760.0)), Form { grip, gaze, ..Form::floating() })
}

/// 들키거나 숨을 때 튀는 물
pub fn surprise(span: Span, found: bool, s: &mut Spray) {
    if found && span.once(480.0) {
        SIDES.into_iter().for_each(|side| s.splash(6, 9.0 * side));
    } else if !found && span.once(150.0) {
        s.splash(5, 0.0);
    }
}

// ---------------------------------------------------------------- 부스트하는 동안

pub const ACT: Act = Act { plan: Plan { turn: START + STAY * 2.0, lap: STAY, busy: BUSY }, pose, spray };
/// 먹물을 터뜨리는 시간과 한 자리에 숨어 있는 시간
const START: f32 = 700.0;
const STAY: f32 = 720.0;
const BUSY: f32 = START + STAY * 4.0;

/// 몇 번째 자리에 숨어 있고 거기서 얼마나 지났는지
fn stay(now: Now) -> (usize, f32) {
    (((now.all - START) / STAY).max(0.0) as usize, (now.t - START) % STAY)
}

fn pose(now: Now) -> Pose {
    let Now { t, won, .. } = now;
    if t < START {
        let form = Form {
            gone: t > 330.0,
            ink: part(t, 190.0, START),
            pout: 0.5 * hop(part(t, 90.0, 330.0)),
            gaze: if t < 100.0 { -0.9 } else { 0.9 },
            ..Form::floating()
        };
        return Pose { y: -1.6 * hop(part(t, 0.0, 200.0)), ..of(form) };
    }
    if t < BUSY {
        let (at, u) = stay(now);
        let peek = over(part(u, 50.0, 270.0)) * (1.0 - into(part(u, 560.0, 680.0)));
        let grip = part(u, 0.0, 110.0) * (1.0 - part(u, 620.0, 710.0));
        let gaze = -0.95 + 1.9 * ease(part(u, 330.0, 430.0));
        return peeking(at, peek, Form { grip, gaze, ..Form::floating() });
    }
    let u = t - BUSY;
    if !won {
        return Pose { y: SUNK * (1.0 - over(part(u, 0.0, 400.0))), ..of(Form::floating()) };
    }
    let up = over(part(u, 150.0, 430.0)) * (1.0 - ease(part(u, GLAD - 350.0, GLAD)));
    let sway = 6.0 * beat(u, 1.2) * (1.0 - part(u, GLAD - 700.0, GLAD - 350.0));
    let size = 0.8 + 0.2 * over(part(u, 130.0, 420.0));
    let form = Form {
        gone: u < 130.0,
        ink: part(u, 0.0, 620.0),
        legs: (21.0 * up + 1.3 * sway, 21.0 * up - 1.3 * sway),
        blush: 0.85,
        ..Form::floating()
    };
    let y = 6.0 * (1.0 - part(u, 130.0, 260.0)) - 6.0 * hop(part(u, 200.0, 620.0));
    let eye = if u < GLAD { Eye::Glad } else { Eye::Open };
    Pose { y, wide: size, tall: size, tilt: sway * 0.4, eye, ..of(form) }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    if (START..BUSY).contains(&now.t) {
        let ((at, u), step) = (stay(now), span.to - span.from);
        let (spot, x) = SPOTS[at % SPOTS.len()];
        if spot == Spot::Sea && (Span { from: u - step, to: u }).once(60.0) {
            s.splash(4, x);
        }
    }
    if now.won && span.once(BUSY + 60.0) {
        s.squirt(7, -12.0);
        SIDES.into_iter().for_each(|side| s.splash(4, 10.0 * side));
    }
}

// ---------------------------------------------------------------- 그리기

const CREAM: Color = rgb(0xFBD29F);

/// 다리의 굵기(몸 쪽, 끝)와 빨판의 자리
type Suckers<'a> = &'a [(f32, f32, f32)];

impl Pen<'_> {
    pub fn octopus(&self, f: Form) {
        if !f.gone {
            self.octopus_body(f);
        }
        if self.rim.is_none() && f.ink > 0.001 && f.ink < 1.0 {
            self.ink(f.ink);
        }
    }

    /// 몸 색에 어울리는 짙은 색
    fn deep(&self) -> Color {
        let own = Pet::Octopus.color().map(rgb) == Some(self.body);
        if own {
            rgb(0xDB4C2B)
        } else {
            self.shade
        }
    }

    fn octopus_body(&self, f: Form) {
        let (body, deep) = (self.body, self.deep());
        // 위젯이나 단추 뒤에 숨어 있으면 다리는 보이지 않는다
        let legs = f.spot == Spot::Sea;
        if legs {
            for (side, lift) in [(-1.0, f.legs.1), (1.0, -f.legs.0)] {
                self.turned((4.0 * side, -5.0), lift * 0.7, || {
                    let line = [(4.0, -5.0), (9.4, -5.4), (13.4, -6.4), (14.6, -9.2), (12.8, -10.6)];
                    self.limb(&flip(line, side), (3.8, 2.0), deep);
                    self.suckers(&[(15.5, -8.0, 0.65)], side);
                });
            }
            self.blob(&[(-6.4, -7.0), (-8.6, -2.0), (-9.0, 8.0), (9.0, 8.0), (8.6, -2.0), (6.4, -7.0)], deep);
            for (a, b, c, wide) in [(4.4, 6.6, 8.4, 4.0), (1.6, 2.3, 2.8, 3.9)] {
                for side in SIDES {
                    let top = if a > 2.0 { -6.0 } else { -5.0 };
                    let middle = if a > 2.0 { -2.4 } else { -1.0 };
                    self.limb(&flip([(a, top), (b, middle), (c, 7.2)], side), (wide, wide * 0.84), body);
                }
            }
        }
        let head = [
            (-6.8, -4.4),
            (-8.9, -7.6),
            (-10.2, -12.4),
            (-9.2, -17.2),
            (-5.4, -20.8),
            (0.4, -21.9),
            (6.0, -20.6),
            (9.6, -16.9),
            (10.4, -12.2),
            (8.9, -7.4),
            (6.8, -4.4),
            (0.0, -3.2),
        ];
        self.blob(&head, body);
        let gloss = mix(body, WHITE, 0.48);
        for (x, y, turn, size) in [(5.5, -17.9, 38.0, (1.95, 1.1)), (7.9, -15.0, 62.0, (0.9, 0.55))] {
            self.g.moved((x, y), f32::to_radians(turn), (1.0, 1.0), || self.oval((0.0, 0.0), size, gloss));
        }
        for (x, y, r) in [(-6.8, -12.0, 2.35), (2.4, -10.6, 2.6)] {
            let line = if self.dark() { mix(body, WHITE, 0.8) } else { INK };
            match self.eye {
                Eye::Glad => self.sag((x, y + 0.9), r * 0.8, -1.9, 1.1, line),
                Eye::Shut => self.sag((x, y), r * 0.8, 1.0, 1.05, line),
                Eye::Open | Eye::Tight => {
                    self.oval((x, y), (r, r), WHITE);
                    self.g.dot((x + 0.45 + f.gaze, y), if f.shock { 0.53 } else { 0.85 }, INK);
                }
            }
        }
        let blush = if self.dark() { BLUSH } else { rgb(0xFFB7A2) };
        self.g.dot((-7.6, -8.4), 1.35, alpha(blush, f.blush));
        self.g.dot((6.7, -8.7), 1.4, alpha(blush, f.blush));
        let big = 1.0 + f.pout;
        self.g.dot((-2.9, -8.0), 2.05 * big, deep);
        self.g.dot((-2.9 - 0.25 * big, -8.0 - 0.1 * big), 1.75 * big, mix(body, WHITE, 0.2));
        self.g.dot((-2.9 - 0.35 * big, -8.0), 0.9 * big, rgb(0x6E1F18));
        if legs {
            for (side, lift) in [(-1.0, f.legs.0), (1.0, -f.legs.1)] {
                self.turned((4.6 * side, -5.0), lift, || {
                    let line = [(4.6, -5.2), (9.4, -2.8), (14.4, -0.6), (18.0, -2.2), (17.9, -5.4), (15.9, -6.0)];
                    self.limb(&flip(line, side), (4.0, 2.3), body);
                    self.suckers(&[(17.0, -0.2, 0.8), (19.0, -2.0, 0.85), (19.2, -4.3, 0.75)], side);
                });
            }
        }
        if f.shock {
            let alarm = rgb(0xFFB020);
            self.stroke(&[(15.0, -19.0), (14.4, -14.8)], 1.9, alarm);
            self.g.dot((14.0, -11.9), 1.05, alarm);
        }
    }

    fn suckers(&self, at: Suckers, side: f32) {
        at.iter().for_each(|&(x, y, r)| self.g.dot((x * side, y), r, CREAM));
    }

    /// 점들을 지나며 끝으로 갈수록 가늘어지는 다리
    fn limb(&self, points: &[(f32, f32)], (thick, thin): (f32, f32), c: Color) {
        let line = open(points);
        let last = line.len() - 1;
        let edge = |side: f32| {
            let line = &line;
            (0..=last).map(move |i| {
                let ((x0, y0), (x1, y1)) = (line[i.saturating_sub(1)], line[(i + 1).min(last)]);
                let (dx, dy) = (x1 - x0, y1 - y0);
                let half = blend(thick, thin, i as f32 / last as f32) / 2.0 * side / dx.hypot(dy).max(0.001);
                (line[i].0 - dy * half, line[i].1 + dx * half)
            })
        };
        let mut far: Vec<_> = edge(-1.0).collect();
        far.reverse();
        self.sharp(&edge(1.0).chain(far).collect::<Vec<_>>(), c);
        self.oval(line[last], (thin / 2.0, thin / 2.0), c);
    }

    /// 가장자리를 붙잡은 다리 끝 하나. 가장자리가 y = 0 이다.
    pub fn grip(&self) {
        self.g.dot((-0.2, -1.0), 1.75, self.body);
        self.limb(&[(-0.2, -1.0), (0.5, -0.2), (0.7, 1.8), (-0.2, 3.7)], (3.5, 3.0), self.body);
        self.suckers(&[(1.2, 0.9, 0.72), (0.7, 3.2, 0.62)], 1.0);
    }

    /// 퐁 터졌다가 흩어지는 먹물
    fn ink(&self, t: f32) {
        let puffs = [
            (0.0, -9.0, 9.6),
            (-9.4, -6.0, 7.0),
            (9.6, -6.6, 7.2),
            (-6.4, -15.4, 6.8),
            (7.0, -15.8, 6.6),
            (0.0, -20.6, 5.8),
            (-14.4, -10.6, 4.8),
            (14.6, -11.6, 4.6),
            (0.0, -1.0, 8.0),
        ];
        for (i, (x, y, r)) in puffs.into_iter().enumerate() {
            let late = i as f32 * 0.012;
            let grow = over(part(t, late, 0.2 + late));
            let fade = part(t, 0.4 + (i % 3) as f32 * 0.05, 1.0);
            let far = 0.45 + 0.55 * grow + 0.3 * fade;
            let c = [0x7A68C2, 0x8C7BD2, 0x6A58B2][i % 3];
            let r = (r * grow * (1.0 - 0.5 * fade)).max(0.0);
            self.g.dot((x * far, y * far - 5.0 * fade), r, alpha(rgb(c), 1.0 - fade));
        }
    }
}
