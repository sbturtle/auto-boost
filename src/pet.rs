//! 물에 떠서 사용률을 지켜보는 캐릭터. 기본 캐릭터는 코드로 그려서 어떤 배율에서도 또렷하다.
//! 캐릭터마다 파일이 하나씩 있고, 부스트하는 동안의 동작도 거기에 있다. 언제 움직일지는 `actor.rs` 가 정한다.

mod actor;
mod biori;
mod boat;
mod cat;
mod duck;
mod frog;
mod moves;
mod octopus;
mod own;
mod penguin;
mod whale;

use crate::gfx::{mix, rgb, Color, Gfx, Path};
use crate::picture::Picture;
use moves::Act;

pub use actor::Actor;
pub use octopus::Spot;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pet {
    Biori,
    Duck,
    Penguin,
    Frog,
    Cat,
    Whale,
    Boat,
    Octopus,
    /// 사용자가 고른 그림
    Own,
    None,
}

impl Pet {
    pub const ALL: [Pet; 10] = [
        Pet::Biori,
        Pet::Duck,
        Pet::Penguin,
        Pet::Frog,
        Pet::Cat,
        Pet::Whale,
        Pet::Octopus,
        Pet::Boat,
        Pet::Own,
        Pet::None,
    ];

    /// 설정 파일에 적는 이름
    pub fn key(self) -> &'static str {
        match self {
            Pet::Biori => "biori",
            Pet::Duck => "duck",
            Pet::Penguin => "penguin",
            Pet::Frog => "frog",
            Pet::Cat => "cat",
            Pet::Whale => "whale",
            Pet::Boat => "boat",
            Pet::Octopus => "octopus",
            Pet::Own => "own",
            Pet::None => "none",
        }
    }

    pub fn name(self, lang: crate::i18n::Lang) -> &'static str {
        match self {
            Pet::Biori => lang.app_name(),
            Pet::Duck => lang.duck(),
            Pet::Penguin => lang.penguin(),
            Pet::Frog => lang.frog(),
            Pet::Cat => lang.cat(),
            Pet::Whale => lang.whale(),
            Pet::Boat => lang.boat(),
            Pet::Octopus => lang.octopus(),
            Pet::Own => lang.own(),
            Pet::None => lang.none(),
        }
    }

    /// 원래 몸 색. 색을 바꿀 수 없으면 없다. 비오리는 머리 색이다.
    pub fn color(self) -> Option<u32> {
        match self {
            Pet::Biori => Some(0x2A9676),
            Pet::Duck => Some(0xFFD23F),
            Pet::Penguin => Some(0x586D98),
            Pet::Frog => Some(0x7CCB62),
            Pet::Cat => Some(0xF8B25C),
            Pet::Whale => Some(0x6C86F2),
            Pet::Boat => Some(0xFF7F6E),
            Pet::Octopus => Some(0xF9653F),
            Pet::Own | Pet::None => None,
        }
    }

    /// 부스트하는 동안의 동작
    fn act(self) -> Option<&'static Act> {
        match self {
            Pet::Biori => Some(&biori::ACT),
            Pet::Duck => Some(&duck::ACT),
            Pet::Penguin => Some(&penguin::ACT),
            Pet::Frog => Some(&frog::ACT),
            Pet::Cat => Some(&cat::ACT),
            Pet::Whale => Some(&whale::ACT),
            Pet::Boat => Some(&boat::ACT),
            Pet::Octopus => Some(&octopus::ACT),
            Pet::Own => Some(&own::ACT),
            Pet::None => None,
        }
    }
}

const INK: Color = rgb(0x33261D);
const WHITE: Color = rgb(0xFFFFFF);
const ORANGE: Color = rgb(0xFF8A3D);
const BLUSH: Color = Color { a: 0.5, ..rgb(0xFF7A59) };

/// 캐릭터와 고른 색, 사용자가 고른 그림
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub pet: Pet,
    pub tint: Option<u32>,
    pub own: Option<&'a Picture>,
}

// ---------------------------------------------------------------- 자세

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Eye {
    Open,
    /// 자느라 감은 눈
    Shut,
    /// 웃는 눈
    Glad,
    /// 질끈 감은 눈
    Tight,
}

/// 캐릭터마다 다른 부위의 모습
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Biori(biori::Form),
    Duck(duck::Form),
    Penguin(penguin::Form),
    Frog(frog::Form),
    Cat(cat::Form),
    Whale(whale::Form),
    Boat(boat::Form),
    Octopus(octopus::Form),
    /// 그림이거나 아무것도 없다
    Plain,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    /// 물에 닿는 자리에서 벗어난 만큼. 위로 뛰면 `y` 가 음수다.
    pub x: f32,
    pub y: f32,
    /// 기운 만큼(도). 물결에 기우는 것은 따로 더한다.
    tilt: f32,
    /// 늘어난 만큼
    wide: f32,
    tall: f32,
    /// 물에 이는 동그란 물결의 세기(0~1)
    pub ripple: f32,
    eye: Eye,
    part: Part,
}

impl Pose {
    fn of(part: Part) -> Self {
        Pose { x: 0.0, y: 0.0, tilt: 0.0, wide: 1.0, tall: 1.0, ripple: 0.0, eye: Eye::Open, part }
    }

    /// 가만히 떠 있는 모습. 깨어 있지 않으면 눈을 감는다.
    pub fn rest(pet: Pet, awake: bool) -> Self {
        let part = match pet {
            Pet::Biori => Part::Biori(biori::Form::Float),
            Pet::Duck => Part::Duck(Default::default()),
            Pet::Penguin => Part::Penguin(Default::default()),
            Pet::Frog => Part::Frog(Default::default()),
            Pet::Cat => Part::Cat(Default::default()),
            Pet::Whale => Part::Whale(whale::Form::resting(awake)),
            Pet::Boat => Part::Boat(Default::default()),
            Pet::Octopus => Part::Octopus(octopus::Form::floating()),
            Pet::Own | Pet::None => Part::Plain,
        };
        Pose { eye: if awake { Eye::Open } else { Eye::Shut }, ..Self::of(part) }
    }

    /// 숨어 있는 문어면 어디에 얼마나 내다보고 있는지
    pub fn hiding(&self) -> Option<(Spot, f32, f32)> {
        match self.part {
            Part::Octopus(o) if o.spot != Spot::Sea => Some((o.spot, o.peek, o.grip)),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- 그리기

/// `at` 은 물에 닿는 자리, `lean` 은 물결에 기운 만큼(라디안)이다. 가로 크기가 음수면 오른쪽을 본다.
pub fn draw(g: &Gfx, look: Look, at: (f32, f32), lean: f32, (w, h): (f32, f32), pose: &Pose) {
    if pose.hiding().is_some() {
        return; // 물 위에는 없다
    }
    // 뛰어오르면 물결에 기울지 않는다
    let lean = lean * (1.0 - moves::part(-pose.y, 0.0, 7.0));
    show(g, look, (at.0 + pose.x * w, at.1 + pose.y * h), lean + pose.tilt.to_radians(), (w, h), pose);
}

/// 「내 그림」이 다 들어가야 하는 자리
const OWN_ROOM: (f32, f32) = (34.0, 27.0);

/// 「내 그림」의 아래쪽이 물에 잠기는 깊이. 가로로 긴 그림은 높이가 낮아서, 똑같이 담그면 물에 가려 보이지 않는다.
fn sink(own: &Picture) -> f32 {
    let tall = OWN_ROOM.1.min(OWN_ROOM.0 * own.h as f32 / own.w as f32);
    6.5 * tall / OWN_ROOM.1 - 1.5
}

/// 가만히 있는 모습을 그린다. 화면에서 말을 거는 캐릭터에 쓴다.
pub fn draw_still(g: &Gfx, look: Look, at: (f32, f32), size: (f32, f32), awake: bool) {
    draw(g, look, at, 0.0, size, &Pose::rest(look.pet, awake));
}

/// 위젯 뒤나 단추 뒤에 숨어서 내다보는 문어. `at` 은 몸이 물에 닿을 자리다.
pub fn draw_hidden(g: &Gfx, look: Look, at: (f32, f32), turn: f32, pose: &Pose) {
    show(g, look, at, turn, (1.0, 1.0), pose);
}

/// 숨은 자리의 가장자리를 붙잡은 다리 끝
pub fn draw_grip(g: &Gfx, look: Look, at: (f32, f32), turn: f32, left: bool, grip: f32) {
    let body = rgb(look.tint.or(look.pet.color()).unwrap_or(0));
    let size = (if left { -1.0 } else { 1.0 }, grip);
    g.moved(at, turn, size, || Pen::new(g, body, None, Eye::Open).grip());
}

fn show(g: &Gfx, look: Look, at: (f32, f32), turn: f32, (w, h): (f32, f32), pose: &Pose) {
    // 사용자의 그림에는 글자가 있을 수 있어서 뒤집지 않는다
    let w = if look.pet == Pet::Own { w.abs() } else { w };
    g.moved(at, turn, (w * pose.wide, h * pose.tall), || {
        let body = rgb(look.tint.or(look.pet.color()).unwrap_or(0));
        // 아주 밝거나 어두운 색은 배경에 묻히므로 둘레를 먼저 그린다
        let rim = match light(body) {
            l if l > 0.86 => Some(mix(body, rgb(0x3D5C8F), 0.42)),
            l if l < 0.3 => Some(mix(body, WHITE, 0.42)),
            _ => None,
        };
        for rim in rim.map(Some).into_iter().chain([None]) {
            let p = Pen::new(g, body, rim, pose.eye);
            match pose.part {
                Part::Biori(f) => p.biori(f),
                Part::Duck(f) => p.duck(f),
                Part::Penguin(f) => p.penguin(f),
                Part::Frog(f) => p.frog(f),
                Part::Cat(f) => p.cat(f),
                Part::Whale(f) => p.whale(f),
                Part::Boat(f) => p.boat(f),
                Part::Octopus(f) => p.octopus(f),
                Part::Plain => {}
            }
        }
        if let (Pet::Own, Some(own)) = (look.pet, look.own) {
            g.picture(own, (0.0, sink(own)), OWN_ROOM);
        }
    });
}

/// 눈에 보이는 밝기(0~1)
fn light(c: Color) -> f32 {
    c.r * 0.3 + c.g * 0.59 + c.b * 0.11
}

/// 물에 닿는 자리를 (0, 0) 으로 두고 그린다. 위쪽이 음수다.
struct Pen<'a> {
    g: &'a Gfx,
    body: Color,
    /// 날개나 무늬처럼 몸보다 짙은 곳
    shade: Color,
    /// 있으면 모양마다 이 색으로 조금 크게 그린다. 그 위에 한 번 더 그리면 둘레만 남는다.
    rim: Option<Color>,
    eye: Eye,
}

const RIM: f32 = 0.7;

impl<'a> Pen<'a> {
    fn new(g: &'a Gfx, body: Color, rim: Option<Color>, eye: Eye) -> Self {
        Pen { g, body, shade: mix(body, rgb(0x3A2410), 0.16), rim, eye }
    }

    fn fill(&self, path: windows::core::Result<Path>, c: Color) {
        if let Ok(p) = path {
            match self.rim {
                Some(rim) => self.g.trace(&p, RIM * 2.0, rim),
                None => self.g.fill_path(&p, c),
            }
        }
    }

    /// 점들을 지나는 둥근 모양
    fn blob(&self, points: &[(f32, f32)], c: Color) {
        self.fill(self.g.path(&curve(points), true), c);
    }

    /// 흰 몸처럼 늘 옅은 테가 있어야 보이는 모양
    fn edged(&self, points: &[(f32, f32)], c: Color, edge: Color) {
        if let (None, Ok(p)) = (self.rim, self.g.path(&curve(points), true)) {
            self.g.trace(&p, 0.9, edge);
        }
        self.blob(points, c);
    }

    fn sharp(&self, points: &[(f32, f32)], c: Color) {
        self.fill(self.g.path(points, true), c);
    }

    fn oval(&self, (x, y): (f32, f32), (w, h): (f32, f32), c: Color) {
        match self.rim {
            Some(rim) => self.g.oval((x, y), (w + RIM, h + RIM), rim),
            None => self.g.oval((x, y), (w, h), c),
        }
    }

    fn stroke(&self, points: &[(f32, f32)], width: f32, c: Color) {
        if let Ok(p) = self.g.path(points, false) {
            match self.rim {
                Some(rim) => self.g.trace(&p, width + RIM * 2.0, rim),
                None => self.g.trace(&p, width, c),
            }
        }
    }

    /// 가운데가 `dip` 만큼 처진 선
    fn sag(&self, (x, y): (f32, f32), half: f32, dip: f32, width: f32, c: Color) {
        let points: Vec<_> =
            (-4..=4).map(|i| i as f32 / 4.0).map(|t| (x + half * t, y + dip * (1.0 - t * t))).collect();
        self.stroke(&points, width, c);
    }

    fn eye(&self, (x, y): (f32, f32), r: f32) {
        match self.eye {
            Eye::Open => {
                self.g.dot((x, y), r, INK);
                self.g.dot((x - r * 0.32, y - r * 0.32), r * 0.36, WHITE);
            }
            Eye::Shut => self.sag((x - r * 0.1, y + r * 0.1), r * 1.2, r * 0.55, r * 0.72, INK),
            Eye::Glad => self.sag((x, y + r * 0.55), r * 1.2, -r * 1.15, r * 0.7, INK),
            Eye::Tight => {
                // 바깥에서 가운데로 모이는 모양
                let side = if x < 0.0 { -1.0 } else { 1.0 };
                self.stroke(
                    &[(x + r * side, y - r), (x - r * 0.8 * side, y + r * 0.07), (x + r * side, y + r * 1.07)],
                    r * 0.72,
                    INK,
                );
            }
        }
    }

    /// 몸이 어두워서 검은 선이 보이지 않는지
    fn dark(&self) -> bool {
        light(self.body) < 0.42
    }

    /// 몸 위에 바로 그리는 입. 몸이 어두우면 밝게 그린다.
    fn mouth(&self, at: (f32, f32), half: f32, dip: f32, width: f32) {
        self.sag(at, half, dip, width, if self.dark() { mix(self.body, WHITE, 0.8) } else { INK });
    }

    /// 몸 위에 바로 그리는 눈. 몸이 어두운 색이면 흰자를 깔아서 보이게 한다.
    fn eye_on_body(&self, at: (f32, f32), r: f32) {
        if self.dark() {
            self.g.dot(at, r * 1.75, WHITE);
        }
        self.eye(at, r);
    }

    /// `hub` 를 가운데로 돌리고(도) 늘린 뒤 `shift` 만큼 옮긴 자리에서 그린다
    fn about(&self, hub: (f32, f32), turn: f32, size: (f32, f32), shift: (f32, f32), draw: impl FnOnce()) {
        let (turn, (x, y)) = (turn.to_radians(), (hub.0 * size.0, hub.1 * size.1));
        let (sin, cos) = turn.sin_cos();
        let at = (hub.0 - (x * cos - y * sin) + shift.0, hub.1 - (x * sin + y * cos) + shift.1);
        self.g.moved(at, turn, size, draw);
    }

    /// 점들을 지나는 부드러운 선
    fn flow(&self, points: &[(f32, f32)], width: f32, c: Color) {
        self.stroke(&open(points), width, c);
    }

    fn turned(&self, hub: (f32, f32), turn: f32, draw: impl FnOnce()) {
        self.about(hub, turn, (1.0, 1.0), (0.0, 0.0), draw);
    }
}

/// 왼쪽(-1)과 오른쪽(1)
const SIDES: [f32; 2] = [-1.0, 1.0];

/// 가로를 뒤집은 점들
fn flip<const N: usize>(points: [(f32, f32); N], side: f32) -> [(f32, f32); N] {
    points.map(|(x, y)| (x * side, y))
}

fn mid(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

fn between([a, b, c, d]: [(f32, f32); 4]) -> impl Iterator<Item = (f32, f32)> {
    (0..8).map(|k| k as f32 / 8.0).map(move |t| (mid(a.0, b.0, c.0, d.0, t), mid(a.1, b.1, c.1, d.1, t)))
}

/// 점들을 지나는 매끄러운 닫힌 곡선
fn curve(p: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let n = p.len();
    (0..n).flat_map(|i| between([n - 1, 0, 1, 2].map(|k| p[(i + k) % n]))).collect()
}

/// 점들을 지나는 매끄러운 선
fn open(p: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let last = p.len() - 1;
    let at = |i: usize| p[i.saturating_sub(1).min(last)];
    (0..last).flat_map(|i| between([at(i), at(i + 1), at(i + 2), at(i + 3)])).chain([p[last]]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::rect;
    use moves::{BACK, GLAD};

    /// `busy` 뒤에 부스트가 끝나는 동작을 10ms 마다 보고, 멈출 때까지 걸린 시간을 돌려준다
    fn film(pet: Pet, busy: f32, won: bool, mut see: impl FnMut(f32, &Actor)) -> f32 {
        let mut a = Actor::new(false);
        a.wear(pet);
        a.begin();
        let mut t = 0.0;
        loop {
            see(t, &a);
            if t >= busy {
                a.end(won);
            }
            t += 10.0;
            if !a.step(0.01) {
                return t;
            }
            assert!(t < 60_000.0, "{pet:?} 가 멈추지 않는다");
        }
    }

    fn actors() -> impl Iterator<Item = (Pet, &'static Act)> {
        Pet::ALL.into_iter().filter_map(|p| Some((p, p.act()?)))
    }

    #[test]
    fn 부스트가_끝나야_기뻐하고_다시_가만히_있는다() {
        for (pet, act) in actors() {
            for busy in [100.0, 2_600.0, 9_000.0] {
                let mut glad = f32::MAX;
                let end = film(pet, busy, true, |t, a| {
                    if a.pose(true).eye == Eye::Glad {
                        glad = glad.min(t);
                    }
                });
                // 종이배와 그림에는 눈이 없다
                assert!(glad > busy.max(act.plan.busy - 20.0), "{pet:?} {busy} {glad}");
                assert!(end >= busy.max(act.plan.busy) + GLAD && end < busy + act.plan.busy + 6_000.0, "{pet:?} {end}");
            }
        }
    }

    #[test]
    fn 실패하면_기뻐하지_않는다() {
        for (pet, _) in actors() {
            film(pet, 500.0, false, |t, a| assert_ne!(a.pose(true).eye, Eye::Glad, "{pet:?} {t}"));
        }
    }

    #[test]
    fn 동작은_끊기지_않고_평소_모습으로_돌아온다() {
        for (pet, act) in actors() {
            let now = |t, all| (act.pose)(moves::Now { t, all, won: true });
            // 되풀이하느라 되돌아가도 모습은 그대로다
            for all in [act.plan.turn, act.plan.turn + act.plan.lap * 7.0] {
                let (a, b) = (now(act.plan.turn, all), now(act.plan.turn - act.plan.lap, all));
                let far = (a.x - b.x).abs() + (a.y - b.y).abs() + (a.wide - b.wide).abs() + (a.tall - b.tall).abs();
                assert!(far < 0.1 && (a.tilt - b.tilt).abs() < 0.5, "{pet:?} {a:?} {b:?}");
            }
            let end = act.plan.busy + GLAD + BACK;
            for (was, t) in [(Pose::rest(pet, true), 0.0), (now(end, end), end)] {
                let p = now(t, t);
                let still = [p.x, p.y, p.tilt, p.wide - 1.0, p.tall - 1.0].map(f32::abs);
                assert!(still.iter().all(|v| *v < 0.05), "{pet:?} {t} {p:?} {was:?}");
                assert_eq!(p.eye, Eye::Open, "{pet:?} {t}");
            }
        }
    }

    #[test]
    fn 기뻐하는_중에_또_부스트하면_처음부터_다시_한다() {
        let mut a = Actor::new(false);
        a.wear(Pet::Penguin);
        a.begin();
        a.end(true);
        (0..450).for_each(|_| _ = a.step(0.01));
        assert_eq!(a.pose(true).eye, Eye::Glad);
        a.begin();
        a.end(true);
        let left = (1..).take_while(|_| a.step(0.01)).count();
        assert!(left > 700, "{left}");
    }

    #[test]
    fn 문어는_들키면_나왔다가_다른_자리에_숨는다() {
        let mut a = Actor::new(true);
        a.wear(Pet::Octopus);
        let first = a.pose(true).hiding();
        assert_eq!(first, Some((Spot::Top(47.0), 1.0, 1.0)));
        assert!(!a.step(0.01), "숨어 있는 동안에는 다시 그리지 않는다");
        a.notice(true);
        assert!((1..).take_while(|_| a.step(0.01)).count() < 200);
        assert_eq!(a.pose(true), Pose::rest(Pet::Octopus, true));
        assert!(!a.step(0.01), "마우스가 있는 동안에는 가만히 떠 있는다");
        a.notice(false);
        while a.step(0.01) {}
        assert_eq!(a.pose(true).hiding(), Some((Spot::Button(-42.0), 1.0, 1.0)));
        // 움직임을 끈 PC 에서는 자세만 바뀐다
        a.notice(true);
        a.settle();
        assert_eq!(a.pose(true), Pose::rest(Pet::Octopus, true));
        a.notice(false);
        a.settle();
        assert!(a.pose(true).hiding().is_some());
        // 창에서는 숨지 않는다
        let mut a = Actor::new(false);
        a.wear(Pet::Octopus);
        a.notice(true);
        assert_eq!(a.pose(true), Pose::rest(Pet::Octopus, true));
    }

    /// 부스트하는 6초 동안 문어의 모습
    fn hunt(hides: bool) -> Vec<Pose> {
        let mut a = Actor::new(hides);
        a.wear(Pet::Octopus);
        a.begin();
        let look = |_| {
            a.step(0.01);
            a.pose(true)
        };
        (0..600).map(look).collect()
    }

    #[test]
    fn 문어는_부스트하는_동안_자리마다_숨는다() {
        let out = hunt(true).into_iter().filter_map(|p| p.hiding().filter(|h| h.1 > 0.9));
        let mut spots: Vec<_> = out.map(|h| h.0).collect();
        spots.dedup();
        assert_eq!(spots[..3], [Spot::Top(47.0), Spot::Button(-42.0), Spot::Top(108.0)]);
        assert!(spots.len() >= 5, "{spots:?}"); // 오래 걸리면 한 바퀴 더 돈다
    }

    #[test]
    fn 창에서는_문어가_물속에서만_자리를_옮긴다() {
        let poses = hunt(false);
        assert!(poses.iter().all(|p| p.hiding().is_none()));
        // 눈을 내놓은 자리마다 한 번씩 센다
        let mut spots: Vec<_> = poses.iter().skip(70).filter(|p| p.y < 8.0).map(|p| p.x).collect();
        spots.dedup();
        assert_eq!(spots[..4], [-38.5, 9.0, -16.0, -8.0]);
    }

    #[test]
    fn 종이배의_돛과_몸통_사이가_비지_않는다() {
        const SIDE: i32 = 256;
        // 어둡거나 밝은 색은 둘레도 그린다
        for tint in [None, Some(0x1F2A44), Some(0xFFFFFF)] {
            let look = Look { pet: Pet::Boat, tint, own: None };
            let draw = |g: &Gfx| {
                draw_still(g, look, (32.0, 40.0), (1.0, 1.0), true);
                Ok(())
            };
            let pixels = Gfx::new(crate::i18n::Lang::Ko).unwrap().pixels((SIDE, SIDE), 384, draw).unwrap();
            let solid = |x: i32, y: i32| pixels[((y * SIDE + x) * 4 + 3) as usize] == 255;
            // 돛이 있는 자리를 위에서 물에 닿는 곳까지 훑는다. 1 이 4 픽셀이다.
            for x in 128 - 28..128 + 28 {
                let top = (0..SIDE).find(|y| solid(x, *y)).unwrap();
                assert!(top < 160 - 16 && (top..160).all(|y| solid(x, y)), "{tint:?} {x} {top}");
            }
        }
    }

    /// 실행 파일의 아이콘을 가로세로 1024 픽셀로 그린다. `assets/make_icons.py` 가 부른다.
    #[test]
    #[ignore]
    fn 아이콘을_그린다() {
        const SIDE: f32 = 256.0;
        const LINE: f32 = 196.0;
        let to = std::path::PathBuf::from(std::env::var("ICONS").unwrap());
        let (day, wet) = ((rgb(0xCFE6FF), rgb(0x9CCBFF)), (rgb(0x3F8CFA), rgb(0x1552CF)));
        let (dim, gray) = ((rgb(0xC3CAD4), rgb(0xAEB7C3)), (rgb(0x8A95A3), rgb(0x6B7582)));
        for (name, sky, water, awake) in [("on", day, wet, true), ("off", dim, gray, false)] {
            let pixels = Gfx::new(crate::i18n::Lang::Ko).unwrap().pixels((1024, 1024), 384, |g| {
                let all = g.rounded(rect(0.0, 0.0, SIDE, SIDE), 0.0)?;
                g.pour(&all, &[(0.0, sky.0), (170.0, sky.1)])?;
                let look = Look { pet: Pet::Biori, tint: None, own: None };
                draw_still(g, look, (178.0, LINE), (8.2, 8.2), awake);
                let wave = (0..=64).map(|i| i as f32 * 4.0).map(|x| (x, LINE + 1.5 + 8.0 * (x / 38.0 + 0.1).sin()));
                let ends = [(SIDE, SIDE), (0.0, SIDE)];
                let sea = g.path(&wave.chain(ends).collect::<Vec<_>>(), true)?;
                g.pour(&sea, &[(LINE - 10.0, water.0), (SIDE, water.1)])
            });
            std::fs::write(to.join(format!("{name}.bgra")), pixels.unwrap()).unwrap();
        }
    }

    /// 동작을 시간별로 늘어놓은 그림을 파일로 남긴다: PET_FILM=<파일> cargo test 동작을_그림으로 -- --ignored
    #[test]
    #[ignore]
    fn 동작을_그림으로_남긴다() {
        let to = std::env::var("PET_FILM").unwrap();
        let every: f32 = std::env::var("PET_EVERY").map_or(400.0, |v| v.parse().unwrap());
        let (from, busy) = (std::env::var("PET_FROM").map_or(0.0, |v| v.parse().unwrap()), 2_000.0);
        let only = std::env::var("PET_ONLY").unwrap_or_default();
        let won = std::env::var_os("PET_LOST").is_none();
        let pets: Vec<Pet> =
            Pet::ALL.into_iter().filter(|p| p.act().is_some() && (only.is_empty() || only == p.key())).collect();
        let (w, h, columns) = (66.0, 74.0, 24);
        let size = ((w * columns as f32 * 2.0) as i32, (h * pets.len() as f32 * 2.0) as i32);
        let pixels = Gfx::new(crate::i18n::Lang::Ko).unwrap().pixels(size, 192, |g| {
            for (row, pet) in pets.iter().enumerate() {
                let mut column = 0;
                film(*pet, busy, won, |t, a| {
                    if column < columns && t >= from + column as f32 * every {
                        let at = rect(w * column as f32, h * row as f32, w - 1.0, h - 1.0);
                        let (x, y) = (at.x + 33.0, at.y + 50.0);
                        g.fill(at, 0.0, rgb(0xDCEBFF));
                        let look = Look { pet: *pet, tint: None, own: None };
                        draw(g, look, (x, y), 0.0, (1.0, 1.0), &a.pose(true));
                        a.draw_spray(g, (x, y), 1.0);
                        g.fill(rect(at.x, y, at.w, at.h - 50.0), 0.0, Color { a: 0.55, ..rgb(0x3F8CFA) });
                        column += 1;
                    }
                });
            }
            Ok(())
        });
        let head = [size.0.to_le_bytes(), size.1.to_le_bytes()].concat();
        std::fs::write(to, [head, pixels.unwrap()].concat()).unwrap();
    }
}
