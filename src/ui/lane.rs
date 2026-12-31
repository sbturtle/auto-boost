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
const STROLL: f32 = 0.30;
/// 진행률이 한꺼번에 갱신돼도 한 번에 물길을 건너뛰지 않도록 한다.
const CATCH_UP: f32 = 0.75;

struct Landing {
    from: f32,
    elapsed: f32,
    duration: f32,
    /// 잠깐 밀린 프레임을 완화할 수 있는 남은 시간(초)
    slack: f32,
}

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
    landing: Option<Landing>,
}

impl Default for Lane {
    fn default() -> Self {
        Lane::new(false)
    }
}

impl Lane {
    pub fn new(known: bool) -> Self {
        Lane { t: 0.0, x: 0.0, face: 1.0, back: false, known, heard: (0.0, 0.0), freed: 0.0, landing: None }
    }

    pub fn landing(&self) -> bool {
        self.landing.is_some()
    }

    /// 남은 거리가 짧으면 기존 간격으로도 충분하다.
    pub fn fast_finish(&self) -> bool {
        self.landing.as_ref().is_some_and(|end| end.from < 0.85 && end.slack > 0.0)
    }

    /// 남은 거리가 짧으면 일찍 끝낸다. 전체 거리는 0.8초를 기준으로 한다.
    pub fn finish(&mut self, visible: bool) {
        self.landing = visible.then(|| Landing {
            from: self.x,
            elapsed: 0.0,
            duration: (0.8 * (1.0 - self.x).sqrt()).max(0.2),
            slack: 0.08,
        });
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
        if let Some(end) = &mut self.landing {
            self.back = false;
            // 간혹 늦은 프레임은 33ms만큼만 움직인다. 누적 지연이 80ms를 넘으면
            // 빠른 갱신을 끄고 실제 시간을 따라가서 완료 표시가 계속 늦어지지 않게 한다.
            let delay = (dt - 1.0 / 30.0).clamp(0.0, end.slack);
            end.slack -= delay;
            end.elapsed += dt - delay;
            // 양 끝에서 속도가 0이 되는 곡선으로 출발하고 멈춘다.
            let p = (end.elapsed / end.duration).min(1.0);
            self.x = end.from + (1.0 - end.from) * p * p * (3.0 - 2.0 * p);
            if p == 1.0 {
                self.landing = None;
            }
        } else if let Some(gone) = gone {
            (self.known, self.back) = (true, false);
            let goal = self.goal(gone);
            let limit = self.x + CATCH_UP * dt;
            near(&mut self.x, goal, 3.0 * dt, 0.001);
            self.x = self.x.min(limit);
        } else {
            // 방향을 트는 동안은 양쪽 물가에서 속도를 낮춘다.
            let pace = (0.2 + 10.0 * self.x.min(1.0 - self.x)).min(1.0);
            self.x += STROLL * dt * pace * if self.back { -1.0 } else { 1.0 };
            self.back = if self.back { self.x > 0.0 } else { self.x >= 1.0 };
            self.x = self.x.clamp(0.0, 1.0);
        }
        let facing = if self.back { -1.0 } else { 1.0 };
        self.face += (facing - self.face).clamp(-10.0 * dt, 10.0 * dt);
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

    /// 옅은 물과 진행 표시가 같은 물결을 쓰도록 한 번만 만든다.
    fn fill(&self, g: &Gfx) -> Result<Path> {
        let count = (BED.w / 4.0).ceil() as i32;
        let low = BED.y + BED.h;
        let x = (0..=count).map(|i| BED.x + BED.w * i as f32 / count as f32);
        let bottom = [(BED.x + BED.w, low), (BED.x, low)];
        let points: Vec<_> = x.map(|x| (x, self.surface(x))).chain(bottom).collect();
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
        let water = lane.fill(g)?;
        g.fill_path(&water, pale);
        if lane.known {
            let end = if lane.x < 1.0 { x } else { BED.x + BED.w };
            g.clipped(Rect { w: end - BED.x, ..BED }, || {
                g.pour(&water, &[(BED.y, t.water.0), (BED.y + BED.h, t.water.1)])
            })?;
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
    fn 큰_묶음을_지워도_한_프레임에_뛰지_않는다() {
        let mut lane = Lane::new(true);
        let mut now = 0.0;
        for dt in [0.033, 0.015, 0.05, 0.016, 0.033] {
            let x = lane.x;
            now += dt;
            lane.step(dt, Some(Gone { now, done: 0.9, aim: 0.97 }), 0);
            assert!(lane.x > x && lane.x - x <= dt * 0.76);
        }
    }

    #[test]
    fn 곧바로_끝나도_천천히_출발하고_멈춘다() {
        let mut lane = Lane::new(true);
        lane.finish(true);
        assert!(lane.fast_finish());
        let width = BED.w - 2.0 * SHORE;
        let mut steps = vec![];
        while lane.landing() {
            let x = lane.x;
            lane.step(0.016, None, 0);
            steps.push((lane.x - x) * width);
            assert!(steps.len() <= 51);
        }
        assert!(steps[0] < 1.0 && *steps.last().unwrap() < 1.0);
        assert!(steps.iter().all(|d| (0.0..10.0).contains(d)));
        assert_eq!(lane.x, 1.0);
        assert!(!lane.fast_finish());
    }

    #[test]
    fn 연속으로_밀리면_빠른_갱신을_멈추고_결과를_보여_준다() {
        let mut lane = Lane::new(true);
        lane.finish(true);
        lane.step(0.1, None, 0);
        assert!(lane.x < 0.01);
        lane.step(0.1, None, 0);
        assert!(!lane.fast_finish());
        for _ in 0..7 {
            lane.step(0.1, None, 0);
        }
        assert!(!lane.landing());
        assert_eq!(lane.x, 1.0);
    }

    #[test]
    fn 거의_다_왔으면_그리기_횟수를_늘리지_않는다() {
        let mut lane = Lane::new(true);
        lane.x = 0.9;
        lane.finish(true);
        assert!(lane.landing() && !lane.fast_finish());
        for _ in 0..8 {
            if lane.landing() {
                lane.step(0.033, None, 0);
            }
        }
        assert_eq!(lane.x, 1.0);
        assert!(!lane.landing());
    }

    #[test]
    fn 창을_숨기거나_움직임을_끄면_기다리지_않는다() {
        let mut lane = Lane::new(true);
        lane.finish(true);
        lane.finish(false);
        assert!(!lane.landing());
        lane.finish(true);
        lane.settle(None, 123);
        assert!(!lane.landing());
        assert_eq!(lane.freed, 123.0);
    }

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
        l.finish(true);
        let steps = (0..100).take_while(|_| (l.step(0.033, None, 0), l.landing()).1).count();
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
        assert!((4..=5).contains(&turns), "{turns}");
        // 돌아가던 길에 끝나도 끝까지 간다
        l.finish(true);
        for _ in 0..30 {
            if l.landing() {
                l.step(0.033, None, 0);
            }
        }
        assert!(!l.landing() && l.x == 1.0 && l.face == 1.0);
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
