//! Direct2D 그리기 도우미. 좌표는 모두 배율 100% 기준이고 실제 배율은 `paint` 가 맞춘다.
//! 소프트웨어 렌더러를 써서 그래픽 드라이버를 불러오지 않는다(메모리 절약).

use crate::hooks;
use crate::picture::Picture;
use std::cell::Cell;
use std::mem::ManuallyDrop;
use std::ptr;
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
use windows_numerics::{Matrix3x2, Vector2};

// ---------------------------------------------------------------- 색과 좌표

pub type Color = D2D1_COLOR_F;

pub const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 255) as f32 / 255.0,
        g: ((hex >> 8) & 255) as f32 / 255.0,
        b: (hex & 255) as f32 / 255.0,
        a: 1.0,
    }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// 두 색 사이. `t` 가 0 이면 `a`, 1 이면 `b`.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let m = |a: f32, b: f32| a + (b - a) * t;
    Color { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn grow(&self, d: f32) -> Rect {
        rect(self.x - d, self.y - d, self.w + d * 2.0, self.h + d * 2.0)
    }
    pub fn mid(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    fn meets(&self, o: Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

fn pt((x, y): (f32, f32)) -> Vector2 {
    Vector2 { X: x, Y: y }
}

// ---------------------------------------------------------------- 글꼴

/// 화면에 쓰는 글자만 남긴 Pretendard. 앱 이름에 쓰는 600 굵기에는 자주 쓰는 한글이 다 있다. `assets/make_font.py` 로 만든다.
const FACES: [&[u8]; 3] = [
    include_bytes!("../assets/font-500.woff2"),
    include_bytes!("../assets/font-600.woff2"),
    include_bytes!("../assets/font-700.woff2"),
];
const FAMILY: PCWSTR = w!("AutoBoost Sans");

#[derive(Clone, Copy)]
pub enum Font {
    /// 메모리 사용률
    Huge,
    /// 사용률 옆의 % 기호
    Unit,
    /// 상태 한 줄
    Head,
    /// 값·버튼
    Strong,
    /// 문장
    Body,
    /// 보조 설명
    Small,
    /// 보조 설명 중 힘을 주는 것
    Label,
    /// 위젯의 사용률과 % 기호, 그 아래 한 줄
    Big,
    BigUnit,
    Tiny,
    /// 앱 이름
    Name,
    /// 부스트나 정리를 마친 결과
    Result,
    /// 그래프의 눈금
    Axis,
}

/// 굵기, 크기, 글자 사이
const STYLES: [(i32, f32, f32); 13] = [
    (700, 84.0, -3.4),
    (600, 34.0, 0.0),
    (700, 17.0, -0.2),
    (700, 15.0, 0.0),
    (500, 15.0, 0.0),
    (500, 13.0, 0.0),
    (600, 13.0, 0.0),
    (700, 34.0, -1.2),
    (600, 17.0, 0.0),
    (600, 12.5, -0.1),
    (600, 15.0, 0.0),
    (700, 21.0, -0.4),
    (500, 11.5, 0.0),
];

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

// ---------------------------------------------------------------- 그리기

/// 미리 그려 두는 메모리 화면. 창마다 하나씩 가진다.
pub struct Buffer {
    dc: HDC,
    pub bmp: HBITMAP,
    old: HGDIOBJ,
    size: (i32, i32),
}

impl Buffer {
    fn new(size: (i32, i32)) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0,
                biHeight: -size.1, // 위에서부터 차례로
                biPlanes: 1,
                biBitCount: 32, // 투명도까지 담는다
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut ptr::null_mut(), None, 0)?;
            let dc = CreateCompatibleDC(None);
            Ok(Buffer { dc, bmp, old: SelectObject(dc, bmp.into()), size })
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Path(ID2D1Geometry);

pub struct Gfx {
    d2d: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    dashed: ID2D1StrokeStyle,
    write: IDWriteFactory5,
    loader: IDWriteInMemoryFontFileLoader,
    fonts: Vec<IDWriteTextFormat>,
    tabular: IDWriteTypography,
    /// 앱 이름을 적는 글꼴
    names: IDWriteFont,
    /// 이번에 다시 그리는 곳
    dirty: Cell<Rect>,
}

impl Drop for Gfx {
    fn drop(&mut self) {
        let _ = unsafe { self.write.UnregisterFontFileLoader(&self.loader) };
    }
}

impl Gfx {
    pub fn new(lang: crate::i18n::Lang) -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                // 배율은 paint 에서 직접 곱한다
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            let brush = target.CreateSolidColorBrush(&rgb(0), None)?;
            let cap = |dash: Option<&[f32]>| {
                d2d.CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 10.0,
                        dashStyle: if dash.is_some() { D2D1_DASH_STYLE_CUSTOM } else { D2D1_DASH_STYLE_SOLID },
                        dashOffset: 0.0,
                    },
                    dash,
                )
            };
            let (round, dashed) = (cap(None)?, cap(Some(&[0.1, 3.4]))?);

            let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = write.CreateInMemoryFontFileLoader()?;
            write.RegisterFontFileLoader(&loader)?;
            let set = write.CreateFontSetBuilder()?;
            for face in FACES {
                // DirectWrite로 그리기 도구를 만들 때만 압축을 푼다. 소유자를 넘기지 않으면
                // 로더가 내용을 복사하므로 성공·실패 모두 원본 조각을 바로 반납할 수 있다.
                let stream =
                    write.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, face.as_ptr().cast(), face.len() as u32)?;
                let size = stream.GetFileSize()?;
                let (mut data, mut ctx) = (ptr::null_mut(), ptr::null_mut());
                stream.ReadFileFragment(&mut data, 0, size, &mut ctx)?;
                let file = loader.CreateInMemoryFontFileReference(&write, data, size as u32, None);
                stream.ReleaseFileFragment(ctx);
                set.AddFontFile(&file?)?;
            }
            let faces = write.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
            let mut fonts = vec![];
            for (weight, size, _) in STYLES {
                let f = write.CreateTextFormat(
                    FAMILY,
                    &faces,
                    DWRITE_FONT_WEIGHT(weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    match lang {
                        crate::i18n::Lang::Ko => w!("ko-KR"),
                        crate::i18n::Lang::En => w!("en-US"),
                    },
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                fonts.push(f);
            }
            let (mut at, mut found) = (0, BOOL(0));
            faces.FindFamilyName(FAMILY, &mut at, &mut found)?;
            let names = faces.GetFontFamily(at)?.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT(STYLES[Font::Name as usize].0),
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )?;
            // 1초마다 바뀌는 줄은 숫자 폭을 같게 해서 글자가 흔들리지 않게 한다
            let tabular = write.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            // 색 번짐이 없는 회색 다듬기. 물 위의 흰 글자에도 색 테두리가 생기지 않는다.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.SetTextRenderingParams(&write.cast::<IDWriteFactory2>()?.CreateCustomRenderingParams(
                1.8,
                0.5,
                0.6,
                0.0,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_GRID_FIT_MODE_DEFAULT,
            )?);
            let dirty = Cell::new(rect(0.0, 0.0, 0.0, 0.0));
            Ok(Gfx { d2d, target, brush, round, dashed, write, loader, fonts, tabular, names, dirty })
        }
    }

    /// `buffer` 의 `dirty` 부분만 그린다
    fn render(&self, buffer: &Buffer, dirty: RECT, dpi: u32, draw: impl FnOnce(&Gfx) -> Result<()>) -> Result<()> {
        let (w, h) = (dirty.right - dirty.left, dirty.bottom - dirty.top);
        let z = dpi as f32 / 96.0;
        let (x, y) = (dirty.left as f32, dirty.top as f32);
        self.dirty.set(rect(x / z, y / z, w as f32 / z, h as f32 / z));
        unsafe {
            self.target.BindDC(buffer.dc, &dirty)?;
            // 옮기는 거리는 화면 픽셀 단위의 정수로 둔다. 배율을 곱하면 끝자리가 달라져서 글자가 1픽셀씩 어긋난다.
            self.target.SetTransform(&Matrix3x2 { M11: z, M12: 0.0, M21: 0.0, M22: z, M31: -x, M32: -y });
            self.target.BeginDraw();
            let drawn = draw(self);
            self.target.EndDraw(None, None)?;
            drawn
        }
    }

    /// 창 없이 그려서 픽셀(파랑, 초록, 빨강, 투명도)을 돌려준다. 색에는 투명도가 이미 곱해져 있다.
    pub fn pixels(&self, size: (i32, i32), dpi: u32, draw: impl FnOnce(&Gfx) -> Result<()>) -> Result<Vec<u8>> {
        let b = Buffer::new(size)?;
        self.render(&b, RECT { left: 0, top: 0, right: size.0, bottom: size.1 }, dpi, |g| {
            unsafe { g.target.Clear(None) };
            draw(g)
        })?;
        let mut s = DIBSECTION::default();
        unsafe {
            let _ = GdiFlush();
            GetObjectW(b.bmp.into(), size_of::<DIBSECTION>() as i32, Some(&mut s as *mut _ as _));
            if s.dsBm.bmBits.is_null() {
                return Err(windows::core::Error::empty());
            }
            Ok(std::slice::from_raw_parts(s.dsBm.bmBits as *const u8, (size.0 * size.1 * 4) as usize).to_vec())
        }
    }

    /// 바뀐 곳(`dirty`)만 메모리에 그린 뒤 한 번에 옮긴다. 깜박이지 않고, 물결만 움직일 때 일이 훨씬 줄어든다.
    pub fn paint(
        &self,
        to: HDC,
        buffer: &mut Option<Buffer>,
        (dirty, size): (RECT, (i32, i32)),
        dpi: u32,
        draw: impl FnOnce(&Gfx) -> Result<()>,
    ) -> Result<()> {
        let (w, h) = (dirty.right - dirty.left, dirty.bottom - dirty.top);
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        let b = ready(buffer, size)?;
        self.render(b, dirty, dpi, draw)?;
        unsafe { BitBlt(to, dirty.left, dirty.top, w, h, Some(b.dc), dirty.left, dirty.top, SRCCOPY) }
    }

    /// 투명한 곳이 있는 창을 통째로 그린다. 자리와 크기가 그림과 함께 바뀌어서 배율이 달라져도 깜박이지 않는다.
    /// 화면이 잠겨 있으면 그려 놓고도 내보내지 못할 수 있다. 이때는 false.
    pub fn float(
        &self,
        hwnd: HWND,
        buffer: &mut Option<Buffer>,
        (at, size): (POINT, (i32, i32)),
        dpi: u32,
        draw: impl FnOnce(&Gfx) -> Result<()>,
    ) -> Result<bool> {
        let b = ready(buffer, size)?;
        self.render(b, RECT { left: 0, top: 0, right: size.0, bottom: size.1 }, dpi, |g| {
            unsafe { g.target.Clear(None) };
            draw(g)
        })?;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let (cut, from) = (SIZE { cx: size.0, cy: size.1 }, POINT::default());
        let sent = !hooks::locked()
            && unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    None,
                    Some(&at),
                    Some(&cut),
                    Some(b.dc),
                    Some(&from),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )
            }
            .is_ok();
        Ok(sent)
    }

    /// 이번에 다시 그리는 곳에 걸치는지. 안 걸치면 그리지 않아도 된다.
    pub fn sees(&self, r: Rect) -> bool {
        self.dirty.get().meets(r)
    }

    fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c) };
        &self.brush
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&rr, self.ink(c)) };
    }

    /// 테두리는 사각형 안쪽에 그려서 1px 선이 번지지 않게 한다
    pub fn frame(&self, r: Rect, radius: f32, width: f32, c: Color) {
        let radius = radius - width / 2.0;
        let rr = D2D1_ROUNDED_RECT { rect: r.grow(-width / 2.0).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&rr, self.ink(c), width, None) };
    }

    pub fn dot(&self, at: (f32, f32), radius: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: pt(at), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillEllipse(&e, self.ink(c)) };
    }

    pub fn oval(&self, at: (f32, f32), (w, h): (f32, f32), c: Color) {
        let e = D2D1_ELLIPSE { point: pt(at), radiusX: w, radiusY: h };
        unsafe { self.target.FillEllipse(&e, self.ink(c)) };
    }

    /// `at` 을 원점으로 옮기고 기울이고 늘린 자리에서 그린다
    pub fn moved(&self, at: (f32, f32), tilt: f32, (w, h): (f32, f32), draw: impl FnOnce()) {
        let (mut was, (sin, cos)) = (Matrix3x2::identity(), tilt.sin_cos());
        unsafe { self.target.GetTransform(&mut was) };
        let here = Matrix3x2 { M11: w * cos, M12: w * sin, M21: -h * sin, M22: h * cos, M31: at.0, M32: at.1 };
        // 이미 옮긴 곳 안에서 또 옮길 수 있게 겹쳐 곱한다
        let new = here * was;
        unsafe { self.target.SetTransform(&new) };
        draw();
        unsafe { self.target.SetTransform(&was) };
    }

    /// 그림의 아래쪽 가운데를 `at` 에 두고 `room` 안에 다 들어오게 그린다
    pub fn picture(&self, p: &Picture, at: (f32, f32), room: (f32, f32)) {
        let fit = (room.0 / p.w as f32).min(room.1 / p.h as f32);
        let (w, h) = (p.w as f32 * fit, p.h as f32 * fit);
        let mut now = Matrix3x2::identity();
        unsafe { self.target.GetTransform(&mut now) };
        // 화면에 나올 크기로 미리 줄여야 거칠어지지 않는다
        let p = p.fit((w * now.M11.hypot(now.M12)).round().max(1.0) as usize);
        let (size, kind) = (
            D2D_SIZE_U { width: p.w as u32, height: p.h as u32 },
            D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            },
        );
        let to = rect(at.0 - w / 2.0, at.1 - h, w, h).d2d();
        let linear = D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
        unsafe {
            if let Ok(b) = self.target.CreateBitmap(size, Some(p.pixels.as_ptr() as _), p.w as u32 * 4, &kind) {
                self.target.DrawBitmap(&b, Some(&to), 1.0, linear, None);
            }
        }
    }

    /// 번짐 효과가 없는 렌더러라서 옅은 사각형을 겹쳐 그림자를 만든다. 가장자리가 띠처럼 보이지 않게 가운데 겹을 진하게 한다.
    pub fn shadow(&self, r: Rect, radius: f32, blur: f32, strength: f32) {
        if !self.sees(r.grow(blur)) {
            return;
        }
        let steps = (blur * 0.7).ceil();
        for i in 0..steps as i32 {
            let at = (i as f32 + 0.5) / steps;
            let weight = (1.0 - (at * 2.0 - 1.0).abs()) * 2.0 / steps;
            let out = blur * (0.5 - at);
            let r = rect(r.x, r.y + blur * 0.3, r.w, r.h).grow(out);
            self.fill(r, (radius + out).max(0.0), alpha(rgb(0), strength * weight));
        }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, c: Color) {
        unsafe { self.target.DrawLine(pt(a), pt(b), self.ink(c), width, &self.round) };
    }

    pub fn dots(&self, a: (f32, f32), b: (f32, f32), width: f32, c: Color) {
        unsafe { self.target.DrawLine(pt(a), pt(b), self.ink(c), width, &self.dashed) };
    }

    // --- 도형 ---

    pub fn path(&self, points: &[(f32, f32)], closed: bool) -> Result<Path> {
        unsafe {
            let p = self.d2d.CreatePathGeometry()?;
            let sink = p.Open()?;
            let points: Vec<Vector2> = points.iter().copied().map(pt).collect();
            if let [first, rest @ ..] = &points[..] {
                sink.BeginFigure(*first, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(rest);
                sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            }
            sink.Close()?;
            Ok(Path(p.cast()?))
        }
    }

    pub fn rounded(&self, r: Rect, radius: f32) -> Result<Path> {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        Ok(Path(unsafe { self.d2d.CreateRoundedRectangleGeometry(&rr) }?.cast()?))
    }

    /// 두 도형이 겹치는 곳. 그릴 때마다 층을 쌓아 자르는 것보다 훨씬 가볍다.
    pub fn both(&self, a: &Path, b: &Path) -> Result<Path> {
        unsafe {
            let p = self.d2d.CreatePathGeometry()?;
            let sink = p.Open()?;
            a.0.CombineWithGeometry(&b.0, D2D1_COMBINE_MODE_INTERSECT, None, 0.05, &sink)?;
            sink.Close()?;
            Ok(Path(p.cast()?))
        }
    }

    pub fn fill_path(&self, p: &Path, c: Color) {
        unsafe { self.target.FillGeometry(&p.0, self.ink(c), None) };
    }

    pub fn trace(&self, p: &Path, width: f32, c: Color) {
        unsafe { self.target.DrawGeometry(&p.0, self.ink(c), width, &self.round) };
    }

    /// 위에서 아래로 색이 바뀌는 붓. `stops` 는 (y 좌표, 색)이고 위에서부터 적는다.
    fn fade(&self, stops: &[(f32, Color)]) -> Result<ID2D1LinearGradientBrush> {
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return Err(windows::core::Error::empty());
        };
        let span = (last.0 - first.0).max(0.01);
        let at: Vec<_> =
            stops.iter().map(|&(y, color)| D2D1_GRADIENT_STOP { position: (y - first.0) / span, color }).collect();
        let ends =
            D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt((0.0, first.0)), endPoint: pt((0.0, last.0)) };
        unsafe {
            let at = self.target.CreateGradientStopCollection(&at, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            self.target.CreateLinearGradientBrush(&ends, None, &at)
        }
    }

    pub fn pour(&self, p: &Path, stops: &[(f32, Color)]) -> Result<()> {
        unsafe { self.target.FillGeometry(&p.0, &self.fade(stops)?, None) };
        Ok(())
    }

    /// 같은 도형의 일부만 덧칠할 때 별도 도형이나 레이어를 만들지 않는다.
    pub fn clipped(&self, area: Rect, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.target.PushAxisAlignedClip(&area.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let drawn = draw();
            self.target.PopAxisAlignedClip();
            drawn
        }
    }

    /// 도형 안쪽에만 그린다. 물에 잠긴 글자의 색을 바꾸는 데 쓴다.
    pub fn inside(&self, p: &Path, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        self.layer(Some(p), 1.0, draw)
    }

    /// 여러 개를 겹쳐 그린 것을 한 덩어리로 흐리게 한다. `shown` 이 0 이면 그리지 않는다.
    pub fn faded(&self, shown: f32, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        match shown {
            s if s <= 0.0 => Ok(()),
            s if s >= 1.0 => draw(),
            s => self.layer(None, s, draw),
        }
    }

    fn layer(&self, mask: Option<&Path>, opacity: f32, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut layer = D2D1_LAYER_PARAMETERS {
            contentBounds: self.dirty.get().d2d(),
            geometricMask: ManuallyDrop::new(mask.map(|p| p.0.clone())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe {
            self.target.PushLayer(&layer, None);
            let drawn = draw();
            self.target.PopLayer();
            ManuallyDrop::drop(&mut layer.geometricMask);
            drawn
        }
    }

    // --- 글자 ---

    fn layout(&self, s: &str, font: Font, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
        unsafe {
            let l = self.write.CreateTextLayout(&wide, &self.fonts[font as usize], w, h)?;
            if matches!(font, Font::Head | Font::Tiny) {
                l.SetTypography(&self.tabular, all)?;
            }
            l.cast::<IDWriteTextLayout1>()?.SetCharacterSpacing(0.0, STYLES[font as usize].2, 0.0, all)?;
            Ok(l)
        }
    }

    pub fn text(&self, s: &str, r: Rect, font: Font, align: Align, c: Color) {
        if !self.sees(r) {
            return;
        }
        if let Ok(l) = self.layout(s, font, r.w, r.h) {
            self.write_down(&l, r, align, c);
        }
    }

    /// 앱 이름이나 경로처럼 어떤 글자가 올지 모르는 것. 길면 끝을 … 로 줄인다.
    pub fn name(&self, s: &str, r: Rect, font: Font, c: Color) {
        let short = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
        let whole = DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX };
        let has = |c: char| unsafe { self.names.HasCharacter(c as u32) }.is_ok_and(|b| b.as_bool());
        let suit = |l: &IDWriteTextLayout| unsafe {
            // 글꼴에 없는 글자가 있으면 한 이름에 두 글꼴이 섞이지 않게 통째로 바꾼다
            if !s.chars().all(has) {
                l.SetFontCollection(None, whole)?;
                l.SetFontFamilyName(w!("Malgun Gothic"), whole)?;
            }
            l.SetTrimming(&short, &self.write.CreateEllipsisTrimmingSign(&self.fonts[font as usize])?)
        };
        if let Ok(l) = self.layout(s, font, r.w, r.h) {
            let _ = suit(&l);
            self.write_down(&l, r, Align::Left, c);
        }
    }

    fn write_down(&self, l: &IDWriteTextLayout, r: Rect, align: Align, c: Color) {
        unsafe {
            let _ = l.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            self.target.DrawTextLayout(pt((r.x, r.y)), l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    pub fn width(&self, s: &str, font: Font) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(s, font, 2000.0, 100.0) {
            Ok(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => m.widthIncludingTrailingWhitespace,
            _ => 0.0,
        }
    }
}

/// 크기가 맞는 메모리 화면. 처음이거나 창 크기가 바뀌었으면 새로 만든다.
fn ready(slot: &mut Option<Buffer>, size: (i32, i32)) -> Result<&Buffer> {
    if slot.as_ref().is_none_or(|b| b.size != size) {
        *slot = None; // 새로 만들지 못했을 때 예전 크기의 그림을 쓰지 않게
        *slot = Some(Buffer::new(size)?);
    }
    slot.as_ref().ok_or_else(windows::core::Error::empty)
}

#[cfg(test)]
mod tests {
    /// 글꼴에 없는 글자를 문구에 넣으면 그 글자만 다른 글꼴로 나온다
    #[test]
    fn font_has_every_letter_on_screen() {
        let have = include_str!("../assets/font-glyphs.txt");
        let sources = [
            include_str!("i18n.rs"),
            include_str!("i18n/home.rs"),
            include_str!("i18n/names.rs"),
            include_str!("i18n/settings.rs"),
            include_str!("i18n/clean.rs"),
            include_str!("i18n/records.rs"),
            include_str!("i18n/widget.rs"),
            include_str!("i18n/servers.rs"),
            include_str!("i18n/uninstall.rs"),
            include_str!("ui.rs"),
            include_str!("ui/page.rs"),
            include_str!("ui/view.rs"),
            include_str!("ui/home.rs"),
            include_str!("ui/options.rs"),
            include_str!("ui/tabs.rs"),
            include_str!("ui/widget.rs"),
            include_str!("ui/looks.rs"),
            include_str!("ui/servers.rs"),
            include_str!("ui/clean.rs"),
            include_str!("servers.rs"),
            include_str!("remove/window.rs"),
            include_str!("pet.rs"),
            include_str!("boost.rs"),
            include_str!("apps.rs"),
        ];
        for source in sources {
            let code = source.lines().filter(|line| !line.trim_start().starts_with("//"));
            for c in code.flat_map(|line| line.split('"').skip(1).step_by(2)).flat_map(str::chars) {
                assert!(have.contains(c), "{c:?} 가 글꼴에 없습니다. assets/make_font.py 를 다시 돌리세요.");
            }
        }
    }
}
