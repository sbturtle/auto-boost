//! 사용자가 고른 그림. 작게 줄여서 이 PC에만 저장하고, 원본은 건드리지 않는다.
//! `%LOCALAPPDATA%\AutoBoost\picture.bin` 에 너비, 높이(4바이트씩)와 픽셀(파랑, 초록, 빨강, 투명도)을 그대로 적는다.

use crate::{hooks, i18n::Lang, settings};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;

/// 저장하는 그림의 긴 쪽 길이
const SIDE: i32 = 256;

pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// 색에 투명도를 미리 곱한 픽셀
    pub pixels: Vec<u8>,
    /// 화면에 그릴 크기로 줄여 둔 것. 물결이 움직이는 동안 같은 크기로 계속 그린다.
    small: RefCell<Vec<Rc<Picture>>>,
}

pub fn path() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("AutoBoost").join("picture.bin");
    Some(p).filter(|p| hooks::mine(p))
}

impl Picture {
    fn new(w: usize, h: usize, mut pixels: Vec<u8>) -> Option<Self> {
        let good = w > 0 && h > 0 && w.max(h) <= SIDE as usize && pixels.len() == w * h * 4;
        soak(&mut pixels);
        good.then(|| Picture { w, h, pixels, small: RefCell::default() })
    }

    pub fn load() -> Option<Self> {
        Self::parse(&std::fs::read(path()?).ok()?)
    }

    pub fn parse(file: &[u8]) -> Option<Self> {
        let (w, rest) = file.split_first_chunk::<4>()?;
        let (h, pixels) = rest.split_first_chunk::<4>()?;
        Self::new(u32::from_le_bytes(*w) as usize, u32::from_le_bytes(*h) as usize, pixels.to_vec())
    }

    fn format(&self) -> Vec<u8> {
        [&(self.w as u32).to_le_bytes()[..], &(self.h as u32).to_le_bytes(), &self.pixels].concat()
    }

    fn save(&self) -> bool {
        path().is_some_and(|p| settings::write(&p, &self.format()))
    }

    /// 너비를 `w` 픽셀로 줄인 그림
    pub fn fit(&self, w: usize) -> Rc<Picture> {
        let mut small = self.small.borrow_mut();
        if let Some(p) = small.iter().find(|p| p.w == w) {
            return p.clone();
        }
        let p = Rc::new(self.shrink(w, (self.h * w).div_ceil(self.w).max(1)));
        small.truncate(3);
        small.insert(0, p.clone());
        p
    }

    /// 한 픽셀에 들어가는 원래 픽셀들의 평균을 낸다. 몇 개만 골라 쓰면 작은 크기에서 거칠어진다.
    fn shrink(&self, w: usize, h: usize) -> Picture {
        let mut pixels = Vec::with_capacity(w * h * 4);
        let span = |i: usize, to: usize, from: usize| {
            let start = i * from / to;
            start..((i + 1) * from).div_ceil(to).clamp(start + 1, from)
        };
        for y in 0..h {
            for x in 0..w {
                let (rows, columns) = (span(y, h, self.h), span(x, w, self.w));
                let count = (rows.len() * columns.len()) as u32;
                let mut sum = [0u32; 4];
                for at in rows.flat_map(|r| columns.clone().map(move |c| (r * self.w + c) * 4)) {
                    sum.iter_mut().zip(&self.pixels[at..at + 4]).for_each(|(s, p)| *s += *p as u32);
                }
                pixels.extend(sum.map(|s| ((s + count / 2) / count) as u8));
            }
        }
        Picture { w, h, pixels, small: RefCell::default() }
    }

    /// 투명한 그림은 빈 둘레를 잘라 내고, 사진처럼 꽉 찬 그림은 가운데를 동그랗게 오린다
    fn trim(self) -> Option<Picture> {
        let clear = |x: usize, y: usize| self.pixels[(y * self.w + x) * 4 + 3] < 8;
        let spots = || (0..self.h).flat_map(|y| (0..self.w).map(move |x| (x, y)));
        if !spots().any(|(x, y)| clear(x, y)) {
            return self.round();
        }
        let seen = || spots().filter(|&(x, y)| !clear(x, y));
        let (left, right) = (seen().map(|p| p.0).min()?, seen().map(|p| p.0).max()?);
        let (top, bottom) = (seen().map(|p| p.1).min()?, seen().map(|p| p.1).max()?);
        self.cut(left, top, right - left + 1, bottom - top + 1)
    }

    fn cut(&self, x: usize, y: usize, w: usize, h: usize) -> Option<Picture> {
        let row = |r: usize| &self.pixels[(r * self.w + x) * 4..(r * self.w + x + w) * 4];
        Picture::new(w, h, (y..y + h).flat_map(row).copied().collect())
    }

    fn round(&self) -> Option<Picture> {
        let side = self.w.min(self.h);
        let mut p = self.cut((self.w - side) / 2, (self.h - side) / 2, side, side)?;
        let r = side as f32 / 2.0;
        let rim = side as f32 * 0.06;
        for (i, px) in p.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((i % side) as f32 + 0.5 - r, (i / side) as f32 + 0.5 - r);
            let far = r - x.hypot(y);
            // 어두운 물에서도 보이게 흰 테를 두른다
            let (white, inside) = ((rim + 0.5 - far).clamp(0.0, 1.0), (far + 0.5).clamp(0.0, 1.0));
            for c in px.iter_mut() {
                *c = ((*c as f32 * (1.0 - white) + 255.0 * white) * inside).round() as u8;
            }
        }
        Some(p)
    }
}

/// 색에 투명도를 곱한다. Windows는 곱하지 않은 색을 주는데, 그대로 그리면 반투명한 가장자리가 하얗게 뜬다.
/// 곱해 둔 색은 투명도보다 클 수 없으므로, 큰 것이 하나라도 있으면 아직 곱하지 않은 그림이다.
fn soak(pixels: &mut [u8]) {
    let dots = pixels.as_chunks_mut::<4>().0;
    if dots.iter().any(|[b, g, r, a]| b.max(g).max(r) > a) {
        for [colors @ .., a] in dots {
            for c in colors {
                *c = ((*c as u32 * *a as u32 + 127) / 255) as u8;
            }
        }
    }
}

/// 고른 그림을 가져온 결과
pub enum Taken {
    /// 저장한 파일의 내용
    Saved(Vec<u8>),
    Unreadable,
    Unsaved,
}

/// 파일을 고르는 창을 띄운다. 취소하면 None
pub fn choose(owner: HWND, lang: Lang) -> Option<HSTRING> {
    hooks::picked().map(HSTRING::from).or_else(|| unsafe { ask(owner, lang) }.ok())
}

/// 고른 그림을 읽어서 저장한다. 느린 공유 폴더에 있으면 오래 걸리므로 다른 스레드에서 부른다.
pub fn take(path: &HSTRING) -> Taken {
    hooks::heavy();
    let read = unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let read = read(path).ok().flatten();
        if ready {
            CoUninitialize();
        }
        read
    };
    match read.and_then(Picture::trim) {
        Some(p) if p.save() => Taken::Saved(p.format()),
        Some(_) => Taken::Unsaved,
        None => Taken::Unreadable,
    }
}

unsafe fn ask(owner: HWND, lang: Lang) -> Result<HSTRING> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    let label = HSTRING::from(lang.pictures());
    let kinds = [COMDLG_FILTERSPEC {
        pszName: windows::core::PCWSTR(label.as_ptr()),
        pszSpec: w!("*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.webp;*.heic"),
    }];
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    d.SetTitle(&HSTRING::from(lang.pick_picture()))?;
    d.SetFileTypes(&kinds)?;
    d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT)?;
    d.Show(Some(owner))?;
    let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let path = HSTRING::from_wide(name.as_wide());
    CoTaskMemFree(Some(name.0 as _));
    Ok(path)
}

/// 탐색기의 미리 보기 그림을 받아 온다. 사진의 방향과 여러 파일 형식을 Windows가 알아서 맞춰 준다.
unsafe fn read(path: &HSTRING) -> Result<Option<Picture>> {
    let maker: IShellItemImageFactory = SHCreateItemFromParsingName(path, None)?;
    let bmp = maker.GetImage(SIZE { cx: SIDE, cy: SIDE }, SIIGBF_THUMBNAILONLY)?;
    let mut size = BITMAP::default();
    GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut size as *mut _ as _));
    let (w, h) = (size.bmWidth, size.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // 위에서부터 차례로
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let got = GetDIBits(dc, bmp, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bmp.into());
    if got == 0 {
        return Ok(None);
    }
    if pixels.iter().all(|c| *c == 0) {
        return Ok(None); // 아무것도 보이지 않는 그림
    }
    // 투명도가 없는 그림은 그 자리가 모두 0으로 온다
    let dots = pixels.as_chunks_mut::<4>().0;
    if dots.iter().all(|p| p[3] == 0) {
        dots.iter_mut().for_each(|p| p[3] = 255);
    }
    Ok(Picture::new(w as usize, h as usize, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: usize, h: usize, px: [u8; 4]) -> Picture {
        Picture::new(w, h, px.repeat(w * h)).unwrap()
    }

    #[test]
    fn 저장한_그림을_그대로_읽는다() {
        let p = plain(3, 2, [1, 2, 3, 255]);
        let q = Picture::parse(&p.format()).unwrap();
        assert_eq!((q.w, q.h, q.pixels), (3, 2, p.pixels.clone()));
        // 깨진 파일은 없는 것으로 친다
        for cut in [0, 5, 8, p.format().len() - 1] {
            assert!(Picture::parse(&p.format()[..cut]).is_none(), "{cut}");
        }
        assert!(Picture::parse(&[0xFF; 64]).is_none());
        assert!(Picture::parse(&[0; 8]).is_none());
    }

    #[test]
    fn 줄여도_색과_비율이_남는다() {
        let p = plain(200, 100, [10, 200, 30, 255]);
        for w in [1, 7, 34, 199, 200, 256] {
            let q = p.fit(w);
            assert_eq!((q.w, q.h), (w, (100 * w).div_ceil(200)));
            assert!(q.pixels.as_chunks::<4>().0.iter().all(|c| *c == [10, 200, 30, 255]), "{w}");
        }
    }

    #[test]
    fn 반투명한_가장자리의_색에_투명도를_곱한다() {
        let edge = [[0, 0, 255, 128], [0, 100, 200, 51], [9, 9, 9, 255], [255, 255, 255, 0]];
        let p = Picture::new(2, 2, edge.concat()).unwrap();
        let soaked = [[0, 0, 128, 128], [0, 20, 40, 51], [9, 9, 9, 255], [0, 0, 0, 0]].concat();
        assert_eq!(p.pixels, soaked);
        // 이미 곱해서 저장한 그림은 다시 곱하지 않는다. 예전 버전이 곱하지 않고 저장한 그림은 읽을 때 고쳐진다.
        assert_eq!(Picture::parse(&p.format()).unwrap().pixels, soaked);
        let old = [&2u32.to_le_bytes()[..], &2u32.to_le_bytes(), &edge.concat()].concat();
        assert_eq!(Picture::parse(&old).unwrap().pixels, soaked);
    }

    #[test]
    fn 투명한_둘레는_자르고_사진은_동그랗게() {
        let mut p = plain(40, 30, [0; 4]);
        for (x, y) in [(5, 10), (24, 19)] {
            p.pixels[(y * 40 + x) * 4..][..4].copy_from_slice(&[9, 9, 9, 200]);
        }
        let q = p.trim().unwrap();
        assert_eq!((q.w, q.h), (20, 10));
        assert!(plain(9, 9, [0; 4]).trim().is_none()); // 아무것도 안 보이는 그림

        let q = plain(100, 60, [10, 20, 30, 255]).trim().unwrap();
        assert_eq!((q.w, q.h), (60, 60));
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&q.pixels[(y * 60 + x) * 4..][..4]).unwrap();
        assert_eq!((at(0, 0), at(30, 30), at(30, 1)), ([0; 4], [10, 20, 30, 255], [255; 4]));
    }
}
