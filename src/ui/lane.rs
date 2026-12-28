//! 디스크를 정리하는 동안 캐릭터가 헤엄쳐 가는 물길. 지나온 만큼 물이 짙어져서 어디까지 했는지 알 수 있다.
//! 얼마나 걸릴지 짐작할 수 없으면 오가며 헤엄친다.

use super::view::{W, WHITE};
use super::water::near;
use super::*;
use crate::gfx::{alpha, mix, rect, Color, Gfx, Path, Rect};
use crate::pet::{self, Pose};

/// 물길이 놓이는 자리와, 그 안에서 잔잔한 물의 높이
const BED: Rect = rect(24.0, 143.0, W - 48.0, 20.0);
const CALM: f32 = BED.y + 6.0;
/// 캐릭터가 양 끝에서 떨어져 있는 만큼
const SHORE: f32 = 17.0;
/// 짐작할 수 없을 때 1초에 가는 만큼
const STROLL: f32 = 0.42;

/// 어디까지 했는지
#[derive(Clone, Copy)]
pub struct Gone {
    /// 시작한 뒤로 흐른 시간(초)
    pub now: f32,
    /// 한 만큼과, 지금 하는 묶음을 마치면 하게 되는 만큼(0~1)
    pub done: f32,
    pub aim: f32,
}

pub struct Lane {
    /// 흐른 시간(초)
    t: f32,
    /// 헤엄쳐 온 만큼(0~1)
    x: f32,
    /// 바라보는 쪽(-1 왼쪽, 1 오른쪽). 돌아설 때는 그 사이를 지난다.
    face: f32,
    back: bool,
    /// 어디까지 했는지 아는지. 모르면 물의 색을 나누지 않는다.
    known: bool,
    /// 마지막으로 들은 만큼과, 그때
    heard: (f32, f32),
    /// 화면에 보이는, 비운 용량
    pub freed: f32,
    /// 일은 끝났고 물길의 끝으로 가는 중
    pub landing: bool,
}

impl Default for Lane {
    fn default() -> Self {
        Lane::new(false)
    }
}

impl Lane {
    pub fn new(known: bool) -> Self {
        Lane { t: 0.0, x: 0.0, face: 1.0, back: false, known, heard: (0.0, 0.0), freed: 0.0, landing: false }
    }

    /// 헤엄쳐 갈 곳. 큰 묶음을 통째로 지우는 동안에는 한참 소식이 없어서 그때까지의 빠르기로 어림한다.
    /// 어림보다 오래 걸리면 점점 천천히 가서 멈춰 보이지 않고, 그 묶음을 다 지운 만큼까지는 가지 않는다.
    /// 어림이 바뀌어도 되돌아가지 않는다.
    fn goal(&mut self, Gone { now, done, aim }: Gone) -> f32 {
        if done > self.heard.0 {
            self.heard = (done, now);
        }
        let (heard, at) = self.heard;
        let room = (aim - heard).max(0.0);
        let (brisk, slow) = (room * 0.6, room * 0.36);
        let more = heard / at.max(0.1) * (now - at);
        let over = more - brisk;
        let more = if over > 0.0 { brisk + slow * over / (over + slow) } else { more };
        (heard + more).max(self.x)
    }

    /// `dt` 초만큼 움직인다. 어디까지 했는지 모르면 `gone` 이 없다.
    pub fn step(&mut self, dt: f32, gone: Option<Gone>, freed: u64) {
        self.t += dt;
        near(&mut self.freed, freed as f32, 8.0 * dt, 1e6);
        if self.landing {
            self.back = false;
            self.landing = near(&mut self.x, 1.0, 6.0 * dt, 0.01);
        } else if let Some(gone) = gone {
            (self.known, self.back) = (true, false);
            let goal = self.goal(gone);
            near(&mut self.x, goal, 3.0 * dt, 0.001);
        } else {
            self.x += STROLL * dt * if self.back { -1.0 } else { 1.0 };
            self.back = if self.back { self.x > 0.0 } else { self.x >= 1.0 };
            self.x = self.x.clamp(0.0, 1.0);
        }
        near(&mut self.face, if self.back { -1.0 } else { 1.0 }, 14.0 * dt, 0.02);
    }

    /// 움직임 없이 제자리에 둔다
    pub fn settle(&mut self, gone: Option<Gone>, freed: u64) {
        let x = gone.map_or(0.5, |gone| self.goal(gone));
        *self = Lane { x, heard: self.heard, freed: freed as f32, ..Lane::new(gone.is_some()) };
    }

    /// 가로 자리 `x` 에서 물의 높이
    fn surface(&self, x: f32) -> f32 {
        CALM + (x * 0.085 - self.t * 2.6).sin() * 1.1 + (x * 0.041 + self.t * 1.7).sin() * 0.7
    }

    /// 물길의 왼쪽 끝에서 `to` 까지 찬 물
    fn fill(&self, g: &Gfx, to: f32) -> Result<Path> {
        let count = ((to - BED.x) / 4.0).ceil().max(1.0);
        let low = BED.y + BED.h;
        let x = (0..=count as i32).map(|i| BED.x + (to - BED.x) * i as f32 / count);
        let mut points: Vec<_> = x.map(|x| (x, self.surface(x))).collect();
        points.extend([(to, low), (BED.x, low)]);
        g.both(&g.path(&points, true)?, &g.rounded(BED, BED.h / 2.0)?)
    }
}

impl App {
    /// 물길과 거기서 헤엄치는 캐릭터
    pub fn draw_lane(&self, g: &Gfx, lane: &Lane) -> Result<()> {
        let t = &self.theme;
        let x = BED.x + SHORE + (BED.w - SHORE * 2.0) * lane.x;
        // 발로 물을 밀 때마다 조금 나아가며 들썩인다
        let kick = lane.t * 5.4;
        let at = (x + (kick * 0.5).sin() * 1.2, lane.surface(x) + kick.sin() * 0.8);
        let lean = (lane.surface(x + 8.0) - lane.surface(x - 8.0)) / 16.0 + (kick + 0.8).sin() * 0.05;
        // 그림의 너비가 0 이 되면 그릴 수 없다
        let face = if lane.face < 0.0 { lane.face.min(-0.15) } else { lane.face.max(0.15) };
        let look = self.host();
        pet::draw(g, look, at, lean, (-face, 1.0), &Pose::rest(look.pet, true));

        // 물이 캐릭터의 아래쪽을 가린다
        let pale = mix(t.sheet, t.water.0, 0.3);
        g.fill_path(&lane.fill(g, BED.x + BED.w)?, pale);
        if lane.known {
            let end = if lane.x < 1.0 { x } else { BED.x + BED.w };
            g.pour(&lane.fill(g, end)?, &[(BED.y, t.water.0), (BED.y + BED.h, t.water.1)])?;
        }
        self.draw_wake(g, lane, x, if lane.known { WHITE } else { t.blue });
        Ok(())
    }

    /// 지나온 자리에 남는 거품
    fn draw_wake(&self, g: &Gfx, lane: &Lane, x: f32, ink: Color) {
        const COUNT: usize = 5;
        const GAP: f32 = 13.0;
        for i in 0..COUNT {
            let far = (i as f32 + (lane.t * 1.9).fract()) * GAP;
            let at = x - (12.0 + far) * lane.face;
            let fade = (far / 8.0).min(1.0) * (1.0 - far / (GAP * COUNT as f32));
            if (BED.x + 5.0..BED.x + BED.w - 5.0).contains(&at) {
                let y = lane.surface(at) + 5.5 + ((i as f32 - (lane.t * 1.9).floor()) * 2.1).sin() * 2.2;
                g.dot((at, y), 1.1 + 1.1 * fade, alpha(ink, 0.6 * fade));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 한_만큼만_나아가고_되돌아가지_않는다() {
        let mut l = Lane::default();
        let (mut last, mut now) = (0.0, 0.0);
        for done in [0.1, 0.5, 0.3, 0.9] {
            for _ in 0..90 {
                now += 0.033;
                l.step(0.033, Some(Gone { now, done, aim: done }), 0);
                assert!(l.x >= last && l.x <= 0.9, "{done} {}", l.x);
                last = l.x;
            }
        }
        assert!(l.x > 0.89 && l.known);
        // 다 하면 1초 안에 끝에 닿는다
        l.landing = true;
        let steps = (0..100).take_while(|_| (l.step(0.033, None, 0), l.landing).1).count();
        assert!(steps < 30, "{steps}");
        assert_eq!(l.x, 1.0);
    }

    #[test]
    fn 짐작할_수_없으면_양쪽을_오간다() {
        let mut l = Lane::default();
        let (mut turns, mut back) = (0, false);
        for _ in 0..600 {
            l.step(0.033, None, 0);
            turns += (l.back != back) as u32;
            back = l.back;
            assert!((0.0..=1.0).contains(&l.x) && !l.known);
        }
        assert!((6..=10).contains(&turns), "{turns}");
        // 돌아가던 길에 끝나도 끝까지 간다
        l.landing = true;
        for _ in 0..30 {
            if l.landing {
                l.step(0.033, None, 0);
            }
        }
        assert!(!l.landing && l.x == 1.0 && l.face == 1.0);
    }

    #[test]
    fn 소식이_없어도_조금씩_나아가되_앞서_가지_않는다() {
        // 2초에 0.4 만큼 한 뒤, 0.8 까지 가는 묶음을 통째로 지운다
        let gone = |now: f32| Gone { now, done: (now * 0.2).min(0.4), aim: 0.8 };
        for still in [false, true] {
            let mut l = Lane::new(true);
            let mut at = |from: f32, to: f32| {
                for i in 1..=((to - from) / 0.05) as i32 {
                    let gone = Some(gone(from + i as f32 * 0.05));
                    // 애니메이션을 껐을 때는 제자리로 옮기기만 한다
                    if still {
                        l.settle(gone, 0);
                    } else {
                        l.step(0.05, gone, 0);
                    }
                }
                l.x
            };
            let (two, three, six) = (at(0.0, 2.0), at(2.0, 3.0), at(3.0, 6.0));
            assert!(two <= 0.41 && three > two + 0.1 && three < 0.61, "{still} {two} {three}");
            // 어림한 2초의 두 배가 지나도 멈추지 않는다
            let (seven, long) = (at(6.0, 7.0), at(7.0, 60.0));
            assert!(seven > six + 0.005, "{still} {six} {seven}");
            assert!((long - 0.78).abs() < 0.01, "{still} {long}");
        }
    }

    #[test]
    fn 비운_용량은_부드럽게_올라가_꼭_맞는다() {
        let mut l = Lane::default();
        l.step(0.033, None, 1 << 30);
        assert!(l.freed > 0.0 && l.freed < (1u64 << 30) as f32);
        for _ in 0..60 {
            l.step(0.033, None, 1 << 30);
        }
        assert_eq!(l.freed as u64, 1 << 30);
    }
}
