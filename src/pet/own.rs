//! 사용자가 고른 그림. 어떤 그림이든 통통 튀다가 한 바퀴 돈다.

use super::moves::*;
use super::{Part, Pose, SIDES};

pub const ACT: Act = Act { plan: Plan { turn: 1_500.0, lap: 1_000.0, busy: BUSY }, pose, spray };
const BUSY: f32 = 3_000.0;
/// 한 번 튀는 시간
const HOP: f32 = 500.0;

fn pose(Now { t, won, .. }: Now) -> Pose {
    let of = Pose::of(Part::Plain);
    if t < BUSY {
        let u = t / HOP % 1.0;
        let low = (1.0 - u.min(1.0 - u) / 0.14).max(0.0) * part(t, 0.0, 60.0);
        let tilt = 7.0 * (t / HOP * std::f32::consts::PI).sin();
        return Pose { y: -12.0 * hop(u), tall: 1.0 - 0.16 * low, wide: 1.0 + 0.1 * low, tilt, ..of };
    }
    if !won {
        return of;
    }
    let u = t - BUSY;
    let k = part(u, 0.0, 720.0);
    let tall = match u {
        u if u > 720.0 => 1.0 - 0.14 * (-(u - 720.0) / 100.0).exp(),
        u => 0.84 + 0.16 * part(u, 0.0, 80.0),
    };
    Pose { y: -17.0 * hop(k), tilt: 360.0 * (ease(k) - 1.0), tall, ..of }
}

fn spray(now: Now, span: Span, s: &mut Spray) {
    let hops = span.every((HOP / 2.0, BUSY), HOP).count();
    let end = now.won && span.once(BUSY + 720.0);
    for side in SIDES {
        s.splash(4 * hops, 8.0 * side);
        s.splash(if end { 6 } else { 0 }, 9.0 * side);
    }
}
