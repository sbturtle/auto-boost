//! 수조의 물. 높이와 물결의 움직임만 다룬다. 창(view)과 위젯(widget)이 하나씩 가지고 각자 그린다.

/// 물결을 얼마나 움직일지
#[derive(Clone, Copy, PartialEq)]
pub enum Stir {
    Still,
    Calm,
    Rough,
}

pub struct Water {
    /// 화면에 보이는 높이(%). 실제 사용률을 따라 천천히 움직인다.
    pub level: f32,
    /// 물결의 크기(평소 1)와 흐르는 빠르기
    swell: f32,
    flow: f32,
    /// 물결이 흘러온 거리
    phase: f32,
    /// 기포가 올라온 거리
    pub rise: f32,
}

impl Water {
    pub fn at(level: f32) -> Self {
        Water { level, swell: 1.0, flow: 0.0, phase: 0.0, rise: 0.0 }
    }

    /// 움직임 없이 제자리에 둔다
    pub fn settle(&mut self, level: f32) {
        (self.level, self.swell, self.flow) = (level, 1.0, 0.0);
    }

    /// 바닥에서부터 다시 차오르게 한다
    pub fn refill(&mut self) {
        (self.level, self.swell, self.flow) = (0.0, 2.6, 4.0);
    }

    /// `dt` 초만큼 움직이고 다음 장면까지 쉴 시간(ms)을 돌려준다. 다 멈췄으면 None.
    pub fn step(&mut self, dt: f32, level: f32, stir: Stir) -> Option<u32> {
        let (swell, flow) = match stir {
            Stir::Still => (1.0, 0.0),
            Stir::Calm => (1.0, CALM),
            Stir::Rough => (2.6, 5.0),
        };
        let mut moving = near(&mut self.level, level, 5.0 * dt, 0.05);
        moving |= near(&mut self.swell, swell, 2.0 * dt, 0.02);
        moving |= near(&mut self.flow, flow, 2.0 * dt, 0.02);
        self.phase += self.flow * dt;
        self.rise += (self.flow - CALM).max(0.0) * dt;
        if self.bubbling() || (self.level - level).abs() > 1.0 {
            Some(15)
        } else {
            (moving || self.flow > 0.0).then_some(33)
        }
    }

    /// 기포는 물결이 거셀 때만 올라온다. 잔잔할 때는 물 표면만 다시 그리면 되도록.
    pub fn bubbling(&self) -> bool {
        self.flow > CALM
    }

    /// 물결이 오르내리는 폭
    pub fn reach(&self) -> f32 {
        self.swell * 3.2 * 1.8
    }

    /// 가로 자리 `x` 에서 물결의 높낮이. `back` 은 뒤에 비치는 물결이다.
    pub fn wave(&self, x: f32, back: bool) -> f32 {
        let (size, p) = (self.swell * 3.2, self.phase);
        if back {
            (x * 0.0165 - p * 0.8 + 2.4).sin() * size * 1.3 + (x * 0.031 + p * 0.6).sin() * size * 0.5 - 4.0
        } else {
            (x * 0.0185 + p).sin() * size + (x * 0.037 - p * 1.4 + 1.0).sin() * size * 0.45
        }
    }
}

/// 평소 물결이 흐르는 빠르기
const CALM: f32 = 0.9;

/// 남은 거리의 일정 비율씩 다가간다. 도착했으면 false.
pub fn near(v: &mut f32, goal: f32, pace: f32, close: f32) -> bool {
    let d = goal - *v;
    *v = if d.abs() < close { goal } else { *v + d * (1.0 - (-pace).exp()) };
    *v != goal
}
