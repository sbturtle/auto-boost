# 자동 부스트

메모리 사용률이 기준을 넘으면 알아서 정리하는 Windows 트레이 프로그램입니다. 몇 %에서 정리할지, 얼마나 자주 확인할지 정해 두면 뒤에서 조용히 돕니다.

### [⬇ AutoBoost.exe 내려받기](https://github.com/sbturtle/auto-boost/releases/latest/download/AutoBoost.exe)

![자동 부스트 창: 평소, 기준을 넘었을 때, 어두운 테마](assets/screenshot.png)

## 시작하기

1. 설치 과정은 없습니다. 내려받은 `AutoBoost.exe`를 계속 둘 폴더로 옮긴 뒤 실행하세요.
2. 「Windows의 PC 보호」 창이 뜨면 「추가 정보」 → 「실행」을 누르세요. 코드 서명이 없는 프로그램에 뜨는 안내입니다.
3. 전원 스위치를 켜면 바로 한 번 확인하고, 그 뒤로는 정해 둔 간격마다 확인합니다.

64비트 Windows 11에서 시험했습니다. Windows 10(1703 이상)에서도 돌도록 만들었지만 직접 시험하지는 못했습니다.

## 쓰는 법

- **물 높이**가 지금 메모리 사용률입니다.
- **부스트 기준**: 점선을 위아래로 끌거나, 「80% 넘으면 부스트」를 눌러 숫자를 바꿉니다. 물이 이 선을 넘으면 부스트합니다.
- **타이머**: 파란 숫자를 누르면 −/+ 판이 뜹니다. 숫자를 바로 쳐도 되고, 마우스 휠이나 화살표 키로도 바뀝니다. 필요 없는 단계는 오른쪽 스위치로 끕니다.
- 왼쪽 세로선은 기준을 안 넘은 시간이 쌓이는 만큼 파랗게 찹니다.
- 창을 닫아도 트레이에서 계속 돕니다. 트레이 아이콘은 작업 표시줄의 `^` 안에 있고, 켜져 있으면 파란색, 꺼져 있으면 회색입니다. 오른쪽 클릭하면 켜기/끄기, 지금 부스트, 프로그램 끝내기가 있습니다.

처음 값은 80%를 넘으면 부스트, 5분마다 확인, 30분 동안 안 넘으면 10분 간격, 30분 더 안 넘으면 끄기입니다.

### 부스트 방법

| 방법 | 하는 일 |
|---|---|
| 조용히 (기본) | 다른 프로그램들이 당장 쓰지 않는 메모리를 내려놓게 합니다. 창이 뜨지 않고, 지금 쓰고 있는 프로그램은 건드리지 않습니다. |
| PC Manager | [Microsoft PC Manager](https://pcmanager.microsoft.com)의 「부스트」 버튼을 대신 누릅니다. 손을 잠깐 멈췄을 때 누르고, 포커스를 바로 되돌립니다. PC Manager가 닫혀 있었다면 열어서 최소화해 둡니다. |

정리한 메모리는 프로그램들이 다시 쓰면서 찹니다. 메모리가 늘 부족하다면 안 쓰는 프로그램을 끄는 편이 효과가 큽니다.

## 자동 업데이트

- 켤 때와 그 뒤 하루에 한 번 새 버전이 있는지 확인해서 받아 두고, 창이 닫혀 있을 때 바꿉니다. 설정은 그대로입니다.
- 받은 파일이 릴리스에 적힌 것과 같은지(SHA-256) 확인한 뒤에만 바꿉니다. 새 버전이 제대로 켜지지 않으면 쓰던 버전으로 되돌립니다.
- 새 버전이 있는지 이 저장소에 물어보기만 하고, 사용자나 PC 정보는 보내지 않습니다. 「자동 업데이트」를 끄면 인터넷에 연결하지 않습니다.

## 알아 둘 점

- 오래 잠잠해서 자동으로 꺼져도, 프로그램을 다시 실행하면 켜진 채로 시작합니다. 직접 끈 경우에는 꺼진 채로 시작합니다.
- 절전 중인 시간은 세지 않습니다.
- 설정은 `%LOCALAPPDATA%\AutoBoost\settings.ini`에 저장합니다.
- exe를 다른 폴더로 옮기면 「Windows 켤 때 같이 시작」을 다시 켜야 합니다.
- 지우려면 「Windows 켤 때 같이 시작」을 끄고 프로그램을 끝낸 뒤 exe와 위 설정 폴더를 지우면 됩니다.

## 직접 빌드하기

Rust로 만들었습니다. [rustup](https://rustup.rs)으로 `stable-x86_64-pc-windows-gnu`를 설치하면 Visual Studio 없이 빌드됩니다.

```powershell
cargo test
cargo build --release   # target\release\AutoBoost.exe
```

| 파일 | 내용 |
|---|---|
| `src/rules.rs` | 확인 간격과 끄는 규칙 |
| `src/boost.rs` | 메모리 정리 |
| `src/update.rs` | 자동 업데이트 |
| `src/ui.rs`, `src/ui/view.rs` | 창과 입력, 배치와 색 |

화면 문구에 새 글자를 넣으면 `cargo test`가 글꼴에 없는 글자를 알려 줍니다. 그때 `pip install fonttools` 뒤 `python assets/make_font.py <Pretendard OTF 폴더>`로 글꼴을 다시 만듭니다. 아이콘은 `assets/make_icons.py`로 만듭니다.

### 새 버전 내기

1. `Cargo.toml`의 `version`을 올리고 `cargo build`를 한 번 돌립니다(`Cargo.lock`도 같이 바뀝니다).
2. `CHANGELOG.md` 맨 위에 `## 1.0.1`처럼 제목을 달고 바뀐 점을 적습니다. 이 내용이 릴리스 설명이 됩니다.
3. 브랜치를 파서 PR로 올립니다. 시험과 빌드가 자동으로 돌고, 이 저장소의 브랜치에서 올린 PR은 초안이 아니면 코드 리뷰도 돕니다.
4. PR을 `main`에 합친 뒤, GitHub의 `main`에 같은 번호의 태그를 붙입니다. `main`에 없는 커밋은 릴리스되지 않습니다.

```powershell
git fetch origin
git tag v1.0.1 origin/main
git push origin v1.0.1
```

GitHub Actions가 시험·빌드해서 릴리스를 만들고, 이미 쓰고 있는 사람들에게는 하루 안에 전해집니다.

## 라이선스

코드는 [MIT 라이선스](LICENSE)입니다. 저작권 표시만 남기면 자유롭게 쓰고 고치고 나눠도 됩니다.

글꼴은 [Pretendard](https://github.com/orioncactus/pretendard)(SIL OFL 1.1)에서 화면에 쓰는 글자만 남긴 것입니다. 들어 있는 다른 저작물은 [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)에 적었습니다.
