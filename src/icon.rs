//! 트레이와 작업 표시줄 아이콘의 그림. 고른 캐릭터가 물에 떠 있다. 캐릭터가 없으면 번개를 그린다.
//!
//! 트레이에서는 메모리만큼 물이 찬다. 기준을 넘으면 물이 주황색이 되고, 꺼 두면 물은 회색이 되고 캐릭터는 잔다.
//! 작업 표시줄의 창 아이콘과, 물 높이를 보이지 않기로 한 트레이 아이콘은 물 높이가 그대로다(`CALM`).
//!
//! 트레이 아이콘은 메모리가 바뀔 때마다 다시 그린다. 그때마다 할 일을 줄이려고 캐릭터는 고를 때 한 번만 그려 둔다.

use crate::gfx::Gfx;
use crate::pet::{self, Look, Pet};

/// 그림의 자리는 모두 가로세로 256칸을 기준으로 적는다
const SIDE: f32 = 256.0;
/// 한 픽셀을 가로세로로 나눠서 볼 칸 수. 나눠 본 색을 섞으면 가장자리가 부드럽다.
const FINE: usize = 4;
/// 캐릭터를 그려 둘 때의 물 높이. 실제 물이 가장 낮을 때보다 아래여서 위로 옮겨 쓰기만 하면 된다.
const DRAWN: f32 = 246.0;

/// 아이콘에 담을 물. 메모리 사용률(%)과, 기준을 넘었는지.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Level {
    pub percent: u8,
    pub over: bool,
}

/// 메모리를 따라가지 않는 아이콘의 물. 실행 파일의 아이콘과 같은 높이다.
pub const CALM: Level = Level { percent: 42, over: false };

/// 아이콘에 넣으려고 그려 둔 캐릭터
pub struct Swimmer {
    /// 아이콘의 한 변(픽셀)
    size: usize,
    /// 자는 모습과 깨어 있는 모습. 색에 투명도가 곱해진 픽셀이다.
    looks: [Vec<u8>; 2],
}

impl Swimmer {
    /// 물이 차오르면 캐릭터도 올라가므로 머리 위를 비워 둔다. 물 높이가 그대로인 그림(`calm`)의 비오리는 실행 파일의
    /// 아이콘만큼 크게 그린다. 다른 캐릭터는 지금도 옆이 꽉 차서 키우면 잘린다.
    pub fn new(g: &Gfx, look: Look, size: usize, calm: bool) -> Option<Swimmer> {
        let z = (size * FINE) as f32 / SIDE;
        let (aside, big) = match look.pet {
            // 부리와 날개까지 다 담으면 얼굴이 작아져서, 얼굴이 가운데에 오게 하고 날개 끝은 자른다
            Pet::Biori if calm => (6.0, 8.2),
            Pet::Biori => (5.8, 6.6),
            Pet::Duck => (0.0, 6.4),
            _ => (0.0, 6.2),
        };
        let big = big * z;
        let at = (SIDE / 2.0 * z + aside * big, DRAWN * z);
        let side = (size * FINE) as i32;
        let draw = |awake| {
            let still = |g: &Gfx| {
                pet::draw_still(g, look, at, (big, big), awake);
                Ok(())
            };
            g.pixels((side, side), 96, still).ok()
        };
        Some(Swimmer { size, looks: [draw(false)?, draw(true)?] })
    }

    /// 물 높이가 `line` 일 때 (`x`, `y`) 칸에 보이는 색과 투명도
    fn seen(&self, (x, y): (usize, usize), line: f32, awake: bool) -> [f32; 4] {
        let side = self.size * FINE;
        let y = y + ((DRAWN - line) * side as f32 / SIDE).round() as usize;
        let dot = self.looks[awake as usize].as_chunks::<4>().0.get(y * side + x);
        dot.map_or([0.0; 4], |&[b, g, r, a]| [r, g, b, a].map(f32::from))
    }
}

type Rgb = [f32; 3];

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16 & 255) as f32, (hex >> 8 & 255) as f32, (hex & 255) as f32]
}

fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

/// 캐릭터 뒤의 하늘과 물 한 점의 색
fn afloat(swimmer: &Swimmer, spot: (usize, usize), (x, y): (f32, f32), on: bool, level: Level) -> Rgb {
    let (sky, sea) = match (on, level.over) {
        (false, _) => ([rgb(0xC3CAD4), rgb(0xAEB7C3)], [rgb(0x8A95A3), rgb(0x6B7582)]),
        (_, true) => ([rgb(0xFFE3D6), rgb(0xFFC3A6)], [rgb(0xE8622C), rgb(0xCF4313)]),
        _ => ([rgb(0xCFE6FF), rgb(0x9CCBFF)], [rgb(0x3F8CFA), rgb(0x1552CF)]),
    };
    let line = 236.0 - 0.95 * level.percent as f32;
    if y > line + 1.5 + 8.0 * (x / 38.0 + 0.1).sin() {
        let top = line - 10.0;
        return blend(sea[0], sea[1], (y - top) / (SIDE - top));
    }
    let sky = blend(sky[0], sky[1], y / 170.0);
    let [r, g, b, a] = swimmer.seen(spot, line, on);
    std::array::from_fn(|i| sky[i] * (1.0 - a / 255.0) + [r, g, b][i])
}

const BOLT: [(f32, f32); 6] =
    [(142.8, 36.0), (65.6, 140.8), (120.8, 140.8), (109.6, 220.0), (190.4, 109.6), (135.2, 109.6)];

/// 물에 잠긴 번개 한 점의 색
fn bolt((x, y): (f32, f32), on: bool, level: Level) -> Rgb {
    // 점에서 옆으로 그은 선이 변을 홀수 번 지나면 도형 안이다
    let edges = (0..BOLT.len()).map(|i| (BOLT[i], BOLT[(i + 1) % BOLT.len()]));
    let crosses =
        |&(a, b): &((f32, f32), (f32, f32))| (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0;
    if edges.filter(crosses).count() % 2 == 1 {
        return rgb(0xFFFFFF);
    }
    let [sky, top, low] = match (on, level.over) {
        (false, _) => [0xB8C0CB, 0x8E9AA9, 0x5F6B78],
        (_, true) => [0xFFB898, 0xE8622C, 0xCF4313],
        _ => [0x89BEFF, 0x3F8CFA, 0x1552CF],
    }
    .map(rgb);
    let surface = SIDE - 2.4 * level.percent as f32 - 10.0 * ((x - 12.0) / 42.0).sin();
    if y < surface {
        sky
    } else {
        blend(top, low, y / SIDE)
    }
}

/// 둥근 모서리 안쪽인지
fn inside((x, y): (f32, f32)) -> bool {
    const ROUND: f32 = 60.0;
    let out = |v: f32| (ROUND - v).max(v - (SIDE - ROUND)).max(0.0);
    out(x).hypot(out(y)) <= ROUND
}

/// 한 변이 `size` 픽셀인 그림(파랑, 초록, 빨강, 투명도). 캐릭터는 같은 크기로 그려 둔 것이어야 한다.
pub fn paint(size: usize, on: bool, level: Level, swimmer: Option<&Swimmer>) -> Vec<u8> {
    let swimmer = swimmer.filter(|s| s.size == size);
    let at = |spot: usize| (spot as f32 + 0.5) * SIDE / (size * FINE) as f32;
    let mut pixels = Vec::with_capacity(size * size * 4);
    for (row, column) in (0..size).flat_map(|row| (0..size).map(move |column| (row, column))) {
        let (mut sum, mut count) = ([0.0; 3], 0);
        for part in 0..FINE * FINE {
            let spot = (column * FINE + part % FINE, row * FINE + part / FINE);
            let place = (at(spot.0), at(spot.1));
            if inside(place) {
                let color = match swimmer {
                    Some(s) => afloat(s, spot, place, on, level),
                    None => bolt(place, on, level),
                };
                sum.iter_mut().zip(color).for_each(|(s, c)| *s += c);
                count += 1;
            }
        }
        let [r, g, b] = sum.map(|s| (s / count.max(1) as f32).round() as u8);
        pixels.extend([b, g, r, (count * 255 / (FINE * FINE)) as u8]);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Picture;

    fn swimmer(pet: Pet, size: usize, calm: bool) -> Swimmer {
        Swimmer::new(&Gfx::new(crate::i18n::Lang::Ko).unwrap(), Look { pet, tint: None, own: None }, size, calm)
            .unwrap()
    }

    /// 왼쪽 가장자리에서 물이 찬 줄의 수. 캐릭터도 번개도 여기까지는 오지 않는다.
    fn depth(size: usize, pixels: &[u8]) -> usize {
        (0..size).filter(|y| pixels[(y * size + 1) * 4 + 2] < 100).count()
    }

    #[test]
    fn 메모리만큼_물이_찬다() {
        let biori = swimmer(Pet::Biori, 32, false);
        for (who, step) in [(None, 5), (Some(&biori), 2)] {
            let heights = [10, 30, 50, 70, 90].map(|percent| {
                let pixels = paint(32, true, Level { percent, over: false }, who);
                assert_eq!(pixels.len(), 32 * 32 * 4);
                assert_eq!((pixels[3], pixels[(16 * 32 + 1) * 4 + 3]), (0, 255), "모서리는 비고 안쪽은 찬다");
                depth(32, &pixels)
            });
            assert!(heights.windows(2).all(|h| h[1] >= h[0] + step), "{heights:?}");
        }
    }

    #[test]
    fn 켜졌는지와_넘었는지가_색으로_보인다() {
        let duck = swimmer(Pet::Duck, 16, false);
        for who in [None, Some(&duck)] {
            let look = |on, over| paint(16, on, Level { percent: 80, over }, who)[(14 * 16 + 8) * 4..][..3].to_vec();
            let all = [look(true, false), look(true, true), look(false, true)];
            assert!(all[0][0] > all[0][2] && all[1][2] > all[1][0], "{all:?}");
            assert!(all[2].iter().max().unwrap() - all[2].iter().min().unwrap() < 40, "{all:?}");
            assert_eq!(look(false, false), look(false, true));
        }
    }

    #[test]
    fn 캐릭터마다_그림이_다르고_물을_따라_오르내린다() {
        let g = Gfx::new(crate::i18n::Lang::Ko).unwrap();
        let at = |percent, who: &Swimmer| paint(24, true, Level { percent, over: false }, Some(who));
        let nobody = Swimmer { size: 24, looks: [(); 2].map(|_| vec![0; 96 * 96 * 4]) };
        let mut all = vec![at(42, &nobody)];
        let own = Picture::parse(&[&[2, 0, 0, 0, 1, 0, 0, 0][..], &[0, 0, 255, 255, 0, 255, 0, 255]].concat());
        for pet in Pet::ALL.into_iter().filter(|p| *p != Pet::None) {
            let who = |tint| Swimmer::new(&g, Look { pet, tint, own: own.as_ref() }, 24, false).unwrap();
            let plain = who(None);
            all.push(at(42, &plain));
            all.extend(pet.color().map(|_| at(42, &who(Some(0xFF9EB5)))));
            // 캐릭터가 처음 나오는 줄
            let top = |percent| {
                let (with, without) = (at(percent, &plain), at(percent, &nobody));
                with.iter().zip(without).position(|(a, b)| a.abs_diff(b) > 40).map(|i| i / (24 * 4))
            };
            assert!(top(20) > top(80) && top(80).is_some(), "{pet:?} {:?} {:?}", top(20), top(80));
        }
        let kinds = all.len();
        all.sort();
        all.dedup();
        assert_eq!((all.len(), kinds), (18, 18));
    }

    #[test]
    fn 내_그림은_아주_길쭉해도_보인다() {
        let g = Gfx::new(crate::i18n::Lang::Ko).unwrap();
        for (w, h) in [(256, 16), (256, 64), (64, 64), (16, 256)] {
            let file = [&(w as u32).to_le_bytes()[..], &(h as u32).to_le_bytes(), &[200, 0, 200, 255].repeat(w * h)];
            let own = Picture::parse(&file.concat());
            for (size, calm) in [(16, false), (16, true), (32, true)] {
                let who = Swimmer::new(&g, Look { pet: Pet::Own, tint: None, own: own.as_ref() }, size, calm).unwrap();
                for percent in [0, 42, 100] {
                    let pixels = paint(size, true, Level { percent, over: false }, Some(&who));
                    // 그림의 색은 초록이 가장 적다. 하늘과 물은 빨강이 가장 적다.
                    let seen = pixels.as_chunks::<4>().0.iter().filter(|[_, g, r, _]| r > g).count();
                    assert!(seen >= size / 4, "{w}x{h} {size} {percent}% {seen}");
                }
            }
        }
    }

    #[test]
    fn 크기가_다르면_캐릭터를_쓰지_않는다() {
        let duck = swimmer(Pet::Duck, 16, false);
        assert_eq!(paint(20, true, CALM, Some(&duck)), paint(20, true, CALM, None));
    }

    /// 그림을 크기별로 늘어놓아 눈으로 볼 때 쓴다: TRAY_SHOTS=폴더 cargo test --lib 아이콘_그림을 -- --ignored
    #[test]
    #[ignore]
    fn 아이콘_그림을_남긴다() {
        let to = std::path::PathBuf::from(std::env::var("TRAY_SHOTS").unwrap());
        let over = |percent| Level { percent, over: percent > 75 };
        for size in [16, 20, 24, 32, 48, 128] {
            for pet in Pet::ALL.into_iter().filter(|p| *p != Pet::Own) {
                let [low, calm] = [false, true].map(|calm| (pet != Pet::None).then(|| swimmer(pet, size, calm)));
                let shots = [0, 35, 60, 90, 100].map(|p| (true, over(p), &low));
                let rest = [(false, over(60), &low), (true, CALM, &calm), (false, CALM, &calm)];
                for (i, (on, level, who)) in shots.into_iter().chain(rest).enumerate() {
                    let pixels = paint(size, on, level, who.as_ref());
                    std::fs::write(to.join(format!("{}-{size}-{i}.bgra", pet.key())), pixels).unwrap();
                }
            }
        }
    }
}
