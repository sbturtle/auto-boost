//! 켜져 있는 로컬 서버를 보고 끄는 화면

use super::view::{size, W};
use super::*;
use crate::gfx::{alpha, rect, Align, Font, Gfx, Rect};
use crate::pet;
use crate::servers::{stop, By, Finder, Seen, Server, Stopped};
use std::cmp::Reverse;

const L: f32 = 24.0;
const LIST: f32 = 156.0;
const CARD: Rect = rect(16.0, LIST, W - 32.0, 58.0);
const STEP: f32 = 66.0;
/// 칸 안의 오른쪽 끝
const END: f32 = CARD.x + CARD.w - 12.0;
/// 한 번에 보이는 서버의 수
pub const SHOWN: usize = 7;
/// 이 화면을 보고 있는 동안 다시 둘러보는 간격. 홈에는 몇 개인지만 나와서 덜 자주 본다.
const EVERY: u64 = 2_000;
const SELDOM: u64 = 10_000;

/// 서버 화면의 상태
#[derive(Default)]
pub struct Servers {
    /// 둘러보는 동안에는 다른 스레드가 가져간다
    finder: Option<Finder>,
    looked_at: u64,
    /// 아직 둘러보지 않았으면 없다
    seen: Option<Seen>,
    /// 목록이 길 때 몇 번째 쪽인지
    leaf: usize,
    /// 「끄기」를 한 번 눌러서 다시 확인하는 서버
    sure: Option<Server>,
    stopping: Option<Server>,
    /// 껐는데 다시 켜진 포트. 누가 켰는지는 다시 둘러봐야 안다.
    back: Option<u16>,
    /// 마지막으로 한 일의 결과와, 뜻대로 되지 않았는지
    said: Option<(String, bool)>,
}

impl Servers {
    pub fn new() -> Self {
        Servers { finder: Some(Finder::default()), ..Default::default() }
    }

    /// 서버를 끄고 결과를 기다리는 중인지
    pub fn busy(&self) -> bool {
        self.stopping.is_some()
    }

    fn all(&self) -> &[Server] {
        self.seen.as_ref().map_or(&[], |s| &s.servers)
    }

    /// 화면의 `i` 번째 줄에 보이는 서버
    fn at(&self, i: usize) -> Option<&Server> {
        self.all().get(self.leaf * SHOWN + i)
    }

    /// 켜져 있는 서버의 수와 모두 합친 메모리. 아직 둘러보지 않았으면 없다.
    pub fn count(&self) -> Option<(usize, u64)> {
        let all = &self.seen.as_ref()?.servers;
        Some((all.len(), all.iter().filter_map(|s| s.memory).sum()))
    }

    fn leaves(&self) -> usize {
        self.all().len().div_ceil(SHOWN).max(1)
    }
}

impl App {
    pub fn servers_area(&self, c: Ctl) -> Rect {
        let row = |i: usize| LIST + STEP * i as f32;
        match c {
            Ctl::Visit(i) => self.port_area(i),
            // 다시 물을 때는 글이 길어진다
            Ctl::Halt(i) if self.asks(i) => rect(END - 100.0, row(i) + 14.0, 100.0, 30.0),
            Ctl::Halt(i) => rect(END - 46.0, row(i) + 14.0, 46.0, 30.0),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    fn port_area(&self, i: usize) -> Rect {
        // 포트가 여럿이면 아래에 한 줄이 더 붙는다
        let more = self.servers.at(i).is_some_and(|s| s.ports.len() > 1);
        rect(CARD.x + 10.0, LIST + STEP * i as f32 + if more { 6.0 } else { 14.0 }, 56.0, 30.0)
    }

    pub fn servers_enabled(&self, c: Ctl) -> bool {
        let s = &self.servers;
        self.sheet == Sheet::Servers
            && match c {
                Ctl::Older => s.leaf > 0,
                Ctl::Newer => s.leaf + 1 < s.leaves(),
                Ctl::Visit(i) => s.at(i).is_some_and(|s| s.link.is_some()),
                Ctl::Halt(i) => s.stopping.is_none() && s.at(i).is_some_and(Server::can_stop),
                _ => false,
            }
    }

    pub fn servers_activate(&mut self, c: Ctl) {
        let sure = self.servers.sure.take();
        match c {
            Ctl::Older => self.servers.leaf -= 1,
            Ctl::Newer => self.servers.leaf += 1,
            Ctl::Visit(i) => {
                if let Some(url) = self.servers.at(i).and_then(|s| s.link.clone()) {
                    self.visit(&url);
                }
            }
            Ctl::Halt(i) => {
                let Some(s) = self.servers.at(i).cloned() else { return };
                self.servers.said = None;
                if !sure.is_some_and(|before| before.same(&s)) {
                    self.servers.sure = Some(s);
                    return;
                }
                self.servers.stopping = Some(s.clone());
                self.behind(move || {
                    let how = stop(&s);
                    News::Stopped(s, how)
                });
            }
            _ => {}
        }
    }

    /// 서버 화면을 처음 상태로 돌리고 둘러보기 시작한다. 끄던 것은 끝까지 기다린다.
    pub fn open_servers(&mut self) {
        let chosen = self.chosen();
        let s = &mut self.servers;
        (s.leaf, s.sure, s.said, s.looked_at) = (0, None, None, 0);
        if let Some(seen) = &mut s.seen {
            seen.servers.sort_by_key(|s| Reverse(s.memory));
        }
        self.follow(chosen);
        self.look_for_servers();
    }

    /// 이 화면이나 홈을 보고 있는 동안에만, 지난번에 둘러본 지 얼마쯤 지났으면 다시 둘러본다
    pub fn look_for_servers(&mut self) {
        let every = match self.sheet {
            _ if !self.open() || win::iconic(self.hwnd) => return,
            Sheet::Servers => EVERY,
            Sheet::Home => SELDOM,
            _ => return,
        };
        let now = sys::awake_ms();
        let due = self.servers.looked_at == 0 || now >= self.servers.looked_at + every;
        let Some(mut finder) = due.then(|| self.servers.finder.take()).flatten() else { return };
        self.servers.looked_at = now;
        self.behind(move || {
            let seen = finder.look();
            News::Servers(Box::new(finder), seen)
        });
    }

    pub fn saw_servers(&mut self, finder: Finder, mut seen: Seen) {
        // 쓰는 메모리는 계속 바뀐다. 누르려는 줄이 뒤바뀌지 않게, 창에 손을 대고 있는 동안에는 보이던 차례를 지킨다.
        let chosen = self.chosen();
        let keyed = self.ring && chosen.is_some();
        let s = &mut self.servers;
        s.finder = Some(finder);
        if self.pointed || keyed || s.sure.is_some() || s.stopping.is_some() {
            seen.servers.sort_by_key(|x| s.all().iter().position(|y| y.same(x)).unwrap_or(usize::MAX));
        }
        if let Some(port) = s.back.take() {
            let by = seen.servers.iter().find(|s| s.ports.contains(&port)).map(|s| &s.by);
            s.said = Some((
                match by {
                    Some(By::App(app)) => self.lang.restarted_by(port, self.lang.app_label(app)),
                    _ => self.lang.restarted(port),
                },
                true,
            ));
        }
        s.seen = Some(seen);
        s.leaf = s.leaf.min(s.leaves() - 1);
        let gone = |x: &Server| !s.all().iter().any(|y| y.same(x));
        if s.sure.as_ref().is_some_and(gone) {
            s.sure = None;
        }
        self.follow(chosen);
        self.refocus();
        self.redraw();
    }

    /// 초점이 있는 줄의 서버
    fn chosen(&self) -> Option<Server> {
        match self.focus {
            Some(Ctl::Visit(i) | Ctl::Halt(i)) => self.servers.at(i).cloned(),
            _ => None,
        }
    }

    /// 차례가 바뀌어도 초점은 고른 서버를 따라간다. 고른 서버가 안 보이면 엉뚱한 서버를 열지 않게 초점을 거둔다.
    /// 키보드로 하나씩 끄는 중이면 그 자리에 남는다. 「끄기」는 다시 묻기 때문에 괜찮다.
    fn follow(&mut self, chosen: Option<Server>) {
        let Some(chosen) = chosen else { return };
        let row = (0..SHOWN).find(|&i| self.servers.at(i).is_some_and(|s| s.same(&chosen)));
        self.focus = match (self.focus, row) {
            (Some(Ctl::Visit(_)), Some(i)) => Some(Ctl::Visit(i)),
            (Some(Ctl::Halt(_)), Some(i)) => Some(Ctl::Halt(i)),
            (Some(Ctl::Halt(i)), None) if self.ring => Some(Ctl::Halt(i)),
            _ => self.ring.then_some(Ctl::Tab(Sheet::Servers)),
        };
    }

    pub fn stopped_server(&mut self, server: Server, how: Stopped) {
        let s = &mut self.servers;
        s.stopping = None;
        let port = server.ports[0];
        match how {
            Stopped::Done => s.said = Some((self.lang.server_stopped(port), false)),
            Stopped::Gone => s.said = Some((self.lang.already_off(port), false)),
            Stopped::Back => s.back = Some(port),
            Stopped::Denied => s.said = Some((self.lang.stop_denied(port), true)),
        }
        hooks::log(&format!("stopped {how:?}"));
        s.looked_at = 0;
        self.look_for_servers();
        self.redraw();
    }

    /// 목록이 줄어서 초점이 있던 줄이 없어졌으면 남아 있는 곳으로 옮긴다
    fn refocus(&mut self) {
        let lost = matches!(self.focus, Some(Ctl::Visit(_) | Ctl::Halt(_) | Ctl::Older | Ctl::Newer));
        // 끄는 동안에는 「끄기」를 잠시 누를 수 없을 뿐이다
        if lost && self.sheet == Sheet::Servers && self.servers.stopping.is_none() {
            let there = self.focus.filter(|&c| self.enabled(c));
            self.focus = there
                .or_else(|| (0..SHOWN).rev().map(Ctl::Halt).find(|&c| self.enabled(c)))
                .or(Some(Ctl::Tab(Sheet::Servers)));
        }
    }

    /// 「끄기」를 누르고 다른 곳을 누르면 없던 일로 한다
    pub fn calm_servers(&mut self, pressed: Option<Ctl>) {
        if !matches!(pressed, Some(Ctl::Halt(i)) if self.asks(i)) {
            self.servers.sure = None;
        }
    }

    /// 정말 끌지 묻고 있는 줄인지
    fn asks(&self, i: usize) -> bool {
        self.servers.sure.as_ref().is_some_and(|a| self.servers.at(i).is_some_and(|b| a.same(b)))
    }

    // --- 그리기 ---

    pub fn draw_servers(&self, g: &Gfx) {
        let (t, s) = (&self.theme, &self.servers);
        let Some(seen) = &s.seen else { return }; // 금방 끝나므로 기다리라고 알리지 않는다
        if seen.servers.is_empty() {
            self.draw_no_server(g);
        } else {
            let head = self.lang.running(seen.servers.len());
            g.text(&head, rect(L, 102.0, 240.0, 24.0), Font::Head, Align::Left, t.text);
            let about = match seen.hidden {
                0 => self.lang.sorted().to_string(),
                n => self.lang.hidden_apps(n),
            };
            let about = match s.count() {
                Some((_, used)) if used > 0 => self.lang.server_total(&size(used), &about),
                _ => about,
            };
            g.text(&about, rect(L, 126.0, 330.0, 20.0), Font::Small, Align::Left, t.sub);
            if s.leaves() > 1 {
                self.draw_turn(g);
            }
        }
        for i in 0..SHOWN {
            if let Some(server) = s.at(i) {
                self.draw_server(g, i, server);
            }
        }
        let (foot, color) = match (&s.sure, &s.stopping, &s.said) {
            (Some(_), ..) => (self.lang.unsaved_work().to_string(), t.bad),
            (_, Some(s), _) => (self.lang.stopping_port(s.ports[0]), t.sub),
            (.., Some((words, bad))) => (words.clone(), if *bad { t.bad } else { t.blue_text }),
            _ if seen.servers.iter().any(|s| s.link.is_some()) => (self.lang.port_hint().to_string(), t.sub),
            _ => return,
        };
        let w = g.width(&foot, Font::Label).min(W - 32.0);
        g.name(&foot, rect((W - w) / 2.0, 617.0, w + 2.0, 20.0), Font::Label, color);
    }

    fn draw_server(&self, g: &Gfx, i: usize, s: &Server) {
        let t = &self.theme;
        let card = rect(CARD.x, LIST + STEP * i as f32, CARD.w, CARD.h);
        g.fill(card, 16.0, t.panel);

        // 누를 수 있는 포트만 설정의 값처럼 파란 칸에 넣는다
        let port = self.port_area(i);
        let ink = if s.link.is_some() {
            g.fill(port, 10.0, if self.hover == Some(Ctl::Visit(i)) { t.chip_hot } else { t.chip });
            t.blue_text
        } else {
            t.text
        };
        g.text(&s.ports[0].to_string(), port, Font::Strong, Align::Center, ink);
        if s.ports.len() > 1 {
            let more = self.lang.more_ports(s.ports.len() - 1);
            g.text(&more, rect(port.x, port.y + 31.0, port.w, 16.0), Font::Axis, Align::Center, t.sub);
        }

        let x = port.x + port.w + 10.0;
        let stopping = self.servers.stopping.as_ref().is_some_and(|a| a.same(s));
        let right = if s.can_stop() { self.area(Ctl::Halt(i)).x - 8.0 } else { END };
        // 끌지 묻는 동안에는 단추가 넓어져서 메모리를 적을 자리가 없다
        let used = s.memory.filter(|m| *m > 0 && !self.asks(i)).map(size).unwrap_or_default();
        let ink = if self.servers.leaf == 0 && i == 0 { t.blue_text } else { t.text };
        let end = right - if used.is_empty() { 0.0 } else { g.width(&used, Font::Label) + 8.0 };
        g.text(&used, rect(right - 80.0, card.y + 9.0, 80.0, 22.0), Font::Label, Align::Right, ink);
        // 이름을 다 적고도 자리가 남으면 옆에 종류를 적는다
        let kind = s.kind.map(|k| self.lang.server_label(k)).map(|k| (k, g.width(k, Font::Small)));
        // 프로젝트 폴더를 찾았으면 그 이름은 번역하지 않는다.
        let name = if s.kind.is_some() { &s.name } else { self.lang.server_label(&s.name) };
        let named = g.width(name, Font::Name) + 1.0;
        g.name(name, rect(x, card.y + 9.0, named.min(end - x), 22.0), Font::Name, t.text);
        if let Some((kind, _)) = kind.filter(|(_, w)| x + named + 6.0 + w <= end) {
            g.text(kind, rect(x + named + 6.0, card.y + 10.0, end, 22.0), Font::Small, Align::Left, t.sub);
        }
        g.name(&about(self.lang, s), rect(x, card.y + 30.0, right - x, 19.0), Font::Label, t.sub);

        if stopping {
            return g.text(self.lang.stopping(), self.area(Ctl::Halt(i)), Font::Label, Align::Center, t.sub);
        }
        if !s.can_stop() {
            return;
        }
        let (c, asks) = (Ctl::Halt(i), self.asks(i));
        let (a, hot) = (self.area(c), self.hover == Some(c));
        let (words, ink) =
            if asks { (self.lang.confirm_stop(), t.bad) } else { (self.lang.stop(), if hot { t.bad } else { t.sub }) };
        g.fill(a, 10.0, if asks { alpha(t.bad, if hot { 0.2 } else { 0.12 }) } else { t.well });
        g.text(words, a, Font::Label, Align::Center, if self.enabled(c) { ink } else { t.off });
    }

    fn draw_no_server(&self, g: &Gfx) {
        let t = &self.theme;
        let mid = W / 2.0;
        g.fill(rect(mid - 46.0, 303.0, 92.0, 16.0), 8.0, alpha(t.blue, 0.2));
        pet::draw_still(g, self.host(), (mid, 300.0), (-2.6, 2.6), true);
        let line = |y: f32, s: &str, font, c| g.text(s, rect(0.0, y, W, 24.0), font, Align::Center, c);
        line(338.0, self.lang.no_servers(), Font::Head, t.text);
        line(368.0, self.lang.server_intro(), Font::Small, t.sub);
        line(388.0, self.lang.server_intro_more(), Font::Small, t.sub);
    }
}

/// 이름 아래에 적는 한 줄: 켠 곳과, 켜진 지 얼마나 됐는지
fn about(lang: Lang, s: &Server) -> String {
    let by = match &s.by {
        By::App(app) => lang.started_by(lang.app_label(app)),
        By::Shell => lang.shell().into(),
        By::Windows => lang.windows().into(),
        By::Unknown => lang.unknown().into(),
        By::Service => lang.service().into(),
        By::Docker => lang.docker().into(),
        By::Wsl => lang.wsl().into(),
    };
    format!("{by} · {}", ago(lang, s.age))
}

fn ago(lang: Lang, seconds: u64) -> String {
    match seconds / 60 {
        0 => lang.just_now().into(),
        m @ 1..60 => lang.uptime_minutes(m),
        m @ 60..1440 => lang.uptime_hours(m / 60),
        m => lang.uptime_days(m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 한_줄로_알려_준다() {
        let mut s = Server {
            pid: 1,
            born: 0,
            ports: vec![3000],
            link: None,
            name: "shop".into(),
            kind: Some("Next.js"),
            by: By::App("IntelliJ IDEA".into()),
            age: 59,
            memory: None,
        };
        assert_eq!(about(Lang::Ko, &s), "IntelliJ IDEA에서 켬 · 방금");
        (s.by, s.age) = (By::Service, 60 * 60 * 25);
        assert_eq!(about(Lang::Ko, &s), "Windows 서비스 · 1일째");
        assert_eq!(about(Lang::En, &s), "Windows service · 1d");
        assert_eq!(
            (ago(Lang::Ko, 60).as_str(), ago(Lang::Ko, 3_599).as_str(), ago(Lang::Ko, 3_600).as_str()),
            ("1분째", "59분째", "1시간째")
        );
    }
}
