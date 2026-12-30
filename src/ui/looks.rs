//! 위젯 꾸미기 화면. 설정에서 들어온다. 고르면 떠 있는 위젯과 창의 캐릭터가 바로 바뀐다.

use super::view::{W, WHITE};
use super::widget::{sizes, SIZE_COUNT};
use super::*;
use crate::gfx::{alpha, mix, rect, rgb, Align, Font, Gfx, Rect};
use crate::pet::{self, Look};
use crate::picture;

const L: f32 = 24.0;
const R: f32 = W - 24.0;
/// 캐릭터를 고르는 칸
const TILE: (f32, f32) = ((R - L - BETWEEN * (COLUMNS - 1) as f32) / COLUMNS as f32, 96.0);
const COLUMNS: usize = 5;
const TILES: f32 = 146.0;
const BETWEEN: f32 = 8.0;
/// 색과 크기를 고르는 줄. 왼쪽에 이름을 적는다.
const PICK: f32 = L + 46.0;
const TINT_Y: f32 = 380.0;
const SIZE_AT: Rect = rect(PICK, 416.0, R - PICK, 36.0);
const SHOW: Rect = rect(16.0, 476.0, W - 32.0, 52.0);
const BACK: Rect = rect(L - 8.0, 98.0, 124.0, 32.0);

/// 고를 수 있는 색. 맨 앞은 원래 색이고, 맨 뒤에는 직접 고르는 칸이 하나 더 있다.
const TINTS: [Option<u32>; 7] =
    [None, Some(0xFFFFFF), Some(0xFF9EB5), Some(0xFFA45C), Some(0x8FD46B), Some(0x7CC7FF), Some(0xB79CFF)];
pub const TINT_COUNT: usize = TINTS.len() + 1;

#[derive(Clone, Copy)]
pub enum PictureError {
    Unreadable,
    Unsaved,
}

/// 창을 띄워서 고르는 것
#[derive(Clone, Copy, PartialEq)]
pub enum Ask {
    Picture,
    Tint,
}

/// 캐릭터가 꼭 있어야 하는 곳에서 `look` 대신 쓸 모습. 캐릭터나 그림이 없으면 비오리다.
pub fn host(look: Look) -> Look {
    let absent = look.pet == Pet::None || look.pet == Pet::Own && look.own.is_none();
    if absent {
        Look { pet: Pet::Biori, tint: None, own: None }
    } else {
        look
    }
}

impl App {
    /// 지금 고른 캐릭터
    pub fn look(&self) -> Look<'_> {
        Look { pet: self.s.pet, tint: self.s.tint, own: self.own.as_ref() }
    }

    /// 기록 화면에서 말하는 캐릭터. 위젯에 띄우지 않기로 했거나 그림이 없으면 비오리가 대신한다.
    pub fn host(&self) -> Look<'_> {
        host(self.look())
    }

    pub fn looks_area(&self, c: Ctl) -> Rect {
        match c {
            Ctl::Pet(p) => {
                let i = Pet::ALL.iter().position(|q| *q == p).unwrap_or(0);
                let (x, y) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
                rect(L + x * (TILE.0 + BETWEEN), TILES + y * (TILE.1 + BETWEEN), TILE.0, TILE.1)
            }
            Ctl::Tint(i) => {
                let step = (R - PICK - 28.0) / (TINT_COUNT - 1) as f32;
                rect(PICK + step * i as f32, TINT_Y - 14.0, 28.0, 28.0)
            }
            Ctl::Size(i) => {
                let w = SIZE_AT.w / SIZE_COUNT as f32;
                rect(SIZE_AT.x + w * i as f32, SIZE_AT.y, w, SIZE_AT.h)
            }
            Ctl::Back => BACK,
            Ctl::Widget => rect(SHOW.x + SHOW.w - 60.0, SHOW.y + 13.0, 44.0, 26.0),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn looks_enabled(&self, c: Ctl) -> bool {
        self.sheet == Sheet::Looks && (!matches!(c, Ctl::Tint(_)) || self.s.pet.color().is_some())
    }

    pub fn looks_activate(&mut self, c: Ctl) {
        self.trouble = None;
        match c {
            Ctl::Pet(Pet::Own) if self.taking.is_some() => return self.taking = Some(true), // 아직 가져오는 중
            // 그림이 아직 없거나, 이미 고른 「내 그림」을 다시 누르면 파일을 고른다
            Ctl::Pet(Pet::Own) if self.own.is_none() || self.s.pet == Pet::Own => return self.ask(Ask::Picture),
            Ctl::Pet(p) => {
                self.s.pet = p;
                self.taking = self.taking.map(|_| false);
            }
            Ctl::Tint(i) => match TINTS.get(i) {
                Some(tint) => self.s.tint = *tint,
                None => return self.ask(Ask::Tint),
            },
            Ctl::Size(i) => return self.choose_size(sizes(self.lang)[i].1),
            _ => return,
        }
        self.dress();
    }

    fn dress(&mut self) {
        self.widget.actor.wear(self.s.pet);
        self.actor.wear(self.s.pet);
        self.widget.stale();
        self.change_icons();
        self.changed();
    }

    /// 고른 그림을 가져온 뒤. 그사이 다른 캐릭터를 골랐으면 그대로 둔다.
    pub fn took(&mut self, picture: Taken) {
        let wear = self.taking.take() == Some(true);
        match picture {
            Taken::Saved(file) => {
                self.own = Picture::parse(&file);
                if wear {
                    self.s.pet = Pet::Own;
                    // 색을 고르는 줄이 없어진다
                    if self.sheet == Sheet::Looks && self.focus.is_some_and(|c| !self.enabled(c)) {
                        self.focus = Some(Ctl::Pet(Pet::Own));
                    }
                }
                self.dress();
            }
            Taken::Unreadable => self.trouble = Some(PictureError::Unreadable),
            Taken::Unsaved => self.trouble = Some(PictureError::Unsaved),
        }
        self.redraw();
        self.switch_if_idle();
    }

    /// 고르는 창은 상태를 놓은 뒤에 띄운다
    fn ask(&self, what: Ask) {
        win::post(self.hwnd, WM_APP_ASK, what as usize);
    }

    // --- 그리기 ---

    pub fn draw_looks(&self, g: &Gfx) {
        let t = &self.theme;
        if self.hover == Some(Ctl::Back) {
            g.fill(BACK, 12.0, t.panel);
        }
        page::chevron(g, (L + 4.0, BACK.mid().1 + 0.5), -1.0, t.text);
        g.text(self.lang.customize_widget(), rect(L + 16.0, 102.0, 240.0, 24.0), Font::Head, Align::Left, t.text);
        for p in Pet::ALL {
            self.draw_tile(g, p);
        }

        let note = match self.taking {
            Some(_) => Some((self.lang.loading_image(), t.sub)),
            None => self.trouble.map(|error| {
                let message = match error {
                    PictureError::Unreadable => self.lang.unreadable(),
                    PictureError::Unsaved => self.lang.unsaved(),
                };
                (message, t.bad)
            }),
        };
        let label = |y: f32, s: &str| g.text(s, rect(L, y - 15.0, 44.0, 30.0), Font::Body, Align::Left, t.text);
        if self.s.pet.color().is_some() {
            label(TINT_Y, self.lang.color());
            self.draw_tints(g);
        } else {
            let usual = match self.s.pet {
                Pet::Own => self.lang.choose_again(),
                _ => self.lang.water_only(),
            };
            let (words, ink) = note.unwrap_or((usual, t.sub));
            g.text(words, rect(L, TINT_Y - 15.0, R - L, 30.0), Font::Small, Align::Left, ink);
        }

        label(SIZE_AT.y + SIZE_AT.h / 2.0, self.lang.size());
        g.fill(SIZE_AT, 11.0, t.well);
        for (i, (name, size)) in sizes(self.lang).into_iter().enumerate() {
            self.draw_choice(g, Ctl::Size(i), name, self.s.widget_size == size);
        }

        g.fill(SHOW, 18.0, t.panel);
        let name = rect(SHOW.x + 16.0, SHOW.y, 200.0, SHOW.h);
        g.text(self.lang.show_widget(), name, Font::Body, Align::Left, t.text);
        self.draw_switch(g, Ctl::Widget, self.knobs[5]);
        let note = note.filter(|_| self.s.pet.color().is_some());
        let (words, ink) = note.unwrap_or((self.lang.resize_hint(), t.sub));
        g.text(words, rect(0.0, 542.0, W, 20.0), Font::Small, Align::Center, ink);
    }

    fn draw_tile(&self, g: &Gfx, p: Pet) {
        let t = &self.theme;
        let (c, chosen) = (Ctl::Pet(p), self.s.pet == p);
        let a = self.area(c);
        g.fill(
            a,
            14.0,
            if chosen {
                t.chip
            } else if self.hover == Some(c) {
                t.well
            } else {
                t.panel
            },
        );
        if chosen {
            g.frame(a, 14.0, 2.0, t.blue);
        }
        let (x, y) = (a.x + a.w / 2.0, a.y + 56.0);
        match p {
            Pet::None => g.line((x - 7.0, y - 12.0), (x + 7.0, y - 12.0), 2.4, t.off),
            Pet::Own if self.own.is_none() => {
                g.frame(rect(x - 15.0, y - 27.0, 30.0, 30.0), 10.0, 1.8, t.off);
                g.line((x - 6.0, y - 12.0), (x + 6.0, y - 12.0), 2.0, t.sub);
                g.line((x, y - 18.0), (x, y - 6.0), 2.0, t.sub);
            }
            _ => {
                let tint = self.s.tint.filter(|_| chosen);
                g.fill(rect(x - 22.0, y - 2.0, 44.0, 8.0), 4.0, alpha(t.blue, 0.22));
                let look = Look { pet: p, tint, own: self.own.as_ref() };
                pet::draw_still(g, look, (x, y - 4.0), (1.45, 1.45), true);
            }
        }
        let ink = if chosen { t.blue_text } else { t.sub };
        g.text(p.name(self.lang), rect(a.x, a.y + 70.0, a.w, 20.0), Font::Label, Align::Center, ink);
    }

    fn draw_tints(&self, g: &Gfx) {
        let t = &self.theme;
        let own = self.s.tint.filter(|c| !TINTS.contains(&Some(*c)));
        for i in 0..TINT_COUNT {
            let c = Ctl::Tint(i);
            let at = self.area(c).mid();
            let color = TINTS.get(i).map_or(own, |c| c.or(self.s.pet.color()));
            let chosen = TINTS.get(i).map_or(own.is_some(), |c| *c == self.s.tint);
            if chosen {
                g.dot(at, 15.5, t.blue);
                g.dot(at, 13.5, t.sheet);
            } else if self.hover == Some(c) {
                g.dot(at, 14.5, t.track);
            }
            match color {
                Some(c) => {
                    g.dot(at, 11.0, mix(rgb(c), rgb(0), 0.12));
                    g.dot(at, 10.2, rgb(c));
                }
                None => {
                    // 직접 고르는 칸
                    for (k, c) in [0xFF7E8A, 0xFFC94D, 0x7CCB62, 0x5AB0FF, 0xA98BFF].into_iter().enumerate() {
                        let turn = (k as f32 * 72.0 - 90.0).to_radians();
                        g.dot((at.0 + 6.2 * turn.cos(), at.1 + 6.2 * turn.sin()), 4.2, rgb(c));
                    }
                    g.dot(at, 3.6, WHITE);
                }
            }
        }
    }
}

/// 그림이나 색을 고르는 창을 띄운다. 그동안에는 새 버전으로 바꾸지 않는다.
pub fn choose(hwnd: HWND, what: usize) {
    let Some(first) = app(|a| {
        let first = !std::mem::replace(&mut a.menu_open, true);
        first.then(|| (a.s.tint.or(a.s.pet.color()).unwrap_or(0), a.palette, a.lang))
    }) else {
        return;
    };
    let Some((now, mut palette, lang)) = first else { return }; // 이미 고르는 중
    if what == Ask::Picture as usize {
        if let Some(path) = picture::choose(hwnd, lang) {
            app(|a| {
                a.taking = Some(true);
                a.behind(move || News::Picture(picture::take(&path)));
                a.redraw();
            });
        }
    } else {
        let picked = hooks::tint().or_else(|| choose_tint(hwnd, now, &mut palette));
        app(|a| {
            a.palette = palette;
            if picked.is_some() {
                a.s.tint = picked;
                a.dress();
            }
        });
    }
    app(|a| {
        a.menu_open = false;
        a.switch_if_idle();
    });
}

/// Windows는 빨강과 파랑의 자리가 반대다
fn swap(c: u32) -> u32 {
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF
}

/// 색 고르는 창에 처음 채워 둘 내 색
pub fn palette() -> [COLORREF; 16] {
    std::array::from_fn(|i| COLORREF(swap(TINTS.get(i).copied().flatten().unwrap_or(0xFFFFFF))))
}

/// 창에서 더한 내 색은 `palette`에 남는다
fn choose_tint(hwnd: HWND, now: u32, palette: &mut [COLORREF; 16]) -> Option<u32> {
    win::pick_color(hwnd, COLORREF(swap(now)), palette).map(|c| swap(c.0))
}
