//! 언제 확인하고, 언제 늦추고, 언제 끌지 정하는 규칙. 화면·Windows API 와 무관한 순수 로직.
//!
//! 시각은 모두 "PC 가 깨어 있던 시간"(ms)이다. 절전 중인 밤 시간이 "잠잠했던 시간"으로
//! 계산돼 아침에 바로 꺼지는 일이 없도록 하기 위해서다.

/// 1분의 길이(ms). 자동 시험에서는 1초로 줄인다.
pub const MINUTE: u64 = if cfg!(feature = "test-hooks") { 1_000 } else { 60_000 };

/// 설정을 바꾸는 동안에는 확인을 미루고, 손을 뗀 뒤 이만큼 지나면 확인한다.
pub const SETTLE: u64 = 3_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rules {
    /// 이 값(%)을 넘으면 부스트
    pub threshold: u32,
    /// 평소 확인 간격(분)
    pub every: u32,
    /// 한동안 안 넘으면 확인을 늦출지
    pub slow_on: bool,
    pub slow_after: u32,
    pub slow_every: u32,
    /// 그래도 안 넘으면 끌지. `slow_on` 이면 늦춘 시점부터 센다.
    pub stop_on: bool,
    pub stop_after: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { threshold: 80, every: 5, slow_on: true, slow_after: 30, slow_every: 10, stop_on: true, stop_after: 30 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Threshold,
    Every,
    SlowAfter,
    SlowEvery,
    StopAfter,
}

impl Rules {
    pub fn get(&self, f: Field) -> u32 {
        match f {
            Field::Threshold => self.threshold,
            Field::Every => self.every,
            Field::SlowAfter => self.slow_after,
            Field::SlowEvery => self.slow_every,
            Field::StopAfter => self.stop_after,
        }
    }

    pub fn range(&self, f: Field) -> (u32, u32) {
        match f {
            Field::Threshold => (50, 95),
            Field::Every => (1, 120),
            Field::SlowAfter | Field::StopAfter => (1, 600),
            // 늦춘 간격이 평소보다 짧으면 말이 안 되므로 평소 간격까지만 내려간다
            Field::SlowEvery => (self.every, 240),
        }
    }

    pub fn set(&mut self, f: Field, v: u32) {
        let (lo, hi) = self.range(f);
        let v = v.clamp(lo, hi);
        match f {
            Field::Threshold => self.threshold = v,
            Field::Every => {
                self.every = v;
                self.slow_every = self.slow_every.max(v);
            }
            Field::SlowAfter => self.slow_after = v,
            Field::SlowEvery => self.slow_every = v,
            Field::StopAfter => self.stop_after = v,
        }
    }

    /// −/+ 를 눌렀을 때의 다음 값. 분은 10 까지 1, 60 까지 5, 그 뒤 10 단위로 움직인다.
    pub fn step(&self, f: Field, up: bool) -> u32 {
        let v = self.get(f);
        let next = if f == Field::Threshold {
            if up {
                v + 1
            } else {
                v - 1
            }
        } else if up {
            match v {
                0..=9 => v + 1,
                10..=59 => (v / 5 + 1) * 5,
                _ => (v / 10 + 1) * 10,
            }
        } else {
            match v {
                0..=10 => v.saturating_sub(1),
                11..=60 => (v - 1) / 5 * 5,
                _ => (v - 1) / 10 * 10,
            }
        };
        let (lo, hi) = self.range(f);
        next.clamp(lo, hi)
    }

    fn slow_at(&self) -> Option<u64> {
        self.slow_on.then(|| self.slow_after as u64 * MINUTE)
    }

    fn stop_at(&self) -> Option<u64> {
        self.stop_on.then(|| self.slow_at().unwrap_or(0) + self.stop_after as u64 * MINUTE)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Boost,
    Quiet,
    Stop,
}

/// 켜져 있는 동안의 상태
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    /// 기준을 넘지 않기 시작한 시각
    quiet_since: u64,
    last_check: Option<u64>,
    pub next: u64,
}

impl Watch {
    /// 켜는 즉시 한 번 확인한다.
    pub fn start(now: u64) -> Self {
        Watch { quiet_since: now, last_check: None, next: now }
    }

    pub fn check(&mut self, now: u64, used: f64, r: &Rules) -> Verdict {
        self.last_check = Some(now);
        let high = used > r.threshold as f64;
        if high {
            self.quiet_since = now;
        } else if r.stop_at().is_some_and(|t| now - self.quiet_since >= t) {
            return Verdict::Stop;
        }

        let every = if self.is_slow(now, r) { r.slow_every } else { r.every };
        self.next = now + every as u64 * MINUTE;
        // 늦추는 시각·끄는 시각을 지나치지 않게 맞춘다
        for edge in [r.slow_at(), r.stop_at()].into_iter().flatten() {
            let edge = self.quiet_since + edge;
            if now < edge {
                self.next = self.next.min(edge);
            }
        }
        if high {
            Verdict::Boost
        } else {
            Verdict::Quiet
        }
    }

    /// 아직 부스트하는 중이면 이번 확인은 건너뛴다. 끝나자마자 또 부스트하지 않기 위해서다.
    pub fn skip(&mut self, now: u64, r: &Rules) {
        self.next = now + r.every as u64 * MINUTE;
    }

    pub fn is_slow(&self, now: u64, r: &Rules) -> bool {
        r.slow_at().is_some_and(|t| now - self.quiet_since >= t)
    }

    /// 화면에 보여 줄 진행 정도. 0 은 평소, 1 은 늦춘 뒤, 2 는 꺼지는 때이고 소수는 그 사이를 지나온 비율이다.
    pub fn stage(&self, now: u64, r: &Rules) -> f32 {
        let quiet = now.saturating_sub(self.quiet_since) as f32;
        let part = |from: u64, to: u64| ((quiet - from as f32) / (to - from).max(1) as f32).clamp(0.0, 1.0);
        match (r.slow_at(), r.stop_at()) {
            (Some(slow), _) if quiet < slow as f32 => part(0, slow),
            (Some(slow), Some(stop)) => 1.0 + part(slow, stop),
            (Some(_), None) => 1.0,
            (None, Some(stop)) => 2.0 * part(0, stop),
            (None, None) => 0.0,
        }
    }

    /// 설정을 바꾸면 잠잠했던 시간을 새로 센다. 기준을 바꿨으면 곧바로 다시 확인한다.
    pub fn retune(&mut self, now: u64, r: &Rules, check_soon: bool) {
        self.quiet_since = now;
        let planned = match self.last_check {
            Some(t) if !check_soon => t + r.every as u64 * MINUTE,
            _ => now,
        };
        self.next = planned.max(now + SETTLE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_follows_the_quiet_time() {
        let at = |min: u64, r: Rules| Watch::start(0).stage(min * MINUTE, &r);
        let r = Rules::default();
        assert_eq!([at(0, r), at(15, r), at(30, r), at(45, r), at(60, r), at(99, r)], [0.0, 0.5, 1.0, 1.5, 2.0, 2.0]);
        // 끄기를 안 쓰면 늦춘 자리에, 둘 다 안 쓰면 처음 자리에 머문다
        assert_eq!(at(99, Rules { stop_on: false, ..r }), 1.0);
        assert_eq!(at(99, Rules { stop_on: false, slow_on: false, ..r }), 0.0);
        // 늦추기를 안 쓰면 끄기까지 한 번에 간다
        assert_eq!(at(15, Rules { slow_on: false, ..r }), 1.0);
    }

    /// 메모리 사용률을 시간의 함수로 주고, 확인이 일어난 시각(분)과 판정을 모은다.
    fn run(r: Rules, limit_min: u64, used: impl Fn(u64) -> f64) -> Vec<(u64, Verdict)> {
        let mut w = Watch::start(0);
        let mut out = vec![];
        while w.next <= limit_min * MINUTE {
            let now = w.next;
            let v = w.check(now, used(now / MINUTE), &r);
            out.push((now / MINUTE, v));
            if v == Verdict::Stop {
                break;
            }
            assert!(w.next > now, "다음 확인은 항상 미래여야 한다");
        }
        out
    }
    fn times(v: &[(u64, Verdict)]) -> Vec<u64> {
        v.iter().map(|x| x.0).collect()
    }

    #[test]
    fn 원래_요청한_규칙_그대로_움직인다() {
        // 30분 동안 5분마다 → 그 뒤 30분 동안 10분마다 → 멈춤
        let v = run(Rules::default(), 600, |_| 70.0);
        assert_eq!(times(&v), [0, 5, 10, 15, 20, 25, 30, 40, 50, 60]);
        assert!(v[..9].iter().all(|x| x.1 == Verdict::Quiet));
        assert_eq!(v[9].1, Verdict::Stop);
    }

    #[test]
    fn 중간에_넘으면_부스트하고_5분_간격부터_다시_센다() {
        let v = run(Rules::default(), 600, |m| if m == 40 { 85.0 } else { 70.0 });
        assert_eq!(times(&v), [0, 5, 10, 15, 20, 25, 30, 40, 45, 50, 55, 60, 65, 70, 80, 90, 100]);
        assert_eq!(v[7], (40, Verdict::Boost));
        assert_eq!(v.iter().filter(|x| x.1 == Verdict::Boost).count(), 1);
        assert_eq!(v.last().unwrap().1, Verdict::Stop);
    }

    #[test]
    fn 계속_높으면_매번_부스트하고_꺼지지_않는다() {
        let v = run(Rules::default(), 300, |_| 90.0);
        assert_eq!(v.len(), 61);
        assert!(v.iter().all(|x| x.1 == Verdict::Boost));
    }

    #[test]
    fn 기준과_같으면_부스트하지_않는다() {
        let r = Rules::default();
        assert_eq!(Watch::start(0).check(0, 80.0, &r), Verdict::Quiet);
        assert_eq!(Watch::start(0).check(0, 80.01, &r), Verdict::Boost);
    }

    #[test]
    fn 자동으로_끄기를_끄면_계속_돈다() {
        let r = Rules { stop_on: false, ..Rules::default() };
        let v = run(r, 1440, |_| 50.0);
        assert!(v.iter().all(|x| x.1 == Verdict::Quiet));
        assert_eq!(v.last().unwrap().0, 1440);
        assert_eq!(&times(&v)[6..10], [30, 40, 50, 60]);
    }

    #[test]
    fn 늦추기를_끄면_같은_간격으로_돌다_꺼진다() {
        let r = Rules { slow_on: false, ..Rules::default() };
        assert_eq!(times(&run(r, 600, |_| 50.0)), [0, 5, 10, 15, 20, 25, 30]);
        let r = Rules { slow_on: false, stop_on: false, ..Rules::default() };
        assert_eq!(times(&run(r, 20, |_| 50.0)), [0, 5, 10, 15, 20]);
    }

    #[test]
    fn 간격이_딱_나눠떨어지지_않아도_경계를_지나치지_않는다() {
        let r = Rules { every: 7, slow_after: 30, slow_every: 20, stop_after: 30, ..Rules::default() };
        assert_eq!(times(&run(r, 600, |_| 50.0)), [0, 7, 14, 21, 28, 30, 50, 60]);
    }

    #[test]
    fn 설정을_바꾸면_새로_세고_바로_꺼지지_않는다() {
        let r = Rules::default();
        let mut w = Watch::start(0);
        for t in [0, 5, 10, 15, 20, 25, 30, 40, 50] {
            w.check(t * MINUTE, 50.0, &r);
        }
        let now = 55 * MINUTE;
        assert!(w.is_slow(now, &r));
        // 시간 설정을 바꿈: 마지막 확인(50분)에서 5분 뒤 = 지금이므로 잠깐 뒤 확인
        w.retune(now, &r, false);
        assert_eq!(w.next, now + SETTLE);
        assert!(!w.is_slow(now, &r));
        assert_eq!(w.check(60 * MINUTE, 50.0, &r), Verdict::Quiet, "원래라면 60분에 꺼질 차례였다");
        // 기준을 바꿈: 곧바로 확인
        w.retune(61 * MINUTE, &r, true);
        assert_eq!(w.next, 61 * MINUTE + SETTLE);
        // 간격을 늘림: 마지막 확인 시각부터 다시 계산
        let r2 = Rules { every: 20, ..r };
        w.retune(62 * MINUTE, &r2, false);
        assert_eq!(w.next, 80 * MINUTE);
    }

    #[test]
    fn 값은_범위를_벗어나지_않고_늦춘_간격은_평소보다_짧아지지_않는다() {
        let mut r = Rules::default();
        r.set(Field::Threshold, 999);
        assert_eq!(r.threshold, 95);
        r.set(Field::Threshold, 0);
        assert_eq!(r.threshold, 50);
        r.set(Field::Every, 15);
        assert_eq!((r.every, r.slow_every), (15, 15));
        r.set(Field::SlowEvery, 3);
        assert_eq!(r.slow_every, 15);
        r.set(Field::Every, 0);
        assert_eq!(r.every, 1);
    }

    #[test]
    fn 단추는_딱_떨어지는_값으로_움직인다() {
        let at = |v| Rules { slow_after: v, ..Rules::default() };
        let up = |v| at(v).step(Field::SlowAfter, true);
        let down = |v| at(v).step(Field::SlowAfter, false);
        assert_eq!([up(1), up(9), up(10), up(13), up(55), up(60), up(600)], [2, 10, 15, 15, 60, 70, 600]);
        assert_eq!(
            [down(1), down(2), down(10), down(11), down(15), down(60), down(65), down(70)],
            [1, 1, 9, 10, 10, 55, 60, 60]
        );
        let r = Rules { threshold: 95, ..Rules::default() };
        assert_eq!((r.step(Field::Threshold, true), r.step(Field::Threshold, false)), (95, 94));
        // 늦춘 간격은 평소 간격 아래로 내려가지 않는다
        assert_eq!(Rules { every: 10, slow_every: 10, ..Rules::default() }.step(Field::SlowEvery, false), 10);
    }

    #[test]
    fn 부스트하는_중에_돌아온_확인은_건너뛴다() {
        let r = Rules { every: 1, ..Rules::default() };
        let mut w = Watch::start(0);
        assert_eq!(w.check(0, 90.0, &r), Verdict::Boost);
        w.skip(MINUTE, &r);
        assert_eq!(w.next, 2 * MINUTE);
    }
}
