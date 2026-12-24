//! 캐릭터가 언제 무엇을 할지 정한다. 부스트를 시작하면 저마다의 동작을 하고, 끝날 때까지 가운데 동작을 되풀이한다.
//! 할 일이 없으면 가만히 있어서 다시 그리지 않아도 된다.

use super::moves::{Now, Span, Spray, BACK, GLAD};
use super::{octopus, Pet, Pose};
use crate::gfx::Gfx;

/// 마우스가 떠난 뒤 문어가 다시 숨으러 갈 때까지
const LINGER: f32 = 900.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scene {
    /// 가만히 떠 있다. 문어는 숨어 있다.
    Rest,
    /// 부스트를 시작했거나, 마치고 기뻐하는 중
    Act,
    // 문어의 숨바꼭질: 들켰다, 나와 있다, 숨으러 간다
    Found,
    Out,
    Leave,
}

pub struct Actor {
    pet: Pet,
    scene: Scene,
    now: Now,
    /// 부스트하는 중인지와, 마지막으로 해냈는지
    busy: bool,
    won: bool,
    /// 기뻐하는 중에 또 부스트해서, 소품을 치우고 다시 시작해야 하는지
    again: bool,
    /// 마우스가 올라와 있는지
    seen: bool,
    /// 숨바꼭질을 하는지. 위젯에서만 숨는다.
    hides: bool,
    /// 문어가 숨은 자리
    spot: usize,
    pub spray: Spray,
}

impl Actor {
    pub fn new(hides: bool) -> Self {
        let now = Now { t: 0.0, all: 0.0, won: false };
        Actor {
            pet: Pet::None,
            scene: Scene::Rest,
            now,
            busy: false,
            won: false,
            again: false,
            seen: false,
            hides,
            spot: 0,
            spray: Spray::new(),
        }
    }

    /// 다른 캐릭터로 바꾼다. 하던 동작은 그만둔다.
    pub fn wear(&mut self, pet: Pet) {
        if std::mem::replace(&mut self.pet, pet) != pet {
            self.settle();
        }
    }

    fn seeks(&self) -> bool {
        self.hides && self.pet == Pet::Octopus
    }

    fn turn_to(&mut self, scene: Scene) {
        (self.scene, self.again) = (scene, false);
        self.now = Now { t: 0.0, all: 0.0, won: !self.busy && self.won };
    }

    /// 부스트를 시작했다
    pub fn begin(&mut self) {
        self.busy = true;
        let done = self.pet.act().is_some_and(|act| self.now.t >= act.plan.busy);
        match self.scene {
            Scene::Act if done => self.bow(),
            Scene::Act => {}
            _ => self.turn_to(Scene::Act),
        }
    }

    /// 부스트가 끝났다. 하던 동작은 마저 한다.
    pub fn end(&mut self, won: bool) {
        (self.busy, self.won) = (false, won);
        if !self.again {
            self.now.won = won;
        }
    }

    /// 소품을 치우는 때로 건너뛰고, 다 치우면 처음부터 다시 한다
    fn bow(&mut self) {
        self.again = true;
        if let Some(act) = self.pet.act() {
            self.now.t = self.now.t.max(act.plan.busy + GLAD);
        }
    }

    /// 마우스가 위젯에 올라오거나 떠났다
    pub fn notice(&mut self, seen: bool) {
        self.seen = seen;
        if self.seeks() && seen && self.scene == Scene::Rest {
            self.turn_to(Scene::Found);
        }
    }

    /// 움직임 없이 제자리에 둔다
    pub fn settle(&mut self) {
        self.spray.clear();
        self.turn_to(if self.seeks() && self.seen { Scene::Out } else { Scene::Rest });
    }

    /// `dt` 초만큼 움직인다. 아직 움직이는 중이면 true.
    pub fn step(&mut self, dt: f32) -> bool {
        let wet = self.spray.step(dt);
        let ms = dt * 1_000.0;
        let from = self.now.t;
        self.now.t += ms;
        self.now.all += ms;
        let span = Span { from, to: self.now.t };
        match self.scene {
            Scene::Rest => {
                self.now.t = 0.0;
                return wet;
            }
            Scene::Act => self.perform(span),
            Scene::Found => {
                octopus::surprise(span, true, &mut self.spray);
                if self.now.t >= octopus::FOUND {
                    self.turn_to(Scene::Out);
                }
            }
            Scene::Out if self.seen => {
                self.now.t = 0.0;
                return wet; // 마우스가 있는 동안에는 가만히 떠 있다
            }
            Scene::Out if self.now.t >= LINGER => self.sneak(),
            Scene::Out => {}
            Scene::Leave => {
                octopus::surprise(span, false, &mut self.spray);
                if self.now.t >= octopus::LEAVE {
                    self.turn_to(if self.seen { Scene::Found } else { Scene::Rest });
                }
            }
        }
        true
    }

    /// 다음 자리에 숨으러 간다
    fn sneak(&mut self) {
        self.spot += 1;
        self.turn_to(Scene::Leave);
    }

    fn perform(&mut self, span: Span) {
        let Some(act) = self.pet.act() else { return self.turn_to(Scene::Rest) };
        (act.spray)(self.now, span, &mut self.spray);
        let plan = &act.plan;
        if self.busy && self.now.t < plan.busy {
            while self.now.t >= plan.turn {
                self.now.t -= plan.lap;
            }
        }
        if self.now.t >= plan.busy + GLAD + BACK {
            match (self.again, self.seeks()) {
                (true, _) => self.turn_to(Scene::Act),
                (_, true) if self.seen => self.turn_to(Scene::Out),
                (_, true) => self.sneak(),
                _ => self.turn_to(Scene::Rest),
            }
        }
    }

    /// 지금 모습. 깨어 있지 않으면 눈을 감는다.
    pub fn pose(&self, awake: bool) -> Pose {
        match (self.scene, self.pet.act()) {
            (Scene::Act, Some(act)) if self.hides => (act.pose)(self.now),
            (Scene::Act, Some(act)) => octopus::dive((act.pose)(self.now)),
            (Scene::Found, _) => octopus::found(self.spot, self.now.t),
            (Scene::Leave, _) => octopus::leave(self.spot, self.now.t),
            (Scene::Rest, _) if self.seeks() => octopus::hide(self.spot, awake),
            _ => Pose::rest(self.pet, awake),
        }
    }

    /// 튀는 물방울을 그린다. `at` 은 캐릭터가 물에 닿는 자리다.
    pub fn draw_spray(&self, g: &Gfx, at: (f32, f32), size: f32) {
        self.spray.draw(g, at, size);
    }
}
