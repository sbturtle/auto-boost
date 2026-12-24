//! 수조와 거기에 뜬 캐릭터. 창(view)과 작은 위젯(widget)이 같은 물을 크기만 달리해 그린다. 상태(App)는 읽기만 한다.

use super::water::Water;
use super::*;
use crate::gfx::{alpha, mix, rect, Color, Gfx, Path, Rect};
use crate::pet::{self, Pose};

/// 수조가 놓이는 자리
pub struct Tank {
    pub area: Rect,
    /// 모서리의 둥근 정도
    pub round: f32,
    /// 사용률 100% 와 0% 의 높이
    pub full: f32,
    pub zero: f32,
    /// 물결의 크기
    pub scale: f32,
}

/// 수조의 색. 켜고 끌 때 회색과 파란색 사이를 오간다.
struct Pool {
    air: (Color, Color),
    water: (Color, Color),
    over: (Color, Color),
}

impl Tank {
    pub const fn y(&self, percent: f32) -> f32 {
        self.zero - (self.zero - self.full) * percent / 100.0
    }

    pub fn bottom(&self) -> f32 {
        self.area.y + self.area.h
    }

    /// 가로 자리 `x` 에서 앞쪽 물결의 높이
    pub fn surface(&self, water: &Water, x: f32) -> f32 {
        self.y(water.level) + water.wave(x / self.scale, false) * self.scale
    }

    /// 그 자리에서 물결이 기운 만큼(라디안)
    pub fn slope(&self, water: &Water, x: f32) -> f32 {
        ((self.surface(water, x + 9.0) - self.surface(water, x - 9.0)) / 18.0).atan()
    }

    /// 물결 한 겹의 표면
    fn crest(&self, water: &Water, back: bool) -> Vec<(f32, f32)> {
        let (top, step) = (self.y(water.level), 4.0 * self.scale);
        let count = (self.area.w / step).ceil() as usize;
        let x = (0..=count).map(|i| i as f32 * step);
        x.map(|x| (x, top + water.wave(x / self.scale, back) * self.scale)).collect()
    }

    /// 물결의 표면에서 `to` 까지 채운 모양. 둥근 모서리 밖으로는 나가지 않는다.
    fn fill(&self, g: &Gfx, crest: &[(f32, f32)], to: &[(f32, f32)]) -> Result<Path> {
        self.cut(g, g.path(&[crest, to].concat(), true)?)
    }

    fn cut(&self, g: &Gfx, p: Path) -> Result<Path> {
        if self.round > 0.0 {
            g.both(&p, &g.rounded(self.area, self.round)?)
        } else {
            Ok(p)
        }
    }
}

impl App {
    fn pool(&self) -> Pool {
        let (t, lit) = (&self.theme, self.knobs[0]);
        let two = |off: (Color, Color), on: (Color, Color)| (mix(off.0, on.0, lit), mix(off.1, on.1, lit));
        Pool {
            air: two(t.air_off, t.air),
            water: two(t.water_off, t.water),
            over: two((t.water_off.0, t.water_off.0), t.over),
        }
    }

    /// 물 밖 글자 색
    pub fn dry(&self) -> Color {
        mix(self.theme.dry_off, self.theme.dry, self.knobs[0])
    }

    /// 사용률의 높이와 기준선의 높이. 색은 움직이는 중인 물 높이가 아니라 도착할 높이에 맞춘다.
    /// 그래야 물결만 움직일 때 나머지를 그대로 둘 수 있다.
    pub fn marks(&self, tank: &Tank) -> (f32, f32) {
        (tank.y(self.mem.percent as f32), tank.y(self.s.rules.threshold as f32))
    }

    /// 하늘과, 뒤에 비치는 물결
    pub fn draw_sky(&self, g: &Gfx, tank: &Tank, water: &Water) -> Result<()> {
        let (p, (top, line), a) = (self.pool(), self.marks(tank), tank.area);
        // 앞쪽 물에 가려지는 곳은 비워 둔다. 채우면 위젯의 둥근 모서리에 하늘색이 비친다.
        let low = tank.bottom().min(tank.y(water.level) + water.reach() * tank.scale + 4.0);
        let sky = tank.cut(g, g.rounded(rect(a.x, a.y, a.w, low - a.y), 0.0)?)?;
        g.pour(&sky, &[(a.y, p.air.0), (tank.bottom(), p.air.1)])?;
        let back = tank.fill(g, &tank.crest(water, true), &[(a.w + 4.0, low), (0.0, low)])?;
        g.fill_path(&back, alpha(if top < line { p.over.0 } else { p.water.0 }, 0.4));
        Ok(())
    }

    /// 앞쪽 물. 글자를 물에 잠긴 만큼만 희게 하는 데 쓰도록 물의 모양을 돌려준다.
    pub fn draw_water(&self, g: &Gfx, tank: &Tank, water: &Water) -> Result<Path> {
        let (p, (top, line), low) = (self.pool(), self.marks(tank), tank.bottom());
        let crest = tank.crest(water, false);
        let front = tank.fill(g, &crest, &[(tank.area.w + 4.0, low + 4.0), (0.0, low + 4.0)])?;
        if top < line {
            g.pour(&front, &[(top - 6.0, p.over.0), (line, p.over.1), (line, p.water.0), (low, p.water.1)])?;
        } else {
            g.pour(&front, &[(top - 6.0, p.water.0), (low, p.water.1)])?;
        }
        // 표면을 따라 반짝이는 선
        let upper: Vec<_> = crest.iter().map(|&(x, y)| (x, y - 0.75)).collect();
        let lower: Vec<_> = crest.iter().rev().map(|&(x, y)| (x, y + 0.75)).collect();
        g.fill_path(&tank.fill(g, &upper, &lower)?, alpha(WHITE, 0.35));
        Ok(front)
    }

    /// 물에 뜬 캐릭터와 거기서 튀는 물. 물이 캐릭터를 가리도록 앞쪽 물보다 먼저 그린다.
    pub fn draw_swimmer(&self, g: &Gfx, tank: &Tank, water: &Water, actor: &Actor, (x, size): (f32, f32)) {
        let base = (x, tank.surface(water, x));
        let pose = actor.pose(self.watch.is_some());
        pet::draw(g, self.look(), base, tank.slope(water, x), (size, size), &pose);
        actor.draw_spray(g, base, size);
    }
}

/// 캐릭터 둘레에 이는 물결
pub fn draw_ripples(g: &Gfx, tank: &Tank, water: &Water, (x, size): (f32, f32), pose: &Pose) {
    let x = x + pose.x * size;
    for (i, r) in [15.0, 21.0].into_iter().enumerate().filter(|_| pose.ripple > 0.0) {
        let (i, y) = (i as f32, tank.surface(water, x));
        let half = r * size * (1.0 + 0.06 * (water.rise * 2.0 + i).sin());
        let dip = |t: f32| (x + half * t, y + size * (1.1 + i * 2.6 + 1.55 * (1.0 - t * t)));
        let ring: Vec<_> = (-4..=4).map(|k| dip(k as f32 / 4.0)).collect();
        if let Ok(p) = g.path(&ring, false) {
            g.trace(&p, 0.75 * size, alpha(WHITE, 0.42 * pose.ripple));
        }
    }
}
