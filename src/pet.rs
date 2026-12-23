//! 물에 떠서 사용률을 지켜보는 캐릭터. 기본 캐릭터는 코드로 그려서 어떤 배율에서도 또렷하다.

use crate::gfx::{alpha, mix, rgb, Color, Gfx, Path};
use crate::picture::Picture;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pet {
    Duck,
    Penguin,
    Frog,
    Cat,
    Whale,
    Boat,
    /// 사용자가 고른 그림
    Own,
    None,
}

impl Pet {
    pub const ALL: [Pet; 8] =
        [Pet::Duck, Pet::Penguin, Pet::Frog, Pet::Cat, Pet::Whale, Pet::Boat, Pet::Own, Pet::None];

    /// 설정 파일에 적는 이름
    pub fn key(self) -> &'static str {
        match self {
            Pet::Duck => "duck",
            Pet::Penguin => "penguin",
            Pet::Frog => "frog",
            Pet::Cat => "cat",
            Pet::Whale => "whale",
            Pet::Boat => "boat",
            Pet::Own => "own",
            Pet::None => "none",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Pet::Duck => "오리",
            Pet::Penguin => "펭귄",
            Pet::Frog => "개구리",
            Pet::Cat => "고양이",
            Pet::Whale => "고래",
            Pet::Boat => "종이배",
            Pet::Own => "내 그림",
            Pet::None => "없음",
        }
    }

    /// 원래 몸 색. 색을 바꿀 수 없으면 없다.
    pub fn color(self) -> Option<u32> {
        match self {
            Pet::Duck => Some(0xFFD23F),
            Pet::Penguin => Some(0x586D98),
            Pet::Frog => Some(0x7CCB62),
            Pet::Cat => Some(0xF8B25C),
            Pet::Whale => Some(0x6C86F2),
            Pet::Boat => Some(0xFF7F6E),
            Pet::Own | Pet::None => None,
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

/// `at` 은 물에 닿는 자리다. 가로 크기가 음수면 오른쪽을 본다. 깨어 있지 않으면 눈을 감는다.
pub fn draw(g: &Gfx, look: Look, at: (f32, f32), tilt: f32, (w, h): (f32, f32), awake: bool) {
    // 사용자의 그림에는 글자가 있을 수 있어서 뒤집지 않는다
    let w = if look.pet == Pet::Own { w.abs() } else { w };
    g.moved(at, tilt, (w, h), || {
        let body = rgb(look.tint.or(look.pet.color()).unwrap_or(0));
        let pen = |rim| Pen { g, body, shade: mix(body, rgb(0x3A2410), 0.16), rim, awake };
        // 아주 밝거나 어두운 색은 배경에 묻히므로 둘레를 먼저 그린다
        let rim = match light(body) {
            l if l > 0.86 => Some(mix(body, rgb(0x3D5C8F), 0.42)),
            l if l < 0.3 => Some(mix(body, WHITE, 0.42)),
            _ => None,
        };
        for p in rim.map(|c| pen(Some(c))).into_iter().chain([pen(None)]) {
            match look.pet {
                Pet::Duck => p.duck(),
                Pet::Penguin => p.penguin(),
                Pet::Frog => p.frog(),
                Pet::Cat => p.cat(),
                Pet::Whale => p.whale(),
                Pet::Boat => p.boat(),
                Pet::Own | Pet::None => {}
            }
        }
        if let (Pet::Own, Some(own)) = (look.pet, look.own) {
            g.picture(own, (0.0, 5.0), (34.0, 27.0));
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
    awake: bool,
}

const RIM: f32 = 0.7;

impl Pen<'_> {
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
        if self.awake {
            self.g.dot((x, y), r, INK);
            self.g.dot((x - r * 0.32, y - r * 0.32), r * 0.36, WHITE);
        } else {
            self.sag((x - r * 0.1, y + r * 0.1), r * 1.2, r * 0.55, r * 0.72, INK);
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

    fn duck(&self) {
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
    }

    fn penguin(&self) {
        self.blob(&[(-7.4, -8.4), (-11.4, -6.4), (-14.2, -2.0), (-12.0, -0.6), (-7.6, -2.6)], self.shade);
        self.blob(&[(7.4, -8.4), (11.4, -6.4), (14.2, -2.0), (12.0, -0.6), (7.6, -2.6)], self.shade);
        self.oval((0.0, -6.2), (9.6, 12.4), self.body);
        self.oval((0.0, -1.6), (6.9, 8.2), WHITE);
        for side in [-1.0, 1.0] {
            self.oval((3.1 * side, -11.4), (3.9, 4.0), WHITE);
            self.g.dot((5.4 * side, -9.2), 1.35, BLUSH);
            self.eye((3.2 * side, -11.8), 1.3);
        }
        self.blob(&[(-2.0, -9.9), (0.0, -10.7), (2.0, -9.9), (0.0, -7.9)], ORANGE);
    }

    fn frog(&self) {
        for side in [-1.0, 1.0] {
            self.oval((5.9 * side, -11.6), (4.3, 4.3), self.body);
        }
        self.oval((0.0, -4.2), (12.4, 8.8), self.body);
        self.oval((0.0, 1.6), (8.6, 6.2), mix(self.body, WHITE, 0.55));
        for side in [-1.0, 1.0] {
            self.g.dot((5.9 * side, -12.0), 2.9, if self.awake || self.dark() { WHITE } else { self.body });
            self.eye((5.9 * side, -12.0), 1.6);
            self.g.dot((8.4 * side, -5.4), 1.7, BLUSH);
        }
        self.mouth((0.0, -6.6), 4.2, 2.0, 1.1);
    }

    fn cat(&self) {
        // 꼬리와 몸은 튜브 뒤에 있다
        self.stroke(&open(&[(8.0, -1.0), (12.6, -4.6), (13.4, -9.4), (15.8, -11.8)]), 3.0, self.shade);
        self.oval((0.0, -2.0), (7.4, 6.4), self.body);
        for side in [-1.0, 1.0] {
            let ear = |x: f32, y: f32| (x * side, y);
            self.sharp(&[ear(9.0, -10.4), ear(8.8, -19.0), ear(2.4, -15.6)], self.body);
            self.sharp(&[ear(7.7, -12.8), ear(7.6, -16.9), ear(4.6, -15.2)], rgb(0xFFB3B0));
        }
        self.oval((0.0, -10.0), (9.6, 7.4), self.body);
        for (x, long) in [(-2.4, 2.4), (0.0, 3.2), (2.4, 2.4)] {
            self.stroke(&[(x, -16.8), (x, -16.8 + long)], 1.2, self.shade);
        }
        for side in [-1.0, 1.0] {
            self.eye_on_body((3.9 * side, -10.4), 1.4);
            self.g.dot((6.6 * side, -8.0), 1.5, BLUSH);
            self.mouth((1.15 * side, -7.4), 1.15, 0.9, 0.75);
        }
        self.blob(&[(-1.0, -8.6), (1.0, -8.6), (0.0, -7.4)], rgb(0xE8736F));
        // 물에 뜨게 해 주는 튜브
        let ring = rgb(0xFF6F7D);
        self.oval((0.0, 0.6), (13.6, 5.2), ring);
        for (x, wide) in [(-9.6, 2.6), (0.0, 3.2), (9.6, 2.6)] {
            self.oval((x, 0.6 + if x == 0.0 { 1.2 } else { 0.2 }), (wide / 2.0, 3.6), alpha(WHITE, 0.92));
        }
    }

    fn whale(&self) {
        // 물을 뿜는다
        if self.awake {
            let spray = rgb(0x6DB8FF);
            self.stroke(&open(&[(-4.6, -13.0), (-5.0, -16.6), (-7.4, -18.6), (-10.0, -17.2)]), 1.5, spray);
            self.stroke(&open(&[(-4.2, -13.0), (-3.8, -16.6), (-1.4, -18.6), (1.2, -17.2)]), 1.5, spray);
        }
        self.blob(
            &[(11.4, -8.4), (8.6, -13.6), (11.4, -14.4), (13.6, -12.4), (16.2, -15.0), (18.0, -13.0), (14.8, -8.0)],
            self.body,
        );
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
        self.blob(
            &[(-14.0, -1.8), (-6.0, -1.0), (4.0, -1.8), (7.0, 1.6), (-3.0, 5.4), (-11.6, 3.6)],
            mix(self.body, WHITE, 0.72),
        );
        self.blob(&[(-1.6, -2.4), (3.4, -3.2), (5.4, 0.2), (1.6, 1.6)], self.shade);
        self.eye_on_body((-8.6, -5.4), 1.35);
        self.g.dot((-5.8, -3.6), 1.5, BLUSH);
    }

    fn boat(&self) {
        let light = mix(self.body, WHITE, 0.34);
        self.sharp(&[(0.0, -19.0), (-8.0, -4.0), (0.0, -4.0)], light);
        self.sharp(&[(0.0, -19.0), (8.0, -4.0), (0.0, -4.0)], self.shade);
        self.sharp(&[(-16.0, -6.4), (-10.0, 5.0), (10.0, 5.0), (16.0, -6.4), (0.0, -2.4)], self.body);
        self.sharp(&[(-16.0, -6.4), (-10.0, 5.0), (-3.0, 5.0)], light);
        self.sharp(&[(16.0, -6.4), (10.0, 5.0), (3.0, 5.0)], self.shade);
    }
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
