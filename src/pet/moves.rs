//! 캐릭터를 움직이는 데 쓰는 것들. 시간은 모두 1/1000초로 센다.

use super::Pose;

/// 부스트를 마친 뒤 기뻐하는 시간
pub const GLAD: f32 = 4_000.0;
/// 소품을 치우고 평소 모습으로 돌아가는 시간
pub const BACK: f32 = 450.0;

/// 동작의 짜임새. `turn` 까지 왔는데 부스트가 끝나지 않았으면 `lap` 만큼 되돌아가 가운데 동작을 되풀이한다.
pub struct Plan {
    pub turn: f32,
    pub lap: f32,
    /// 부스트하는 동작이 끝나는 때. 그 뒤로는 기뻐한다.
    pub busy: f32,
}

/// 동작의 어느 때인지
#[derive(Clone, Copy)]
pub struct Now {
    /// 동작의 흐름. 되풀이하면 되돌아간다.
    pub t: f32,
    /// 시작한 뒤로 흐른 시간. 되풀이해도 끊기지 않아야 하는 흔들림에 쓴다.
    pub all: f32,
    /// 부스트를 해냈는지. 실패했으면 기뻐하지 않는다.
    pub won: bool,
}

/// 바로 앞 장면에서 지금까지
#[derive(Clone, Copy)]
pub struct Span {
    pub from: f32,
    pub to: f32,
}

impl Span {
    /// 이 장면에서 `at` 을 지났는지
    pub fn once(self, at: f32) -> bool {
        self.from < at && at <= self.to
    }

    /// `start` 부터 `end` 까지 `gap` 마다 한 번씩. 몇 번째인지를 돌려준다.
    pub fn every(self, (start, end): (f32, f32), gap: f32) -> std::ops::RangeInclusive<i32> {
        let (from, to) = (self.from.max(start), self.to.min(end));
        (from / gap).floor() as i32 + 1..=(to / gap).floor() as i32
    }
}

/// `a` 부터 `b` 까지 어디쯤인지(0~1)
pub fn part(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

/// 천천히 떠난다
pub fn into(t: f32) -> f32 {
    t * t * t
}

/// 천천히 다다른다
pub fn out(t: f32) -> f32 {
    1.0 - into(1.0 - t)
}

/// 천천히 떠나 천천히 다다른다
pub fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// 살짝 지나쳤다가 돌아온다
pub fn over(t: f32) -> f32 {
    1.0 + 2.4 * into(t - 1.0) + 1.4 * (t - 1.0) * (t - 1.0)
}

/// 뛰었다 내려온다
pub fn hop(t: f32) -> f32 {
    4.0 * t * (1.0 - t)
}

/// 1초에 `hz` 번 오가는 흔들림
pub fn beat(t: f32, hz: f32) -> f32 {
    (t / 1_000.0 * hz * std::f32::consts::TAU).sin()
}

pub fn blend(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// ---------------------------------------------------------------- 튀는 물방울

#[derive(Clone, Copy, PartialEq)]
enum Bit {
    Drop,
    /// 비눗방울이나 숨 방울
    Bubble,
    Ink,
    /// 종이비행기가 지나간 자취
    Trail,
}

struct Speck {
    kind: Bit,
    at: (f32, f32),
    r: f32,
    speed: (f32, f32),
    /// 떠 있는 시간과 뜬 지 지난 시간(초). 물로 떨어지는 것은 0이다.
    life: f32,
    age: f32,
}

/// 캐릭터 둘레에 튀는 물방울. 자리는 캐릭터가 물에 닿는 곳을 (0, 0) 으로 둔다.
pub struct Spray {
    specks: Vec<Speck>,
    seed: u32,
}

/// 한꺼번에 떠 있을 수 있는 수
const MOST: usize = 46;

impl Spray {
    pub fn new() -> Self {
        Spray { specks: vec![], seed: 11 }
    }

    /// 0~1. 늘 같은 순서로 나와서 시험할 때 그림이 달라지지 않는다.
    fn random(&mut self) -> f32 {
        self.seed = (self.seed as u64 * 16_807 % 2_147_483_647) as u32;
        self.seed as f32 / 2_147_483_647.0
    }

    fn add(&mut self, kind: Bit, at: (f32, f32), r: f32, speed: (f32, f32), life: f32) {
        if self.specks.len() < MOST {
            self.specks.push(Speck { kind, at, r, speed, life, age: 0.0 });
        }
    }

    /// 물이 튄다
    pub fn splash(&mut self, count: usize, x: f32) {
        self.drip(count, x, 1.0);
    }

    pub fn drip(&mut self, count: usize, x: f32, force: f32) {
        for _ in 0..count {
            let at = (x + (self.random() - 0.5) * 9.0, -1.0);
            let r = 0.75 + self.random() * 0.85;
            let speed = ((self.random() - 0.5) * 46.0 * force, (-30.0 - self.random() * 34.0) * force);
            self.add(Bit::Drop, at, r, speed, 0.0);
        }
    }

    /// 몸에서 물이 떨어져 나간다. `side` 가 음수면 왼쪽이다.
    pub fn shed(&mut self, at: (f32, f32), side: f32) {
        let r = 0.7 + self.random() * 0.6;
        let speed = (side * (6.0 + self.random() * 18.0), -12.0 - self.random() * 12.0);
        self.add(Bit::Drop, at, r, speed, 0.0);
    }

    pub fn bubble(&mut self, (x, y): (f32, f32), size: f32) {
        let at = (x + (self.random() - 0.5) * 3.0, y);
        let r = 1.0 + self.random() * 0.9;
        let speed = ((self.random() - 0.5) * 5.0, -7.0 - self.random() * 5.0 * size);
        self.add(Bit::Bubble, at, r, speed, 0.55 + 0.5 * size);
    }

    /// 먹물이 사방으로 흩어진다
    pub fn squirt(&mut self, count: usize, y: f32) {
        for i in 0..count {
            let (sin, cos) = ((i as f32 + 0.5) / count as f32 * std::f32::consts::PI).sin_cos();
            let r = 0.8 + self.random() * 0.8;
            let speed = (cos * (30.0 + self.random() * 22.0), -sin * (26.0 + self.random() * 20.0) - 14.0);
            self.add(Bit::Ink, (cos * 6.0, y - sin * 5.0), r, speed, 0.0);
        }
    }

    pub fn trail(&mut self, at: (f32, f32)) {
        self.add(Bit::Trail, at, 0.7, (0.0, 0.0), 0.7);
    }

    pub fn clear(&mut self) {
        self.specks.clear();
    }

    /// `dt` 초만큼 움직인다. 아직 떠 있는 것이 있으면 true.
    pub fn step(&mut self, dt: f32) -> bool {
        self.specks.retain_mut(|s| {
            if s.life > 0.0 {
                s.age += dt;
            } else {
                s.speed.1 += 170.0 * dt;
            }
            s.at = (s.at.0 + s.speed.0 * dt, s.at.1 + s.speed.1 * dt);
            if s.life > 0.0 {
                s.age < s.life
            } else {
                s.speed.1 < 0.0 || s.at.1 < 1.0 // 물에 떨어질 때까지
            }
        });
        !self.specks.is_empty()
    }

    pub fn draw(&self, g: &crate::gfx::Gfx, (x, y): (f32, f32), k: f32) {
        use crate::gfx::{alpha, rgb};
        for s in &self.specks {
            let left = if s.life > 0.0 { (1.0 - s.age / s.life) * 1.6 } else { 1.0 }.min(1.0);
            let (at, r) = ((x + s.at.0 * k, y + s.at.1 * k), s.r * k);
            let color = match s.kind {
                Bit::Drop => rgb(0x7DB6FF),
                Bit::Ink => rgb(0x7A68C2),
                Bit::Trail => rgb(0xFF9C8E),
                Bit::Bubble => {
                    g.dot(at, r + 0.4 * k, alpha(rgb(0x8DBBF5), left));
                    rgb(0xF2F8FF)
                }
            };
            g.dot(at, r, alpha(color, left));
        }
    }
}

/// 한 캐릭터의 동작
pub struct Act {
    pub plan: Plan,
    pub pose: fn(Now) -> Pose,
    /// 그 사이에 튄 물방울을 더한다
    pub spray: fn(Now, Span, &mut Spray),
}
