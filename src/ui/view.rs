//! 창의 배치와 그리기. 상태(App)는 읽기만 한다.
//!
//! 위쪽은 메모리를 물 높이로 보여 주는 수조, 가운데는 화면마다 내용이 바뀌는 판, 맨 아래는 화면을 고르는 탭이다.
//! 홈에서는 수조가 크고, 다른 화면에서는 판이 올라와 내용이 더 많이 보인다.

use super::tank::{draw_ripples, Tank};
use super::*;
use crate::gfx::{alpha, mix, rect, rgb, Align, Color, Font, Gfx, Rect};
use crate::pet::{self, Look};

// ---------------------------------------------------------------- 배치 (배율 100% 기준)

pub const W: f32 = 392.0;
pub const H: f32 = 720.0;
const L: f32 = 24.0;
const R: f32 = W - 24.0;

/// 판의 윗변. 홈에서와, 다른 화면에서 올라와 있을 때.
const SHEET: (f32, f32) = (262.0, 84.0);
const CURVE: f32 = 24.0;
/// 판의 맨 아래에서 탭이 차지하는 곳
const FOOT: f32 = 640.0;

/// 판이 `raised`(0~1) 만큼 올라왔을 때의 수조
fn tank(raised: f32) -> Tank {
    let at = |low: f32, high: f32| low + (high - low) * raised;
    let area = rect(0.0, 0.0, W, at(SHEET.0, SHEET.1) + CURVE);
    Tank { area, round: 0.0, full: at(54.0, 36.0), zero: at(SHEET.0, 92.0), scale: at(1.0, 0.8) }
}

/// 홈에서 사용률 1% 의 높이. 기준선을 끌 때 쓴다.
pub const PERCENT: f32 = (SHEET.0 - 54.0) / 100.0;

/// 값을 누르면 뜨는 조절 판. 값이 있던 자리에서 커지듯 나타나고 창 밖으로 나가지 않는다.
pub fn pop_at(chip: Rect) -> Rect {
    let (w, h) = (164.0, 52.0);
    let (x, y) = chip.mid();
    rect((x - w / 2.0).clamp(12.0, W - 12.0 - w), y - h / 2.0, w, h)
}

impl App {
    pub fn area(&self, c: Ctl) -> Rect {
        let pop = self.edit.as_ref().map_or(rect(0.0, 0.0, 0.0, 0.0), |e| e.at);
        match c {
            Ctl::Minimize => rect(W - 88.0, 0.0, 44.0, 36.0),
            Ctl::Close => rect(W - 44.0, 0.0, 44.0, 36.0),
            Ctl::Power => rect(R - 92.0, 182.0, 92.0, 44.0),
            Ctl::Tab(_) => self.tab_area(c),
            Ctl::Now | Ctl::ToServers | Ctl::ToSettings => self.home_area(c),
            Ctl::Visit(_) | Ctl::Halt(_) => self.servers_area(c),
            c if c.cleans() => self.clean_area(c),
            Ctl::Value(Field::Threshold) => rect(R - 152.0, self.line_y() - 16.0, 152.0, 32.0),
            Ctl::Pet(_) | Ctl::Tint(_) | Ctl::Size(_) | Ctl::Back => self.looks_area(c),
            Ctl::Widget if self.sheet == Sheet::Looks => self.looks_area(c),
            Ctl::Entry => pop,
            Ctl::Minus => rect(pop.x + 7.0, pop.y + 7.0, 38.0, 38.0),
            Ctl::Plus => rect(pop.x + pop.w - 45.0, pop.y + 7.0, 38.0, 38.0),
            Ctl::Older | Ctl::Newer | Ctl::Rank(_) | Ctl::Record | Ctl::Erase => self.page_area(c),
            c => self.option_area(c),
        }
    }

    /// 홈에서 기준선의 높이
    fn line_y(&self) -> f32 {
        tank(0.0).y(self.s.rules.threshold as f32)
    }

    /// 기준선은 손잡이뿐 아니라 선을 따라 어디를 잡아도 움직인다
    pub fn on_line(&self, x: f32, y: f32) -> bool {
        self.sheet == Sheet::Home && (L..R).contains(&x) && (y - self.line_y()).abs() < 9.0
    }

    pub fn in_tank(&self, y: f32) -> bool {
        y < if self.sheet == Sheet::Home { SHEET.0 } else { SHEET.1 }
    }

    /// 판이 지금 있는 높이
    fn sheet_top(&self) -> f32 {
        self.tank_end() - CURVE
    }

    /// 수조의 아래쪽 끝
    pub fn tank_end(&self) -> f32 {
        tank(self.raised).bottom()
    }

    /// 판에서 글자와 단추가 시작하기 바로 위. 물만 움직일 때는 여기까지만 다시 그린다.
    pub fn shore(&self) -> f32 {
        self.sheet_top() + CURVE / 2.0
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
                blue: rgb(0x2A72E5),
                blue_text: rgb(0x8ABDFF),
                float: rgb(0x343A45),
                pressed: rgb(0x454D5B),
                bad: rgb(0xFF8F87),
                air: (rgb(0x101B30), rgb(0x182947)),
                air_off: (rgb(0x15171C), rgb(0x20242B)),
                water: (rgb(0x3A86F2), rgb(0x164EC0)),
                water_off: (rgb(0x555E6C), rgb(0x3B424E)),
                over: (rgb(0xE8622C), rgb(0xC94012)),
                dry: rgb(0xCFE1FF),
                dry_off: rgb(0xC3CAD4),
            }
        } else {
            Theme {
                sheet: rgb(0xFFFFFF),
                panel: rgb(0xF4F6F9),
                text: rgb(0x191F28),
                sub: rgb(0x5E6A79),
                off: rgb(0xB0B8C1),
                track: rgb(0xD9DEE5),
                well: rgb(0xE6EAEF),
                chip: rgb(0xE8F2FF),
                chip_hot: rgb(0xD3E6FF),
                chip_off: rgb(0xF2F4F6),
                blue: rgb(0x246CE6),
                blue_text: rgb(0x195ED0),
                float: rgb(0xFFFFFF),
                pressed: rgb(0xE3E8EE),
                bad: rgb(0xCF3324),
                air: (rgb(0xEDF5FF), rgb(0xD6E8FF)),
                air_off: (rgb(0xF3F5F7), rgb(0xE2E6EB)),
                water: (rgb(0x3F8CFA), rgb(0x1552CF)),
                water_off: (rgb(0x8E9AA9), rgb(0x5F6B78)),
                over: (rgb(0xE8622C), rgb(0xCF4313)),
                dry: rgb(0x1D4585),
                dry_off: rgb(0x4E5968),
            }
        }
    }
}

// ---------------------------------------------------------------- 그리기

/// 왼쪽 위에 적는 이름. 앞에는 작은 비오리가 있다.
const NAME_X: f32 = L + 26.0;

/// 캐릭터가 창의 물에 뜨는 가로 자리와 크기. 홈에서와, 물이 얕아졌을 때.
const SWIM: [(f32, f32); 2] = [(172.0, 1.9), (262.0, 1.25)];

impl App {
    pub fn draw(&self, g: &Gfx) -> Result<()> {
        let (top, end) = (self.sheet_top(), self.tank_end());
        if g.sees(rect(0.0, 0.0, W, end)) {
            self.draw_tank(g)?;
        }
        g.fill(rect(0.0, top, W, H - top + CURVE), CURVE, self.theme.sheet);
        if g.sees(rect(0.0, self.shore(), W, H - self.shore())) {
            // 판이 오르내리는 동안 내용도 함께 움직인다
            let by = top - if self.sheet == Sheet::Home { SHEET.0 } else { SHEET.1 };
            g.moved((0.0, by), 0.0, (1.0, 1.0), || self.draw_sheet(g));
            let foot = rect(0.0, FOOT, W, H - FOOT);
            if g.sees(foot) {
                g.fill(foot, 0.0, self.theme.sheet);
                self.draw_tabs(g);
            }
        }
        // 정리하는 동안과 결과가 나온 동안에는 「정리하기」가 없다
        let focus = self.focus.filter(|&c| c != Ctl::Sweep || self.enabled(c));
        if let (true, None, Some(c)) = (self.ring, &self.edit, focus) {
            let a = self.area(c).grow(3.0);
            let color = if a.y < top { WHITE } else { self.theme.blue };
            g.frame(a, (a.h / 2.0).min(16.0), 2.0, color);
        }
        self.draw_pop(g);
        Ok(())
    }

    fn draw_sheet(&self, g: &Gfx) {
        match self.sheet {
            Sheet::Home => self.draw_home(g),
            Sheet::Servers => self.draw_servers(g),
            Sheet::Clean => self.draw_clean(g),
            Sheet::Records => self.draw_page(g),
            Sheet::Settings => self.draw_settings(g),
            Sheet::Looks => self.draw_looks(g),
        }
    }

    // --- 수조 ---

    /// 물결이 오르내리는 높이의 위아래 끝. 흐르기만 할 때는 여기만 다시 그린다. 물에 뜬 캐릭터도 들어간다.
    pub fn waves(&self) -> (f32, f32) {
        let tank = tank(self.raised);
        let (y, size) = (tank.y(self.water.level), self.water.reach() * tank.scale);
        let pet = if self.s.pet == Pet::None { 0.0 } else { 34.0 * self.swims().1 };
        (y - size - 6.0 - pet, y + size + 6.0)
    }

    fn swims(&self) -> (f32, f32) {
        let ([(x, size), (far, small)], k) = (SWIM, self.raised);
        (x + (far - x) * k, size + (small - size) * k)
    }

    fn draw_tank(&self, g: &Gfx) -> Result<()> {
        let (tank, water, swims) = (tank(self.raised), &self.water, self.swims());
        // 홈에만 있는 것은 판이 올라오기 시작하면 서둘러 사라진다
        let home = 1.0 - 1.6 * self.raised;
        self.draw_sky(g, &tank, water)?;
        self.draw_line(g, self.dry(), home);
        self.draw_swimmer(g, &tank, water, &self.actor, swims);
        let front = self.draw_water(g, &tank, water)?;
        // 같은 글자를 물 밖 색으로 한 번, 물속 색으로 한 번 그려서 물에 잠긴 만큼만 흰색이 되게 한다
        self.draw_labels(g, self.dry(), home);
        g.inside(&front, || {
            self.draw_bubbles(g, &tank);
            draw_ripples(g, &tank, water, swims, &self.actor.pose(self.watch.is_some()));
            self.draw_line(g, WHITE, home);
            self.draw_labels(g, WHITE, home);
            Ok(())
        })?;
        let mark = Look { pet: Pet::Biori, tint: None, own: None };
        pet::draw_still(g, mark, (L + 12.0, 27.0), (0.68, 0.68), true);
        g.faded(home, || {
            self.draw_handle(g);
            self.draw_power(g);
            Ok(())
        })?;
        g.faded(self.raised, || {
            let at = rect(NAME_X + g.width(self.lang.app_name(), Font::Label) + 9.0, 9.0, 44.0, 20.0);
            g.fill(at, 10.0, alpha(self.theme.float, 0.82));
            let now = format!("{:.0}%", self.mem.percent);
            g.text(&now, at, Font::Label, Align::Center, self.theme.blue_text);
            Ok(())
        })
    }

    /// 바닥에서 올라와 표면에 닿을 때쯤 사라지는 기포
    fn draw_bubbles(&self, g: &Gfx, tank: &Tank) {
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
        let (low, top) = (tank.bottom(), tank.y(self.mem.percent as f32));
        for (x, start, size, speed) in BUBBLES {
            let up = (start + self.water.rise * speed).fract();
            let y = low + (top - low) * up;
            let sway = (self.water.rise * 1.7 + x).sin() * 2.0;
            let fade = (up * 6.0).min((1.0 - up) * 4.0).min(1.0);
            g.dot((x + sway, y), size * (1.0 - 0.4 * self.raised), alpha(WHITE, 0.13 * fade));
        }
    }

    /// 기준선. 캐릭터 뒤로 지나간다.
    fn draw_line(&self, g: &Gfx, ink: Color, shown: f32) {
        if shown > 0.0 {
            // 기준선이 낮으면 숫자를 지나지 않고 그 옆에서 시작한다
            let (a, n) = (self.area(Ctl::Value(Field::Threshold)), format!("{:.0}", self.mem.percent));
            let y = a.mid().1;
            let from = if y > 144.0 { L + g.width(&n, Font::Huge) + 9.0 } else { L + 1.0 };
            g.dots((from, y), (a.x - 8.0, y), 2.0, alpha(ink, 0.75 * shown));
        }
    }

    fn draw_labels(&self, g: &Gfx, ink: Color, home: f32) {
        g.text(self.lang.app_name(), rect(NAME_X, 8.0, 160.0, 22.0), Font::Label, Align::Left, ink);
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
        if home <= 0.0 {
            return;
        }

        let ink = alpha(ink, home);
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        let n = format!("{:.0}", self.mem.percent);
        g.text(&n, rect(L - 2.0, 127.0, 200.0, 110.0), Font::Huge, Align::Left, ink);
        let x = L + g.width(&n, Font::Huge) + 3.0;
        g.text("%", rect(x, 180.0, 50.0, 40.0), Font::Unit, Align::Left, ink);

        let used = self.lang.memory_usage(gb(self.mem.used), gb(self.mem.total));
        g.text(&used, rect(L, 217.0, 240.0, 20.0), Font::Label, Align::Left, ink);
        let cpu = self.cpu.percent.map_or("…".into(), |p| format!("{p:.0}%"));
        let temp = self.clean.survey.map_or(self.lang.measuring().into(), |s| size(s.temp));
        g.text(&self.lang.cpu_temp(&cpu, &temp), rect(L, 236.0, 240.0, 20.0), Font::Label, Align::Left, ink);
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
        let (number, words) = match self.lang {
            Lang::Ko => (30.0, 67.0),
            Lang::En => (107.0, 28.0),
        };
        g.text(&value, rect(a.x + number, a.y, 40.0, a.h), Font::Strong, Align::Left, t.blue_text);
        g.text(self.lang.threshold(), rect(a.x + words, a.y, 80.0, a.h), Font::Label, Align::Left, t.text);
    }

    fn draw_power(&self, g: &Gfx) {
        let t = &self.theme;
        let (a, k) = (self.area(Ctl::Power), self.knobs[0]);
        g.shadow(a, 22.0, 14.0, 0.2 * k);
        g.fill(a, 22.0, mix(alpha(WHITE, if self.hover == Some(Ctl::Power) { 0.42 } else { 0.32 }), WHITE, k));
        g.text(self.lang.on(), rect(a.x + 12.0, a.y, 36.0, a.h), Font::Strong, Align::Center, alpha(rgb(0x195ED0), k));
        g.text(self.lang.off(), rect(a.x + 44.0, a.y, 36.0, a.h), Font::Strong, Align::Center, alpha(WHITE, 1.0 - k));
        let (x, y) = (a.x + 22.0 + (a.w - 44.0) * k, a.y + 22.0);
        g.dot((x, y), 18.0, mix(WHITE, t.blue, k));
        let ink = mix(rgb(0x5E6A79), WHITE, k);
        let ring: Vec<(f32, f32)> = (0..=24)
            .map(|i| (-55.0 + i as f32 * 290.0 / 24.0).to_radians())
            .map(|r| (x + 6.6 * r.cos(), y + 0.8 + 6.6 * r.sin()))
            .collect();
        if let Ok(p) = g.path(&ring, false) {
            g.trace(&p, 2.0, ink);
        }
        g.line((x, y - 7.6), (x, y - 1.2), 2.0, ink);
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
        let unit = if e.field == Field::Threshold { "%" } else { self.lang.minute_unit() };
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

    /// 파란 큰 단추
    pub fn draw_button(&self, g: &Gfx, c: Ctl, back: Color) {
        let shade = match (self.down == Some(c), self.hover == Some(c)) {
            (true, _) => 0.18,
            (_, true) => 0.1,
            _ => 0.0,
        };
        let a = self.area(c);
        g.fill(a, a.h / 2.0, mix(back, rgb(0x0B2E73), shade));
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
