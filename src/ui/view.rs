//! 화면 배치와 그리기. 상태(App)는 읽기만 한다.
//!
//! 위쪽은 메모리를 물 높이로 보여 주는 수조, 아래쪽은 설정을 담은 판이다. 앱 기록(`page.rs`)을 열면 판의 내용이 바뀐다.

use super::page::chevron;
use super::*;
use crate::gfx::{alpha, mix, rect, rgb, Align, Color, Font, Gfx, Path, Rect};

// ---------------------------------------------------------------- 배치 (배율 100% 기준)

pub const W: f32 = 392.0;
pub const H: f32 = 720.0;
const L: f32 = 24.0;
const R: f32 = W - 24.0;

/// 설정 판의 윗변. 사용률 0% 의 물 높이이기도 하다.
const SHEET: f32 = 262.0;
const CURVE: f32 = 24.0;
/// 물결이 움직일 때 다시 그려야 하는 곳의 아래쪽 끝
pub const TANK_END: f32 = SHEET + CURVE;
const TANK: Tank = Tank { area: rect(0.0, 0.0, W, TANK_END), round: 0.0, full: 54.0, zero: SHEET, scale: 1.0 };

const ROW: f32 = 44.0;
const TIMER: f32 = 350.0;
const NODE: f32 = L + 8.0;
const CHIP_X: f32 = L + 30.0;
const CHIP_W: f32 = 56.0;
/// "동안 안 넘으면" 이 들어가는 두 값 사이
const BETWEEN: f32 = 102.0;
const OPTIONS: Rect = rect(16.0, 498.0, W - 32.0, 186.0);

/// 사용률 1% 의 높이
pub const PERCENT: f32 = (TANK.zero - TANK.full) / 100.0;

fn level_y(percent: f32) -> f32 {
    TANK.y(percent)
}

fn row_mid(i: usize) -> f32 {
    TIMER + ROW * (i as f32 + 0.5)
}

/// 값을 누르면 뜨는 조절 판. 값이 있던 자리에서 커지듯 나타나고 창 밖으로 나가지 않는다.
pub fn pop_at(chip: Rect) -> Rect {
    let (w, h) = (164.0, 52.0);
    let (x, y) = chip.mid();
    rect((x - w / 2.0).clamp(12.0, W - 12.0 - w), y - h / 2.0, w, h)
}

impl App {
    pub fn area(&self, c: Ctl) -> Rect {
        let chip = |x: f32, i: usize| rect(x, row_mid(i) - 15.0, CHIP_W, 30.0);
        let switch = |y: f32, right: f32| rect(right - 44.0, y - 13.0, 44.0, 26.0);
        let pop = self.edit.as_ref().map_or(rect(0.0, 0.0, 0.0, 0.0), |e| e.at);
        match c {
            Ctl::Minimize => rect(W - 88.0, 0.0, 44.0, 36.0),
            Ctl::Close => rect(W - 44.0, 0.0, 44.0, 36.0),
            Ctl::Power => rect(R - 92.0, 182.0, 92.0, 44.0),
            Ctl::Records if self.sheet == Sheet::Settings => rect(R - 150.0, 232.0, 56.0, 24.0),
            Ctl::Records => rect(R - 92.0, 230.0, 92.0, 26.0),
            Ctl::Servers => rect(R - 89.0, 232.0, 42.0, 24.0),
            Ctl::Clean => rect(R - 42.0, 232.0, 42.0, 24.0),
            Ctl::Visit(_) | Ctl::Halt(_) => self.servers_area(c),
            Ctl::Sweep | Ctl::Pick(_) | Ctl::Tidy | Ctl::Startup | Ctl::Storage => self.clean_area(c),
            Ctl::Value(Field::Threshold) => rect(R - 152.0, level_y(self.s.rules.threshold as f32) - 16.0, 152.0, 32.0),
            Ctl::Value(Field::Every) => chip(CHIP_X, 0),
            Ctl::Value(Field::SlowAfter) => chip(CHIP_X, 1),
            Ctl::Value(Field::SlowEvery) => chip(CHIP_X + CHIP_W + BETWEEN, 1),
            Ctl::Value(Field::StopAfter) => chip(CHIP_X, 2),
            Ctl::Slow => switch(row_mid(1), R),
            Ctl::Stop => switch(row_mid(2), R),
            Ctl::Now => rect(R - 116.0, 286.0, 116.0, 42.0),
            Ctl::Quiet => rect(OPTIONS.x + OPTIONS.w - 190.0, OPTIONS.y + 12.0, 76.0, 34.0),
            Ctl::Manager => rect(OPTIONS.x + OPTIONS.w - 114.0, OPTIONS.y + 12.0, 102.0, 34.0),
            Ctl::Widget if self.sheet == Sheet::Looks => self.looks_area(c),
            Ctl::Widget => switch(OPTIONS.y + 80.0, OPTIONS.x + OPTIONS.w - 16.0),
            Ctl::Looks => rect(OPTIONS.x + OPTIONS.w - 136.0, OPTIONS.y + 66.0, 64.0, 28.0),
            Ctl::Pet(_) | Ctl::Tint(_) | Ctl::Size(_) => self.looks_area(c),
            Ctl::Autostart => switch(OPTIONS.y + 120.0, OPTIONS.x + OPTIONS.w - 16.0),
            Ctl::Update => switch(OPTIONS.y + 160.0, OPTIONS.x + OPTIONS.w - 16.0),
            Ctl::Entry => pop,
            Ctl::Minus => rect(pop.x + 7.0, pop.y + 7.0, 38.0, 38.0),
            Ctl::Plus => rect(pop.x + pop.w - 45.0, pop.y + 7.0, 38.0, 38.0),
            c => self.page_area(c),
        }
    }

    /// 기준선은 손잡이뿐 아니라 선을 따라 어디를 잡아도 움직인다
    pub fn on_line(&self, x: f32, y: f32) -> bool {
        (L..R).contains(&x) && (y - level_y(self.s.rules.threshold as f32)).abs() < 9.0
    }

    pub fn in_tank(&self, y: f32) -> bool {
        y < SHEET
    }
}

// ---------------------------------------------------------------- 색

/// 짝으로 된 색은 (위, 아래)다.
pub struct Theme {
    pub sheet: Color,
    pub panel: Color,
    pub text: Color,
    pub sub: Color,
    pub off: Color,
    pub track: Color,
    /// 고르는 칸이 놓이는 오목한 바탕
    pub well: Color,
    pub chip: Color,
    pub chip_hot: Color,
    pub chip_off: Color,
    pub blue: Color,
    pub blue_text: Color,
    /// 바탕 위에 떠 있는 것(조절 판, 고른 칸)
    pub float: Color,
    pub pressed: Color,
    pub bad: Color,
    pub air: (Color, Color),
    pub air_off: (Color, Color),
    pub water: (Color, Color),
    pub water_off: (Color, Color),
    /// 기준선을 넘어온 물
    pub over: (Color, Color),
    /// 물 밖 글자
    pub dry: Color,
    pub dry_off: Color,
}

pub const WHITE: Color = rgb(0xFFFFFF);

impl Theme {
    pub fn load() -> Self {
        if sys::dark_mode() {
            Theme {
                sheet: rgb(0x1A1C21),
                panel: rgb(0x23262D),
                text: rgb(0xF2F4F7),
                sub: rgb(0x9BA4B1),
                off: rgb(0x596271),
                track: rgb(0x3A404B),
                well: rgb(0x15171B),
                chip: rgb(0x1E3557),
                chip_hot: rgb(0x26446F),
                chip_off: rgb(0x282C34),
                blue: rgb(0x3D8BFA),
                blue_text: rgb(0x8ABDFF),
                float: rgb(0x343A45),
                pressed: rgb(0x454D5B),
                bad: rgb(0xFF8F87),
                air: (rgb(0x101B30), rgb(0x182947)),
                air_off: (rgb(0x15171C), rgb(0x20242B)),
                water: (rgb(0x3E8EFA), rgb(0x1A55CB)),
                water_off: (rgb(0x555E6C), rgb(0x3B424E)),
                over: (rgb(0xFF9A6C), rgb(0xF0653F)),
                dry: rgb(0xCFE1FF),
                dry_off: rgb(0xC3CAD4),
            }
        } else {
            Theme {
                sheet: rgb(0xFFFFFF),
                panel: rgb(0xF4F6F9),
                text: rgb(0x191F28),
                sub: rgb(0x6B7684),
                off: rgb(0xB0B8C1),
                track: rgb(0xD9DEE5),
                well: rgb(0xE6EAEF),
                chip: rgb(0xE8F2FF),
                chip_hot: rgb(0xD3E6FF),
                chip_off: rgb(0xF2F4F6),
                blue: rgb(0x2F7CF6),
                blue_text: rgb(0x1B64DA),
                float: rgb(0xFFFFFF),
                pressed: rgb(0xE3E8EE),
                bad: rgb(0xD93A2B),
                air: (rgb(0xEDF5FF), rgb(0xD6E8FF)),
                air_off: (rgb(0xF3F5F7), rgb(0xE2E6EB)),
                water: (rgb(0x4C9BFF), rgb(0x1F66E8)),
                water_off: (rgb(0xA3AEBC), rgb(0x76828F)),
                over: (rgb(0xFF9966), rgb(0xF4633A)),
                dry: rgb(0x1D4585),
                dry_off: rgb(0x4E5968),
            }
        }
    }
}

// ---------------------------------------------------------------- 수조

/// 수조가 놓이는 자리. 창과 위젯이 같은 물을 크기만 달리해 그린다.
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

    fn bottom(&self) -> f32 {
        self.area.y + self.area.h
    }

    /// 물결 한 겹의 표면
    fn crest(&self, water: &Water, back: bool) -> Vec<(f32, f32)> {
        let (top, step) = (self.y(water.level), 4.0 * self.scale);
        let count = (self.area.w / step) as usize + 1;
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
}

// ---------------------------------------------------------------- 그리기

impl App {
    pub fn draw(&self, g: &Gfx) -> Result<()> {
        if g.sees(rect(0.0, 0.0, W, TANK_END)) {
            self.draw_tank(g)?;
        }
        g.fill(rect(0.0, SHEET, W, H - SHEET + CURVE), CURVE, self.theme.sheet);
        if g.sees(rect(0.0, TANK_END, W, H - TANK_END)) {
            match self.sheet {
                Sheet::Settings => {
                    self.draw_now(g);
                    self.draw_timer(g);
                    self.draw_options(g);
                }
                Sheet::Records => self.draw_page(g),
                Sheet::Looks => self.draw_looks(g),
                Sheet::Servers => self.draw_servers(g),
                Sheet::Clean => self.draw_clean(g),
            }
        }
        if let (true, None, Some(c)) = (self.ring, &self.edit, self.focus) {
            let a = self.area(c).grow(3.0);
            let color = if a.y < SHEET { WHITE } else { self.theme.blue };
            g.frame(a, (a.h / 2.0).min(14.0), 2.0, color);
        }
        self.draw_pop(g);
        Ok(())
    }

    // --- 수조 ---

    /// 물결이 오르내리는 높이의 위아래 끝. 흐르기만 할 때는 여기만 다시 그린다.
    pub fn waves(&self) -> (f32, f32) {
        let (y, size) = (level_y(self.water.level), self.water.reach());
        (y - size - 6.0, y + size + 2.0)
    }

    fn draw_tank(&self, g: &Gfx) -> Result<()> {
        self.draw_sky(g, &TANK, &self.water)?;
        let front = self.draw_water(g, &TANK, &self.water)?;
        // 같은 글자를 물 밖 색으로 한 번, 물속 색으로 한 번 그려서 물에 잠긴 만큼만 흰색이 되게 한다
        self.draw_labels(g, self.dry(), 0.75);
        g.inside(&front, || {
            self.draw_bubbles(g, level_y(self.mem.percent as f32));
            self.draw_labels(g, WHITE, 0.9);
            Ok(())
        })?;

        self.draw_handle(g);
        self.draw_power(g);
        Ok(())
    }

    /// 바닥에서 올라와 표면에 닿을 때쯤 사라지는 기포
    fn draw_bubbles(&self, g: &Gfx, top: f32) {
        // 가로 자리, 처음 높이(0=바닥, 1=표면), 크기, 빠르기
        const BUBBLES: [(f32, f32, f32, f32); 9] = [
            (166.0, 0.30, 5.0, 0.050),
            (188.0, 0.62, 3.0, 0.075),
            (226.0, 0.16, 8.0, 0.035),
            (250.0, 0.52, 4.0, 0.060),
            (262.0, 0.78, 2.5, 0.085),
            (318.0, 0.70, 6.0, 0.045),
            (342.0, 0.40, 3.0, 0.070),
            (118.0, 0.74, 4.0, 0.055),
            (56.0, 0.60, 2.5, 0.080),
        ];
        for (x, start, size, speed) in BUBBLES {
            let up = (start + self.water.rise * speed).fract();
            let y = TANK_END + (top - TANK_END) * up;
            let sway = (self.water.rise * 1.7 + x).sin() * 2.0;
            let fade = (up * 6.0).min((1.0 - up) * 4.0).min(1.0);
            g.dot((x + sway, y), size, alpha(WHITE, 0.13 * fade));
        }
    }

    fn draw_labels(&self, g: &Gfx, ink: Color, soft: f32) {
        let soft = alpha(ink, soft);
        bolt(g, (L + 6.0, 19.0), 15.0, ink);
        g.text("자동 부스트", rect(L + 17.0, 8.0, 160.0, 22.0), Font::Label, Align::Left, ink);
        for c in [Ctl::Minimize, Ctl::Close] {
            let a = self.area(c);
            if self.hover == Some(c) {
                g.fill(a.grow(-4.0), 8.0, alpha(ink, if self.down == Some(c) { 0.24 } else { 0.14 }));
            }
            let (x, y) = a.mid();
            if c == Ctl::Minimize {
                g.line((x - 4.5, y), (x + 4.5, y), 1.4, ink);
            } else {
                g.line((x - 4.2, y - 4.2), (x + 4.2, y + 4.2), 1.4, ink);
                g.line((x - 4.2, y + 4.2), (x + 4.2, y - 4.2), 1.4, ink);
            }
        }

        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        let n = format!("{:.0}", self.mem.percent);
        g.text(&n, rect(L - 2.0, 127.0, 200.0, 110.0), Font::Huge, Align::Left, ink);
        let x = L + g.width(&n, Font::Huge) + 3.0;
        g.text("%", rect(x, 180.0, 50.0, 40.0), Font::Unit, Align::Left, ink);
        // 기준선이 낮으면 숫자를 지나지 않고 그 옆에서 시작한다
        let a = self.area(Ctl::Value(Field::Threshold));
        let y = a.mid().1;
        g.dots((if y > 144.0 { x + 6.0 } else { L + 1.0 }, y), (a.x - 8.0, y), 2.0, soft);

        let used = format!("{:.1}GB 중 {:.1}GB 사용 중", gb(self.mem.total), gb(self.mem.used));
        g.text(&used, rect(L, 217.0, 240.0, 20.0), Font::Label, Align::Left, soft);
        let cpu = self.cpu.percent.map_or("…".into(), |p| format!("{p:.0}%"));
        let temp = self.clean.survey.map_or("재는 중…".into(), |s| size(s.temp));
        g.text(&format!("CPU {cpu} · 임시 파일 {temp}"), rect(L, 236.0, 240.0, 20.0), Font::Label, Align::Left, soft);

        if self.sheet != Sheet::Settings {
            let (a, w) = (self.area(Ctl::Records), g.width("돌아가기", Font::Label));
            if self.hover == Some(Ctl::Records) {
                g.fill(a, 13.0, alpha(ink, self.glow(Ctl::Records)));
            }
            let (x, y) = a.mid();
            g.text("돌아가기", rect(x - w / 2.0 + 6.0, a.y, w + 2.0, a.h), Font::Label, Align::Left, ink);
            return chevron(g, (x - w / 2.0 - 4.0, y + 0.5), -1.0, ink);
        }
        for (c, name) in [(Ctl::Records, "앱 기록"), (Ctl::Servers, "서버"), (Ctl::Clean, "정리")] {
            g.fill(self.area(c), 12.0, alpha(ink, self.glow(c)));
            g.text(name, self.area(c), Font::Label, Align::Center, ink);
        }
    }

    /// 물 위에 놓인 단추의 바탕이 얼마나 진한지
    fn glow(&self, c: Ctl) -> f32 {
        match (self.hover == Some(c), self.down == Some(c)) {
            (true, true) => 0.34,
            (true, false) => 0.24,
            _ => 0.14,
        }
    }

    /// 기준선 오른쪽 손잡이. 위아래로 끌거나 눌러서 바꾼다.
    fn draw_handle(&self, g: &Gfx) {
        let t = &self.theme;
        let c = Ctl::Value(Field::Threshold);
        let a = self.area(c);
        let hot = self.hover == Some(c) || self.down == Some(c);
        g.shadow(a, 16.0, if hot { 16.0 } else { 11.0 }, 0.24);
        g.fill(a, 16.0, if t.sheet.r > 0.5 { WHITE } else { t.float });
        let (x, y) = (a.x + 18.0, a.y + 16.0);
        for d in [-1.0, 1.0] {
            g.line((x - 3.4, y + d * 3.0), (x, y + d * 6.2), 1.7, t.sub);
            g.line((x + 3.4, y + d * 3.0), (x, y + d * 6.2), 1.7, t.sub);
        }
        let value = format!("{}%", self.s.rules.threshold);
        g.text(&value, rect(a.x + 30.0, a.y, 40.0, a.h), Font::Strong, Align::Left, t.blue_text);
        g.text("넘으면 부스트", rect(a.x + 67.0, a.y, 90.0, a.h), Font::Label, Align::Left, t.text);
    }

    fn draw_power(&self, g: &Gfx) {
        let t = &self.theme;
        let (a, k) = (self.area(Ctl::Power), self.knobs[0]);
        g.shadow(a, 22.0, 14.0, 0.2 * k);
        g.fill(a, 22.0, mix(alpha(WHITE, if self.hover == Some(Ctl::Power) { 0.42 } else { 0.32 }), WHITE, k));
        g.text("켜짐", rect(a.x + 12.0, a.y, 36.0, a.h), Font::Strong, Align::Center, alpha(rgb(0x1B64DA), k));
        g.text("꺼짐", rect(a.x + 44.0, a.y, 36.0, a.h), Font::Strong, Align::Center, alpha(WHITE, 1.0 - k));
        let (x, y) = (a.x + 22.0 + (a.w - 44.0) * k, a.y + 22.0);
        g.dot((x, y), 18.0, mix(WHITE, t.blue, k));
        let ink = mix(rgb(0x6B7684), WHITE, k);
        let ring: Vec<(f32, f32)> = (0..=24)
            .map(|i| (-55.0 + i as f32 * 290.0 / 24.0).to_radians())
            .map(|r| (x + 6.6 * r.cos(), y + 0.8 + 6.6 * r.sin()))
            .collect();
        if let Ok(p) = g.path(&ring, false) {
            g.trace(&p, 2.0, ink);
        }
        g.line((x, y - 7.6), (x, y - 1.2), 2.0, ink);
    }

    // --- 지금 상태 ---

    fn draw_now(&self, g: &Gfx) {
        let t = &self.theme;
        let head = rect(L, 285.0, 220.0, 24.0);
        let mut time = None;
        let state = if self.boosting {
            "부스트하는 중…".to_string()
        } else if let Some(w) = &self.watch {
            let s = w.next.saturating_sub(sys::awake_ms()).div_ceil(1000);
            time = Some(format!("{}:{:02}", s / 60, s % 60));
            "다음 확인까지".to_string()
        } else if let Some(at) = &self.stopped_at {
            format!("{at}에 스스로 껐어요")
        } else {
            "지금은 꺼져 있어요".to_string()
        };
        g.text(&state, head, Font::Head, Align::Left, t.text);
        if let Some(time) = time {
            let x = head.x + g.width(&state, Font::Head) + 6.0;
            g.text(&time, rect(x, head.y, 80.0, head.h), Font::Head, Align::Left, t.blue_text);
        }

        let (last, color) = match &self.last {
            None if self.watch.is_none() && self.stopped_at.is_none() => {
                ("켜면 바로 한 번 확인해요".to_string(), t.sub)
            }
            None => ("아직 부스트한 적이 없어요".to_string(), t.sub),
            Some((at, Outcome { error: Some(e), .. })) => (format!("{at} 실패 · {e}"), t.bad),
            Some((at, o)) => (format!("{at} 부스트 · {:.1}% → {:.1}%", o.before, o.after), t.sub),
        };
        g.text(&last, rect(L, 309.0, 224.0, 20.0), Font::Small, Align::Left, color);

        let a = self.area(Ctl::Now);
        let (x, y) = a.mid();
        if self.boosting {
            g.fill(a, 21.0, t.chip);
            g.text("부스트 중", a, Font::Strong, Align::Center, t.blue_text);
            return;
        }
        let shade = match (self.down == Some(Ctl::Now), self.hover == Some(Ctl::Now)) {
            (true, _) => 0.18,
            (_, true) => 0.08,
            _ => 0.0,
        };
        g.fill(a, 21.0, mix(t.blue, rgb(0x0B2E73), shade));
        bolt(g, (x - 39.0, y), 15.0, WHITE);
        g.text("지금 부스트", rect(x - 27.0, a.y, 80.0, a.h), Font::Strong, Align::Left, WHITE);
    }

    // --- 타이머 ---

    fn draw_timer(&self, g: &Gfx) {
        let t = &self.theme;
        let r = &self.s.rules;
        // 잠잠한 시간이 쌓일수록 세로선이 위에서부터 파랗게 찬다
        let stage = match (&self.watch, &self.stopped_at) {
            (Some(w), _) => w.stage(sys::awake_ms(), r),
            (None, Some(_)) => 2.0,
            (None, None) => -1.0,
        };
        for i in 0..2 {
            let (a, b) = (row_mid(i) + 14.0, row_mid(i + 1) - 11.5);
            g.line((NODE, a), (NODE, b), 3.0, t.track);
            let done = (stage - i as f32).clamp(0.0, 1.0);
            if done > 0.0 {
                g.line((NODE, a), (NODE, a + (b - a) * done), 3.0, t.blue);
            }
        }
        let used = [true, r.slow_on, r.stop_on];
        for (i, used) in used.into_iter().enumerate() {
            let at = (NODE, row_mid(i));
            let here = used && stage.floor() == i as f32;
            if here {
                g.dot(at, 11.0, alpha(t.blue, 0.18));
                g.dot(at, 6.5, t.blue);
                g.dot(at, 2.4, WHITE);
            } else {
                g.dot(at, 6.0, if used && stage > i as f32 { t.blue } else { t.track });
                if used && stage < i as f32 {
                    g.dot(at, 3.4, t.sheet);
                }
            }
        }

        let word = |i: usize, x: f32, w: f32, s: &str, align, on: bool| {
            let color = if on { t.text } else { t.off };
            g.text(s, rect(x, row_mid(i) - 15.0, w, 30.0), Font::Body, align, color);
        };
        let after = CHIP_X + CHIP_W + 8.0;
        self.draw_chip(g, Field::Every);
        word(0, after, 200.0, "마다 확인", Align::Left, true);

        self.draw_chip(g, Field::SlowAfter);
        word(1, CHIP_X + CHIP_W, BETWEEN, "동안 안 넘으면", Align::Center, r.slow_on);
        self.draw_chip(g, Field::SlowEvery);
        word(1, after + CHIP_W + BETWEEN, 40.0, "마다", Align::Left, r.slow_on);

        self.draw_chip(g, Field::StopAfter);
        let words = if r.slow_on { "더 안 넘으면 끄기" } else { "동안 안 넘으면 끄기" };
        word(2, after, 200.0, words, Align::Left, r.stop_on);

        self.draw_switch(g, Ctl::Slow, self.knobs[1]);
        self.draw_switch(g, Ctl::Stop, self.knobs[2]);
    }

    fn draw_chip(&self, g: &Gfx, f: Field) {
        let t = &self.theme;
        let c = Ctl::Value(f);
        let on = self.enabled(c);
        let hot = self.hover == Some(c);
        let (back, ink) = match (on, hot) {
            (false, _) => (t.chip_off, t.off),
            (true, false) => (t.chip, t.blue_text),
            (true, true) => (t.chip_hot, t.blue_text),
        };
        let a = self.area(c);
        g.fill(a, 10.0, back);
        g.text(&format!("{}분", self.s.rules.get(f)), a, Font::Strong, Align::Center, ink);
    }

    /// 값을 눌렀을 때 뜨는 − 값 + 판
    fn draw_pop(&self, g: &Gfx) {
        let Some(e) = &self.edit else { return };
        let t = &self.theme;
        g.shadow(e.at, 18.0, 26.0, 0.3);
        g.fill(e.at, 18.0, t.float);
        let v = self.s.rules.get(e.field);
        let (lo, hi) = self.s.rules.range(e.field);
        for (c, usable) in [(Ctl::Minus, v > lo), (Ctl::Plus, v < hi)] {
            let a = self.area(c);
            let hot = usable && self.hover == Some(c);
            g.fill(a, 12.0, if hot { t.pressed } else { mix(t.float, t.pressed, 0.55) });
            let ink = if usable { t.text } else { t.off };
            let (x, y) = a.mid();
            g.line((x - 6.0, y), (x + 6.0, y), 2.0, ink);
            if c == Ctl::Plus {
                g.line((x, y - 6.0), (x, y + 6.0), 2.0, ink);
            }
        }
        // 숫자와 단위를 한 덩어리로 가운데에 둔다
        let unit = if e.field == Field::Threshold { "%" } else { "분" };
        let shown = e.typed.clone().unwrap_or_else(|| v.to_string());
        let (w, u) = (g.width(&shown, Font::Head), g.width(unit, Font::Head));
        let (mid, y) = e.at.mid();
        let x = mid - (w + 1.0 + u) / 2.0;
        if e.typed.is_none() {
            g.fill(rect(x - 3.0, y - 12.0, w + 5.0, 24.0), 5.0, t.chip_hot);
        } else {
            g.fill(rect((x + w).round(), y - 10.0, 1.5, 20.0), 0.0, t.blue);
        }
        g.text(&shown, rect(x, y - 15.0, 60.0, 30.0), Font::Head, Align::Left, t.text);
        g.text(unit, rect(x + w + 2.0, y - 15.0, 30.0, 30.0), Font::Head, Align::Left, t.sub);
    }

    // --- 나머지 설정 ---

    fn draw_options(&self, g: &Gfx) {
        let t = &self.theme;
        g.fill(OPTIONS, 18.0, t.panel);
        let x = OPTIONS.x + 16.0;
        g.text("부스트 방법", rect(x, OPTIONS.y + 9.0, 140.0, 22.0), Font::Body, Align::Left, t.text);
        let about = match self.s.method {
            Method::Quiet => "창 없이 바로 정리해요",
            Method::PcManager => "버튼을 대신 눌러요",
        };
        g.text(about, rect(x, OPTIONS.y + 30.0, 160.0, 20.0), Font::Small, Align::Left, t.sub);

        let (q, m) = (self.area(Ctl::Quiet), self.area(Ctl::Manager));
        g.fill(rect(q.x, q.y, q.w + m.w, q.h), 11.0, t.well);
        for (c, name, chosen) in [
            (Ctl::Quiet, "조용히", self.s.method == Method::Quiet),
            (Ctl::Manager, "PC Manager", self.s.method == Method::PcManager),
        ] {
            self.draw_choice(g, c, name, chosen);
        }

        for (c, name, k) in [
            (Ctl::Widget, "작은 위젯 보이기", self.knobs[5]),
            (Ctl::Autostart, "Windows 켤 때 같이 시작", self.knobs[3]),
        ] {
            let y = self.area(c).y - 2.0;
            g.text(name, rect(x, y, 220.0, 30.0), Font::Body, Align::Left, t.text);
            self.draw_switch(g, c, k);
        }
        let a = self.area(Ctl::Looks);
        g.fill(a, 10.0, if self.hover == Some(Ctl::Looks) { t.chip_hot } else { t.chip });
        g.text("꾸미기", a, Font::Label, Align::Center, t.blue_text);

        let (name, now) = ("자동 업데이트", Version::current());
        g.text(name, rect(x, OPTIONS.y + 145.0, 140.0, 30.0), Font::Body, Align::Left, t.text);
        let news = match self.update {
            Update::Latest => format!("{now} · 최신이에요"),
            Update::Failed => format!("{now} · 확인하지 못했어요"),
            Update::Reverted => format!("{now} · 업데이트하지 못했어요"),
            Update::Unknown | Update::Ready(_) | Update::Switching => now.to_string(),
        };
        let at = x + g.width(name, Font::Body) + 8.0;
        g.text(&news, rect(at, OPTIONS.y + 145.0, 200.0, 31.0), Font::Small, Align::Left, t.sub);
        self.draw_switch(g, Ctl::Update, self.knobs[4]);

        let (foot, color) = match self.update {
            Update::Ready(new) => (format!("창을 닫으면 새 버전({new})으로 바뀌어요"), t.blue_text),
            _ if self.s.widget => ("창을 닫으면 작은 위젯만 남아요".to_string(), t.sub),
            _ => ("창을 닫아도 트레이에서 계속 돌아요".to_string(), t.sub),
        };
        g.text(&foot, rect(0.0, 690.0, W, 20.0), Font::Small, Align::Center, color);
    }

    /// 나란히 놓인 칸 가운데 하나. 고른 칸만 떠 있는 것처럼 보인다.
    pub fn draw_choice(&self, g: &Gfx, c: Ctl, name: &str, chosen: bool) {
        let t = &self.theme;
        let a = self.area(c);
        if chosen {
            g.shadow(a.grow(-3.0), 8.0, 5.0, 0.14);
            g.fill(a.grow(-3.0), 8.0, t.float);
        }
        let color = if chosen || self.hover == Some(c) { t.text } else { t.sub };
        g.text(name, a, Font::Label, Align::Center, color);
    }

    pub fn draw_switch(&self, g: &Gfx, c: Ctl, k: f32) {
        let t = &self.theme;
        let a = self.area(c);
        let hot = if self.hover == Some(c) { 0.12 } else { 0.0 };
        g.fill(a, 13.0, mix(mix(t.track, t.blue, k), rgb(0x0B2E73), hot));
        let at = (a.x + 13.0 + (a.w - 26.0) * k, a.y + 13.0);
        g.shadow(rect(at.0 - 10.0, at.1 - 10.0, 20.0, 20.0), 10.0, 4.0, 0.18);
        g.dot(at, 10.0, WHITE);
    }
}

/// 용량을 읽기 쉽게 적는다
pub fn size(bytes: u64) -> String {
    match bytes as f64 / (1u64 << 30) as f64 {
        // 조금이라도 있으면 없다고 하지 않는다
        v if v < 0.95 => format!("{:.0}MB", (v * 1024.0).max(if bytes > 0 { 1.0 } else { 0.0 })),
        v if v < 99.95 => format!("{v:.1}GB"),
        v => format!("{v:.0}GB"),
    }
}

/// 번개 표시. `at` 은 가운데, `size` 는 높이.
pub fn bolt(g: &Gfx, at: (f32, f32), size: f32, c: Color) {
    const SHAPE: [(f32, f32); 6] =
        [(0.08, -0.5), (-0.34, 0.07), (-0.04, 0.07), (-0.1, 0.5), (0.34, -0.1), (0.04, -0.1)];
    let points = SHAPE.map(|(x, y)| (at.0 + x * size, at.1 + y * size));
    if let Ok(p) = g.path(&points, true) {
        g.fill_path(&p, c);
        g.trace(&p, size * 0.09, c); // 모서리를 둥글린다
    }
}
