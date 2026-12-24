//! 아이콘·매니페스트·버전 정보를 exe 에 넣는다.
//! 리소스 컴파일러(rc/windres) 없이도 빌드되도록 COFF 의 .rsrc 구역을 직접 만든다.

use std::{env, fs, path::PathBuf};

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>
"#;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const KOREAN: u16 = 0x0412;

struct Res {
    kind: u16,
    id: u16,
    data: Vec<u8>,
}

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=build.rs");
    // 1번은 실행 파일 아이콘이자 켜졌을 때 트레이 아이콘, 2번은 꺼졌을 때 트레이 아이콘
    // 이름을 바꾸면 이미 내보낸 지우는 프로그램이 새 버전을 알아보지 못한다(src/remove.rs 의 PRODUCT)
    pack("AutoBoost", "자동 부스트", &["assets/on.ico", "assets/off.ico"]);
    pack("AutoBoost-Uninstall", "자동 부스트 지우기", &["assets/off.ico"]);
}

/// 실행 파일 하나에 넣을 것을 모은다
fn pack(exe: &str, name: &str, icons: &[&str]) {
    let mut res = vec![];
    for (i, path) in icons.iter().enumerate() {
        add_icon(&mut res, i as u16 + 1, path);
    }
    res.push(Res { kind: RT_VERSION, id: 1, data: version_info(exe, name) });
    res.push(Res { kind: RT_MANIFEST, id: 1, data: MANIFEST.into() });
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join(format!("{exe}.o"));
    fs::write(&out, coff(res)).unwrap();
    println!("cargo:rustc-link-arg-bin={exe}={}", out.display());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // 매니페스트는 위에서 넣었으니, 링커가 따로 만들지 않게 한다
        println!("cargo:rustc-link-arg-bin={exe}=/MANIFEST:NO");
    }
}

fn w16(b: &mut Vec<u8>, v: u16) {
    b.extend(v.to_le_bytes());
}
fn w32(b: &mut Vec<u8>, v: u32) {
    b.extend(v.to_le_bytes());
}
fn align(b: &mut Vec<u8>, n: usize) {
    while !b.len().is_multiple_of(n) {
        b.push(0);
    }
}

/// .ico 를 그림(RT_ICON)들과 목록(RT_GROUP_ICON)으로 나눈다
fn add_icon(res: &mut Vec<Res>, id: u16, path: &str) {
    let ico = fs::read(path).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([ico[i], ico[i + 1], ico[i + 2], ico[i + 3]]) as usize;
    let mut group = ico[..6].to_vec();
    for n in 0..u16_at(4) as usize {
        let e = 6 + n * 16;
        let image = id * 100 + n as u16;
        group.extend(&ico[e..e + 12]);
        w16(&mut group, image);
        let (len, at) = (u32_at(e + 8), u32_at(e + 12));
        res.push(Res { kind: RT_ICON, id: image, data: ico[at..at + len].to_vec() });
    }
    res.push(Res { kind: RT_GROUP_ICON, id, data: group });
}

/// 탐색기 속성과 작업 관리자에 보이는 이름·버전. 지우는 프로그램은 여기 적힌 이름으로 지울 파일을 알아본다.
fn version_info(exe: &str, name: &str) -> Vec<u8> {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
    let mut fixed = vec![];
    for v in [
        0xFEEF04BD,
        0x10000,
        n[0] << 16 | n[1],
        n[2] << 16,
        n[0] << 16 | n[1],
        n[2] << 16,
        0x3F,
        0,
        0x40004,
        1,
        0,
        0,
        0,
    ] {
        w32(&mut fixed, v);
    }
    let text = |k: &str, v: &str| {
        let wide: Vec<u16> = v.encode_utf16().chain([0]).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|c| c.to_le_bytes()).collect();
        block(k, wide.len() as u16, 1, &bytes, &[])
    };
    let strings = [
        text("FileDescription", name),
        text("ProductName", name),
        text("FileVersion", &version),
        text("ProductVersion", &version),
        text("OriginalFilename", &format!("{exe}.exe")),
    ];
    let table = block("041204B0", 0, 1, &[], &strings);
    let var = block("Translation", 4, 0, &[0x12, 0x04, 0xB0, 0x04], &[]);
    let kids = [block("StringFileInfo", 0, 1, &[], &[table]), block("VarFileInfo", 0, 1, &[], &[var])];
    block("VS_VERSION_INFO", fixed.len() as u16, 0, &fixed, &kids)
}

fn block(key: &str, value_len: u16, kind: u16, value: &[u8], kids: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    w16(&mut b, value_len);
    w16(&mut b, kind);
    key.encode_utf16().chain([0]).for_each(|c| w16(&mut b, c));
    align(&mut b, 4);
    b.extend(value);
    for k in kids {
        align(&mut b, 4);
        b.extend(k);
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}

/// 종류 → 번호 → 언어의 3단 목록과 데이터를 담은 COFF 오브젝트
fn coff(mut res: Vec<Res>) -> Vec<u8> {
    res.sort_by_key(|r| (r.kind, r.id));
    let mut kinds: Vec<u16> = res.iter().map(|r| r.kind).collect();
    kinds.dedup();

    let dir = |n: usize| 16 + 8 * n;
    let ids_at = dir(kinds.len());
    let langs_at = ids_at + kinds.iter().map(|k| dir(res.iter().filter(|r| r.kind == *k).count())).sum::<usize>();
    let entries_at = langs_at + res.len() * dir(1);
    let mut data_at = vec![];
    let mut end = entries_at + res.len() * 16;
    for r in &res {
        end = end.next_multiple_of(8);
        data_at.push(end);
        end += r.data.len();
    }

    let mut s: Vec<u8> = vec![];
    let head = |s: &mut Vec<u8>, n: usize| {
        s.extend([0u8; 12]);
        w16(s, 0);
        w16(s, n as u16);
    };
    const SUB: u32 = 0x8000_0000;
    head(&mut s, kinds.len());
    let mut at = ids_at;
    for k in &kinds {
        w32(&mut s, *k as u32);
        w32(&mut s, SUB | at as u32);
        at += dir(res.iter().filter(|r| r.kind == *k).count());
    }
    for k in &kinds {
        let of: Vec<usize> = (0..res.len()).filter(|&i| res[i].kind == *k).collect();
        head(&mut s, of.len());
        for i in of {
            w32(&mut s, res[i].id as u32);
            w32(&mut s, SUB | (langs_at + i * dir(1)) as u32);
        }
    }
    for i in 0..res.len() {
        head(&mut s, 1);
        w32(&mut s, KOREAN as u32);
        w32(&mut s, (entries_at + i * 16) as u32);
    }
    let mut fixups = vec![];
    for (i, r) in res.iter().enumerate() {
        fixups.push(s.len() as u32);
        w32(&mut s, data_at[i] as u32);
        w32(&mut s, r.data.len() as u32);
        w32(&mut s, 0);
        w32(&mut s, 0);
    }
    for (i, r) in res.iter().enumerate() {
        s.resize(data_at[i], 0);
        s.extend(&r.data);
    }
    align(&mut s, 4);

    let (raw, relocs) = (60, 60 + s.len());
    let symbols = relocs + fixups.len() * 10;
    let mut o = vec![];
    w16(&mut o, 0x8664); // x64
    w16(&mut o, 1);
    w32(&mut o, 0);
    w32(&mut o, symbols as u32);
    w32(&mut o, 1);
    w32(&mut o, 0);
    o.extend(b".rsrc\0\0\0");
    w32(&mut o, 0);
    w32(&mut o, 0);
    w32(&mut o, s.len() as u32);
    w32(&mut o, raw);
    w32(&mut o, relocs as u32);
    w32(&mut o, 0);
    w16(&mut o, fixups.len() as u16);
    w16(&mut o, 0);
    w32(&mut o, 0x4040_0040); // 초기화된 데이터, 읽기 전용, 8바이트 정렬
    o.extend(&s);
    for f in fixups {
        w32(&mut o, f);
        w32(&mut o, 0);
        w16(&mut o, 3); // IMAGE_REL_AMD64_ADDR32NB
    }
    o.extend(b".rsrc\0\0\0");
    w32(&mut o, 0);
    w16(&mut o, 1);
    w16(&mut o, 0);
    o.extend([3, 0]);
    w32(&mut o, 4);
    o
}
