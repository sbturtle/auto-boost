//! 이 PC 에 켜져 있는 로컬 서버를 찾아서 무엇이고 누가 켰는지 알려 주고, 원하면 끈다.
//!
//! 개발할 때 켜는 프로그램과 데이터베이스만 서버로 보고, 앱이 속에서 쓰는 포트는 몇 개인지만 센다.
//! 켤 때 쓴 명령에는 비밀번호가 들어 있을 수 있다. 종류와 폴더 이름만 알아내고, 명령은 보이지도 남기지도 않는다.

use crate::apps::{helper, owner, parent, root, Names, Owner};
use crate::hooks;
use crate::i18n::names;
use crate::process::{command, everyone, folder, marked, path_of, ports, seconds_since, Place, Port, Process, Running};
use crate::sys::near;
use crate::win;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, PartialEq, Debug)]
pub struct Server {
    pub pid: u32,
    pub born: i64,
    /// 낮은 번호부터. 하나는 꼭 있다.
    pub ports: Vec<u16>,
    /// 브라우저로 여는 주소. 데이터베이스처럼 열어 볼 화면이 없는 것은 없다.
    pub link: Option<String>,
    pub name: String,
    /// 이름만으로 무엇인지 알 수 있으면 없다
    pub kind: Option<&'static str>,
    pub by: By,
    /// 켜진 뒤로 지난 시간(초)
    pub age: u64,
    /// 스스로와 속에서 켠 것들이 쓰는 메모리. Docker 와 WSL 안에서 켠 것은 알 수 없다.
    pub memory: Option<u64>,
}

/// 누가 켰는지
#[derive(Clone, PartialEq, Debug)]
pub enum By {
    App(String),
    /// 사용자가 연 명령 창
    Shell,
    /// 예약 작업처럼 Windows 가 알아서 켠 것
    Windows,
    /// 켠 앱이 이미 꺼졌고 물려받은 표시도 없다
    Unknown,
    // 여기서는 끌 수 없는 것
    Service,
    Docker,
    Wsl,
}

impl Server {
    pub fn can_stop(&self) -> bool {
        !matches!(self.by, By::Service | By::Docker | By::Wsl)
    }

    /// 그사이 순서가 바뀌어도 같은 서버인지 알아본다
    pub fn same(&self, other: &Server) -> bool {
        (self.pid, self.born, self.ports[0]) == (other.pid, other.born, other.ports[0])
    }
}

/// 한 번 둘러본 결과
#[derive(Clone, Default)]
pub struct Seen {
    pub servers: Vec<Server>,
    /// 속에서 포트를 쓰고 있지만 서버로 치지 않은 앱의 수
    pub hidden: usize,
}

/// 서버를 끄려고 한 결과
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stopped {
    Done,
    /// 끄기 전에 이미 꺼져 있었다
    Gone,
    /// 껐지만 다른 프로그램이 곧바로 다시 켰다
    Back,
    /// Windows 가 끄지 못하게 막았다
    Denied,
}

// ---------------------------------------------------------------- 무엇인지

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    /// 브라우저로 열어 볼 수 있다
    Web,
    /// 데이터베이스
    Data,
    /// 개발 도구가 속에서 켜 둔 것. 폴더 이름보다 도구 이름이 알아보기 쉽다.
    Tool,
}
use Shape::*;

/// 서버로 보는 프로그램(실행 파일 이름)
const PROGRAMS: [(&str, &str, Shape); 24] = [
    ("node", "Node.js", Web),
    ("bun", "Bun", Web),
    ("deno", "Deno", Web),
    ("java", "Java", Web),
    ("javaw", "Java", Web),
    ("python", "Python", Web),
    ("python3", "Python", Web),
    ("pythonw", "Python", Web),
    ("py", "Python", Web),
    ("ruby", "Ruby", Web),
    ("php", "PHP", Web),
    ("perl", "Perl", Web),
    ("dotnet", ".NET", Web),
    ("nginx", "nginx", Web),
    ("httpd", "Apache", Web),
    ("caddy", "Caddy", Web),
    ("postgres", "PostgreSQL", Data),
    ("mysqld", "MySQL", Data),
    ("mariadbd", "MariaDB", Data),
    ("mongod", "MongoDB", Data),
    ("redis-server", "Redis", Data),
    ("memcached", "Memcached", Data),
    ("sqlservr", "SQL Server", Data),
    ("ollama", "Ollama", Tool),
];

/// 켤 때 쓴 명령에 이 글이 있으면 더 자세한 이름을 쓴다. 앞에 있는 것부터 본다.
const CLUES: [(&str, &str, Shape); 24] = [
    ("org.gradle.launcher.daemon", "Gradle", Tool),
    ("org.jetbrains.kotlin.daemon", "Kotlin", Tool),
    ("org.jetbrains.jps", names::IDEA_BUILD, Tool),
    ("org.jetbrains.idea.maven", "Maven", Tool),
    ("org.eclipse.jdt.ls", names::JAVA_SERVER, Tool),
    ("org.apache.catalina", "Tomcat", Web),
    ("org.springframework", "Spring", Web),
    ("-dspring", "Spring", Web),
    (r"node_modules\next\", "Next.js", Web),
    (r"node_modules\nuxt", "Nuxt", Web),
    (r"node_modules\storybook\", "Storybook", Web),
    (r"node_modules\@angular\", "Angular", Web),
    (r"node_modules\@nestjs\", "NestJS", Web),
    (r"node_modules\react-scripts\", "React", Web),
    (r"node_modules\astro\", "Astro", Web),
    (r"node_modules\expo\", "Expo", Web),
    (r"node_modules\vite\", "Vite", Web),
    (r"node_modules\webpack", "webpack", Web),
    ("manage.py", "Django", Web),
    ("uvicorn", "Uvicorn", Web),
    ("flask run", "Flask", Web),
    ("streamlit run", "Streamlit", Web),
    ("jupyter", "Jupyter", Web),
    ("http.server", names::FILE_SERVER, Web),
];

/// Docker 와 WSL 안에서 켠 것은 이 프로그램들이 대신 포트를 연다
const RELAYS: [(&str, &str, By); 3] = [
    ("com.docker.backend", names::DOCKER, By::Docker),
    ("wslrelay", names::WSL, By::Wsl),
    ("wslhost", names::WSL, By::Wsl),
];

/// 어디에나 있어서 이것만으로는 어떤 프로젝트인지 알 수 없는 폴더 이름
const PLAIN: &str =
    "backend frontend server client api web app apps src dist build bin main www site public target packages";

fn kind(p: &Process, command: &str) -> Option<(&'static str, Shape)> {
    let (_, name, shape) = *PROGRAMS.iter().find(|k| k.0 == p.file)?;
    let low = command.to_lowercase().replace('/', "\\");
    // 데이터베이스는 명령을 보지 않아도 안다
    let clue = CLUES.iter().find(|c| shape == Web && low.contains(c.0));
    Some(clue.map_or((name, shape), |c| (c.1, c.2)))
}

/// 명령을 켜진 프로그램이 받는 것과 똑같이 낱말로 나눈다(Microsoft C의 규칙). 빈 낱말도 남긴다.
/// 다르게 나누면 서버에 넘긴 값의 일부를 파일로 잘못 볼 수 있다.
fn words(command: &str) -> Vec<String> {
    let gap = |c: &char| [' ', '\t'].contains(c);
    let (mut rest, mut all) = (command.chars().peekable(), vec![]);
    while rest.peek().is_some() {
        // 맨 앞은 프로그램의 경로라 `\` 를 있는 그대로 본다
        let program = all.is_empty();
        let (mut word, mut quoted) = (String::new(), false);
        while let Some(c) = rest.next_if(|c| quoted || !gap(c)) {
            match c {
                '\\' if !program => {
                    let mut count = 1;
                    while rest.next_if_eq(&'\\').is_some() {
                        count += 1;
                    }
                    let special = rest.peek() == Some(&'"');
                    word.extend(std::iter::repeat_n('\\', if special { count / 2 } else { count }));
                    if special && count % 2 == 1 {
                        word.extend(rest.next());
                    }
                }
                '"' if !program && quoted && rest.next_if_eq(&'"').is_some() => word.push('"'),
                '"' => quoted = !quoted,
                c => word.push(c),
            }
        }
        all.push(word);
        while rest.next_if(gap).is_some() {}
    }
    all
}

/// 사람이 만든 폴더인지. Windows 나 프로그램이 스스로 만든 곳에서 일하고 있으면 이름을 봐도 알 수 없다.
fn own(path: &str, theirs: &[String]) -> bool {
    let low = path.to_lowercase();
    let deep = low.split('\\').filter(|p| !p.is_empty()).count() > 1;
    deep && !theirs.iter().any(|t| low == *t || low.strip_prefix(t.as_str()).is_some_and(|rest| rest.starts_with('\\')))
}

/// 사람이 만들지 않은 곳(소문자)
fn theirs() -> Vec<String> {
    let of = |name: &str| std::env::var(name).ok().map(|p| p.to_lowercase());
    let home = of("USERPROFILE");
    let inside = home.iter().map(|h| format!(r"{h}\appdata")).chain(home.iter().map(|h| format!(r"{h}\.gradle")));
    ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"]
        .iter()
        .filter_map(|n| of(n))
        .chain(inside)
        .collect()
}

/// 폴더 경로에서 프로젝트 이름만 꺼낸다
fn project(path: &str) -> Option<String> {
    let mut parts = path.split('\\').filter(|p| !p.is_empty() && !p.ends_with(':')).rev();
    let last = parts.next()?;
    let plain = PLAIN.split(' ').any(|w| w == last.to_lowercase());
    Some(match parts.next().filter(|_| plain) {
        Some(up) => format!("{up}/{last}"),
        None => last.to_string(),
    })
}

/// 실행기에 적는 것 가운데 뒤에 서버의 파일이 이어질 수 있다고 아는 것
struct Runner {
    names: &'static str,
    /// 맨 앞에 한 번만 오는 명령
    first: &'static str,
    /// 옵션. `*` 로 끝나면 그 뒤에 무엇이 붙어도 된다.
    flags: &'static str,
    /// 값을 다음 낱말로 따로 받는 옵션
    valued: &'static str,
    /// 바로 다음 낱말이 무엇이든 서버의 파일인 옵션
    last: &'static str,
}

const RUNNERS: [Runner; 8] = [
    Runner {
        names: "node",
        first: "",
        flags: "--watch --inspect* --no-warnings --enable-source-maps --max-* --env-file=*",
        valued: "-r --require --import --inspect-port",
        last: "",
    },
    Runner { names: "bun", first: "run", flags: "--watch --hot", valued: "", last: "" },
    Runner { names: "deno", first: "run serve", flags: "-A --watch --allow-*", valued: "", last: "" },
    Runner {
        names: "java javaw",
        first: "",
        flags: "-server -ea -X* -D*",
        valued: "-cp -classpath --class-path",
        last: "-jar",
    },
    Runner { names: "python python3 pythonw py", first: "", flags: "-u -B -E -s -3*", valued: "-X -W", last: "" },
    Runner { names: "dotnet", first: "exec", flags: "", valued: "", last: "" },
    Runner { names: "php", first: "", flags: "", valued: "-S -t", last: "" },
    Runner { names: "ruby perl", first: "", flags: "", valued: "", last: "" },
];

/// 실행기에 맨 먼저 적은 것이 정말 있는 파일의 전체 경로면 그것이 서버의 파일이다.
/// 나머지는 서버에 넘긴 값이라 비밀번호일 수 있으므로, 파일 이름처럼 보여도 쓰지 않는다.
/// 모르는 옵션이 나오면 그 뒤가 무엇인지도 알 수 없으므로 그만둔다. 명령에 바로 적은 코드(`--eval` 등)도 그렇게 걸러진다.
fn script<'a>(words: &'a [String], exists: &dyn Fn(&Path) -> bool) -> Option<&'a str> {
    let has = |list: &str, w: &str| {
        let same = |known: &str| known.strip_suffix('*').map_or(known == w, |start| w.starts_with(start));
        !w.is_empty() && list.split(' ').any(same)
    };
    let mut args = words.iter().map(String::as_str).peekable();
    let name = Path::new(args.next()?).file_stem()?.to_string_lossy().to_lowercase();
    let runner = RUNNERS.iter().find(|r| has(r.names, &name))?;
    args.next_if(|w| has(runner.first, w));
    loop {
        let w = args.next()?;
        let file = if has(runner.last, w) {
            args.next()?
        } else if has(runner.valued, w) {
            args.next()?;
            continue;
        } else if has(runner.flags, w) {
            continue;
        } else {
            w
        };
        let path = Path::new(file);
        return (path.is_absolute() && exists(path)).then_some(file);
    }
}

/// 무슨 프로젝트의 서버인지. 일하는 폴더를 먼저 보고, 알 수 없으면 켤 때 쓴 명령에서 찾는다.
fn title(
    folder: Option<&str>,
    command: &str,
    theirs: &[String],
    home: Option<&str>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<String> {
    let own = |path: &str| own(path, theirs) && home.is_none_or(|h| !path.eq_ignore_ascii_case(h));
    if let Some(f) = folder.filter(|f| own(f)) {
        return project(f);
    }
    let words: Vec<String> = words(command).iter().map(|w| w.replace('/', "\\")).collect();
    let file = script(&words, exists)?;
    if let Some((up, _)) = file.split_once(r"\node_modules\").filter(|w| own(w.0)) {
        return project(up);
    }
    // 도구를 따로 설치해서 켠 것은 도구 이름이 프로젝트 이름이다
    if let Some((_, inside)) = file.rsplit_once(r"\node_modules\") {
        let deep = if inside.starts_with('@') { 2 } else { 1 };
        return inside.split('\\').take(deep).last().map(String::from);
    }
    let ends = [".jar", ".js", ".mjs", ".cjs", ".ts", ".py", ".rb", ".php", ".dll"];
    let name = file.rsplit('\\').next().unwrap_or(file);
    ends.iter().any(|e| name.to_lowercase().ends_with(e)).then(|| name.to_string())
}

// ---------------------------------------------------------------- 누가 켰는지

fn starter<'a>(p: &'a Process, by: &HashMap<u32, &'a Process>, windowed: &HashSet<u32>, names: &mut Names) -> By {
    // 만든 프로그램을 명령 창에서 바로 켰으면, 그 프로그램이 아니라 켠 쪽을 본다
    let Some(from) = (if helper(p) { Some(p) } else { parent(p, by) }) else { return By::Unknown };
    if let Owner::App(o) = owner(from, by, windowed) {
        return By::App(names.name(o, windowed.contains(&o.pid)));
    }
    let mut now = from;
    for _ in 0..64 {
        match parent(now, by) {
            Some(up) if up.file == "explorer" => return By::Shell,
            Some(up) if root(up) => return By::Windows,
            Some(up) => now = up,
            None if windowed.contains(&now.pid) => return By::Shell,
            None => break,
        }
    }
    By::Unknown
}

/// 켠 앱이 이미 꺼졌을 때 보는 표시. 앱이 제 안에서 켜는 프로그램에 물려주는 환경 변수다. 앞에 있는 것부터 본다.
const MARKS: [(&str, &str); 6] = [
    ("T3CODE_THREAD_ID=", "T3 Code"),
    ("ORCA_TERMINAL_HANDLE=", "Orca"),
    ("CLAUDECODE=", "Claude Code"),
    ("CODEX_CI=", "Codex"),
    ("TERM_PROGRAM=vscode", names::EDITOR),
    ("TERMINAL_EMULATOR=JetBrains", names::JETBRAINS),
];

fn marked_by(pid: u32) -> By {
    marked(pid, &MARKS.map(|(mark, _)| mark)).map_or(By::Unknown, |i| By::App(MARKS[i].1.into()))
}

/// 앱에 딸려 온 부품인지. 앱과 같은 폴더에 들어 있으면 사용자가 켠 서버가 아니다.
fn part(p: &Process, by: &HashMap<u32, &Process>, windowed: &HashSet<u32>) -> bool {
    let Owner::App(o) = owner(p, by, windowed) else { return false };
    let (Some(mine), Some(app)) = (path_of(p.pid), path_of(o.pid)) else { return false };
    o.pid != p.pid && app.rsplit_once('\\').is_some_and(|(home, _)| mine.starts_with(&format!("{home}\\")))
}

// ---------------------------------------------------------------- 둘러보기

/// 켜진 지 이만큼 지나야 무엇인지 기억해 둔다(초)
const SETTLED: u64 = 10;

/// 한 번 알아낸 이름은 기억해 두고, 새로 켜진 것만 다시 살펴본다
#[derive(Default)]
pub struct Finder {
    names: Names,
    known: HashMap<(u32, i64), Option<About>>,
}

#[derive(Clone)]
struct About {
    name: String,
    kind: Option<&'static str>,
    web: bool,
    by: By,
}

impl Finder {
    pub fn look(&mut self) -> Seen {
        if let Some(fake) = hooks::servers() {
            return fake;
        }
        // 프로그램을 먼저 본다. 그 사이에 번호의 주인이 바뀌어도 포트와 엮이는 것은 이미 꺼진 쪽이라, 엉뚱한 것을 끄지 않는다.
        let (all, windowed) = (everyone(), win::owners());
        let mut open: BTreeMap<u32, Vec<Port>> = BTreeMap::new();
        let mut users: HashMap<u16, HashSet<u32>> = HashMap::new();
        for p in ports() {
            users.entry(p.number).or_default().insert(p.pid);
            if hooks::may_see(p.pid) {
                open.entry(p.pid).or_default().push(p);
            }
        }
        let by: HashMap<u32, &Process> = all.iter().map(|p| (p.pid, p)).collect();
        self.known.retain(|(pid, born), _| by.get(pid).is_some_and(|p| p.born == *born));

        let (mut servers, mut hidden) = (vec![], HashSet::new());
        for (pid, open) in open {
            let Some(p) = by.get(&pid).copied() else { continue };
            let known = self.known.get(&(pid, p.born)).cloned();
            let about = known.unwrap_or_else(|| about(p, &by, &windowed, &mut self.names));
            // 막 켜진 앱은 아직 창을 띄우지 않았을 수 있으니 조금 뒤에 다시 살펴본다
            if seconds_since(p.born) >= SETTLED {
                self.known.insert((pid, p.born), about.clone());
            }
            let Some(a) = about else {
                if let (Place::Mine, Owner::App(o)) = (p.place, owner(p, &by, &windowed)) {
                    hidden.insert(o.pid);
                }
                continue;
            };
            let mut numbers: Vec<u16> = open.iter().map(|p| p.number).collect();
            numbers.sort_unstable();
            numbers.dedup();
            // 컨테이너는 저마다 다른 서버다
            let apart = matches!(a.by, By::Docker | By::Wsl);
            for ports in if apart { numbers.chunks(1) } else { numbers.chunks(numbers.len()) } {
                servers.push(Server {
                    pid,
                    born: p.born,
                    ports: ports.to_vec(),
                    link: a.web.then(|| link(ports[0], &open, users[&ports[0]].len() > 1)),
                    name: a.name.clone(),
                    kind: a.kind,
                    by: a.by.clone(),
                    age: seconds_since(p.born),
                    memory: None,
                });
            }
        }
        let known = servers.iter().filter(|s| !matches!(s.by, By::Docker | By::Wsl)).map(|s| s.pid).collect();
        let used = shares(&all, &by, &known, &windowed);
        for s in &mut servers {
            s.memory = used.get(&s.pid).copied();
        }
        servers.sort_by_key(|s| (Reverse(s.memory), s.ports[0], s.pid));
        Seen { servers, hidden: hidden.len() }
    }
}

/// 서버마다 쓰는 메모리. 서버가 켠 것도 그 서버의 몫이고, 서버가 다른 서버를 켰으면 저마다의 몫으로 나눈다.
fn shares(
    all: &[Process],
    by: &HashMap<u32, &Process>,
    servers: &HashSet<u32>,
    windowed: &HashSet<u32>,
) -> HashMap<u32, u64> {
    let mut used = HashMap::new();
    for p in all {
        let mut now = p;
        for _ in 0..64 {
            if servers.contains(&now.pid) {
                *used.entry(now.pid).or_default() += p.memory;
                break;
            }
            // 서버가 띄운 브라우저처럼 창이 있는 것은 따로 쓰는 앱이다
            match parent(now, by).filter(|_| !windowed.contains(&now.pid)) {
                Some(up) => now = up,
                None => break,
            }
        }
    }
    used
}

/// 서버가 아니면 None
fn about(p: &Process, by: &HashMap<u32, &Process>, windowed: &HashSet<u32>, names: &mut Names) -> Option<About> {
    if let Some((_, name, by)) = RELAYS.iter().find(|r| r.0 == p.file && p.place == Place::Mine) {
        return Some(About { name: name.to_string(), kind: None, web: true, by: by.clone() });
    }
    let command = command(p.pid).unwrap_or_default();
    let known = kind(p, &command);
    if p.place != Place::Mine {
        let (name, shape) = known.filter(|_| p.place == Place::Service)?;
        return Some(About { name: name.into(), kind: None, web: shape == Web, by: By::Service });
    }
    // 만든 프로그램을 명령 창이나 빌드 도구로 바로 켠 것도 서버로 본다
    if known.is_none() && (windowed.contains(&p.pid) || !parent(p, by).is_some_and(helper)) {
        return None;
    }
    let home = std::env::var("USERPROFILE").ok();
    let title = title(folder(p.pid).as_deref(), &command, &theirs(), home.as_deref(), &|p| near(p) && p.is_file());
    if title.is_none() && part(p, by, windowed) {
        return None;
    }
    let web = known.is_none_or(|k| k.1 == Web);
    let (name, kind) = match (known, title) {
        (Some((kind, Web)), Some(title)) => (title, Some(kind)),
        (Some((name, _)), _) => (name.to_string(), None),
        (None, _) => (p.file.clone(), None),
    };
    let by = match starter(p, by, windowed, names) {
        By::Unknown => marked_by(p.pid),
        by => by,
    };
    Some(About { name, kind, web, by })
}

/// 브라우저로 열 주소. 같은 번호를 다른 프로그램도 쓰고 있으면(`shared`) localhost 가 어느 쪽인지 알 수 없어서 주소를 그대로 적는다.
fn link(port: u16, open: &[Port], shared: bool) -> String {
    let at: Vec<IpAddr> = open.iter().filter(|p| p.number == port).map(|p| p.at).collect();
    let usual = |ip: &IpAddr| ip.is_unspecified() || ["127.0.0.1", "::1"].contains(&ip.to_string().as_str());
    // 모든 주소로 받는 것보다 한 주소로만 받는 것이 이긴다
    match at.iter().min_by_key(|ip| ip.is_unspecified()) {
        Some(ip) if shared || !at.iter().any(usual) => match ip {
            IpAddr::V4(ip) if ip.is_unspecified() => format!("http://127.0.0.1:{port}"),
            IpAddr::V4(ip) => format!("http://{ip}:{port}"),
            IpAddr::V6(ip) if ip.is_unspecified() => format!("http://[::1]:{port}"),
            IpAddr::V6(ip) => format!("http://[{ip}]:{port}"),
        },
        _ => format!("http://localhost:{port}"),
    }
}

// ---------------------------------------------------------------- 끄기

/// 함께 끌 것. 맨 앞은 서버이고, 그 뒤는 서버가 켠 것들이다.
/// 서버를 켠 쪽(명령 창, 편집기)과, 서버가 켰더라도 창이 있는 앱은 건드리지 않는다.
fn family<'a>(p: &'a Process, all: &'a [Process], windowed: &HashSet<u32>, me: u32) -> Vec<&'a Process> {
    let mut found = vec![p];
    let mut at = 0;
    while at < found.len() {
        let up = found[at];
        for kid in all.iter().filter(|k| k.parent == up.pid && k.born >= up.born) {
            let spare = kid.pid == me || windowed.contains(&kid.pid) || kid.place != Place::Mine;
            if !spare && !found.iter().any(|f| f.pid == kid.pid) {
                found.push(kid);
            }
        }
        at += 1;
    }
    found
}

/// 서버를 끈다. 다시 켜지는지까지 보느라 몇 초 걸린다.
pub fn stop(s: &Server) -> Stopped {
    let all = everyone();
    let Some(p) = all.iter().find(|p| (p.pid, p.born) == (s.pid, s.born)) else { return Stopped::Gone };
    if !s.can_stop() || !hooks::may_see(s.pid) {
        return Stopped::Denied;
    }
    let holding =
        || -> HashSet<u32> { ports().iter().filter(|q| s.ports.contains(&q.number)).map(|q| q.pid).collect() };
    // 먼저 모두 열어 두어야, 끄는 사이에 번호가 다른 프로그램에 돌아가지 않는다
    let open = |p: &&Process| Running::open(p.pid).filter(|r| r.born() == Some(p.born));
    let family = family(p, &all, &win::owners(), std::process::id());
    let Some(server) = open(&family[0]) else { return Stopped::Denied };
    let others: Vec<Running> = family[1..].iter().filter_map(open).collect();
    // 화면에 보인 포트를 지금도 이 프로그램이 열어 두고 있을 때만 끈다
    let before = holding();
    if !before.contains(&s.pid) {
        return Stopped::Gone;
    }
    server.kill();
    others.iter().for_each(Running::kill);
    if !server.ends_within(5_000) {
        return Stopped::Denied;
    }
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(250));
        if holding().iter().any(|pid| !before.contains(pid)) {
            return Stopped::Back;
        }
    }
    Stopped::Done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, born: i64, file: &str) -> Process {
        Process { pid, parent, born, file: file.into(), ..Default::default() }
    }

    #[test]
    fn 무엇인지_알아본다() {
        let of = |file: &str, command: &str| kind(&p(1, 0, 0, file), command);
        assert_eq!(
            of("node", r"node C:\w\shop\node_modules\next\dist\server\lib\start-server.js"),
            Some(("Next.js", Web))
        );
        assert_eq!(of("node", "node C:/w/shop/node_modules/vite/bin/vite.js"), Some(("Vite", Web)));
        assert_eq!(of("node", "node server.js"), Some(("Node.js", Web)));
        assert_eq!(
            of("java", "java -cp x org.gradle.launcher.daemon.bootstrap.GradleDaemon 8.5"),
            Some(("Gradle", Tool))
        );
        assert_eq!(of("java", "java -Dspring.output.ansi.enabled=always com.x.App"), Some(("Spring", Web)));
        assert_eq!(of("python", "python -m http.server 8000"), Some(("파일 서버", Web)));
        assert_eq!(of("postgres", r"postgres -D C:\spring"), Some(("PostgreSQL", Data)));
        assert_eq!(of("kakaotalk", ""), None);
    }

    #[test]
    fn 명령을_프로그램이_받는_대로_나눈다() {
        for (command, want) in [
            ("", vec![]),
            (r#""C:\a b\"x y"#, vec![r"C:\a b\x", "y"]),
            ("a  b\t c ", vec!["a", "b", "c"]),
            ("a b\u{a0}c d\ne", vec!["a", "b\u{a0}c", "d\ne"]),
            (r#"a "" "b c"d"#, vec!["a", "", "b cd"]),
            (r#"a b\c\\"d e\\" f\"g"#, vec!["a", r"b\c\d e\", r#"f"g"#]),
            (r#"a "b""c d" "e"" f"#, vec!["a", r#"b"c d"#, r#"e" f"#]),
        ] {
            assert_eq!(words(command), want, "{command}");
        }
    }

    /// 진짜 프로그램이 받는 낱말과 견준다: cargo test 견주기 -- --ignored
    #[test]
    #[ignore]
    fn 나눈_낱말을_진짜와_견주기() {
        use std::os::windows::process::CommandExt;
        let mut seed = 7u32;
        for _ in 0..300 {
            let raw: String = (0..14)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    [' ', '\t', '"', '"', '\\', '\\', 'a', '\u{a0}'][(seed >> 16) as usize % 8]
                })
                .collect();
            let code = "import sys;sys.stdout.buffer.write('|'.join(['x']+sys.argv[1:]).encode())";
            let out = std::process::Command::new("python").args(["-c", code]).raw_arg(&raw).output().unwrap();
            let mine: Vec<String> = words(&format!("x {raw}"));
            assert_eq!(mine.join("|"), String::from_utf8(out.stdout).unwrap(), "{raw:?}");
        }
    }

    #[test]
    fn 프로젝트_이름을_찾는다() {
        let theirs = [r"c:\windows".to_string(), r"c:\program files".into(), r"c:\users\me\appdata".into()];
        let of = |folder: Option<&str>, command: &str| {
            let there = |p: &Path| p.extension().is_some_and(|e| ["js", "py", "jar"].contains(&&*e.to_string_lossy()));
            title(folder, command, &theirs, Some(r"C:\Users\me"), &|p| there(p) && !p.ends_with("secret.js"))
        };
        assert_eq!(of(Some(r"C:\work\my-shop"), "").as_deref(), Some("my-shop"));
        assert_eq!(of(Some(r"C:\work\my-shop\backend"), "").as_deref(), Some("my-shop/backend"));
        assert_eq!(of(Some(r"C:\Users\me\.t3\worktrees\feat-x"), "").as_deref(), Some("feat-x"));
        assert_eq!(of(Some(r"C:\app"), "").as_deref(), Some("app")); // 위에 폴더가 없다
        let next = r#""C:\Program Files\nodejs\node.exe" "C:\work\my shop\node_modules\next\x.js" --port 3000"#;
        for folder in
            [None, Some(r"C:\Windows\System32"), Some(r"C:\Users\me"), Some("C:"), Some(r"C:\Program Files\x")]
        {
            assert_eq!(of(folder, next).as_deref(), Some("my shop"), "{folder:?}");
        }
        assert_eq!(
            of(None, r"java -jar C:/work/build/libs/shop-1.0.jar --password=1234").as_deref(),
            Some("shop-1.0.jar")
        );
        assert_eq!(of(None, r"python C:\Users\me\AppData\Local\Temp\x\serve.py").as_deref(), Some("serve.py"));
        let tool = r"node C:\Users\me\AppData\Roaming\npm\node_modules\@team\proxy\dist\cli.js start";
        assert_eq!(of(None, tool).as_deref(), Some("proxy"));
        assert_eq!(of(None, &tool.replace(r"@team\", "")).as_deref(), Some("proxy"));
        // 실행기에 맨 먼저 적은 파일만 본다
        for shown in [
            r"node --watch C:\work\serve.js --password C:\work\x.js",
            r"node --require dotenv/config --inspect=80 C:\work\serve.js",
            r"java -Xmx1g -cp C:\lib\a.jar -Dkey=1 -jar C:\work\serve.js",
            r#""C:\Program Files\deno\deno.exe" run --allow-net=:80 C:\work\serve.js"#,
            "bun C:/work/serve.js",
            r#"node C:\work\serve.js "" "a\"" C:\work\x.js"#,
            r#"node -r "" C:\work\serve.js C:\work\x.js"#,
            r#"node -r "a\" C:\work\x.js" "C:\work\serve.js""#,
            r#"node -r "a"" C:\work\x.js" C:\work\serve.js"#,
            r"node --inspect --inspect-port=9230 C:\work\serve.js",
            r"node --inspect-port 9230 C:\work\serve.js",
            r"python -u -X dev C:\work\serve.js",
            r"py -3.12 C:\work\serve.js",
            r"php -S localhost:80 C:\work\serve.js",
            r"dotnet exec C:\work\serve.js",
        ] {
            assert_eq!(of(Some(r"C:\Users\me"), shown).as_deref(), Some("serve.js"), "{shown}");
        }
        // 알 수 없을 때 명령을 대신 보이지 않는다
        for hidden in [
            "node --token=secret",
            "node --token=x.js",
            "node --token x.js",
            r"node --token C:\x.js",
            r"node --key=C:\node_modules\x.js",
            r"node C:\work\secret.js",
            "node serve.js",
            r"node start C:\work\x.js",
            r"node -e 1 C:\work\x.js",
            r"node --eval=1 C:\work\x.js",
            r"node -pe 1 C:\work\x.js",
            r"node --print=1 C:\work\x.js",
            r#"node "" C:\work\x.js"#,
            "java -Dpassword=a\u{a0}C:\\work\\x.js",
            "java -Dpassword=a\nC:\\work\\x.js",
            r#"java -Dpassword="a\" C:\work\x.js" -jar"#,
            r"java -jar -Dapp.jar C:\work\x.js",
            r"java -jar -cp C:\work\a.jar C:\work\x.js",
            r"node - C:\work\x.js",
            r"php -r 1 C:\work\x.js",
            r"bun run run C:\work\x.js",
            r"dotnet run C:\work\x.js",
            r"my-server C:\work\x.js",
            r"python - x.js",
            r"python -m http.server --password x.js",
            r"python -Imhttp.server C:\node_modules\x\y.js",
            r"python run C:\work\x.js",
            r"java -cp lib com.shop.Main C:\work\x.js",
            r"deno run - C:\work\x.js",
            r"dotnet run --password C:\work\x.js",
            "node",
            "",
        ] {
            for folder in [None, Some(r"C:\Users\me")] {
                assert_eq!(of(folder, hidden), None, "{hidden}");
            }
        }
        // 이름이 비슷할 뿐인 폴더는 Windows 폴더가 아니다
        assert_eq!(of(Some(r"C:\Windows-tools"), "").as_deref(), Some("Windows-tools"));
    }

    #[test]
    fn 누가_켰는지_안다() {
        let all = [
            p(1, 0, 0, "explorer"),
            p(2, 0, 0, "svchost"),
            p(10, 1, 1, "cmd"),
            p(11, 10, 2, "node"),
            p(20, 2, 1, "wscript"),
            p(21, 20, 2, "bun"),
            p(30, 99, 5, "python"),
            p(40, 10, 5, "my-server"),
        ];
        let by: HashMap<u32, &Process> = all.iter().map(|p| (p.pid, p)).collect();
        let of = |pid: u32| starter(by[&pid], &by, &HashSet::from([10]), &mut Names::default());
        assert_eq!(of(11), By::Shell);
        assert_eq!(of(21), By::Windows);
        assert_eq!(of(30), By::Unknown);
        assert_eq!(of(40), By::Shell);
    }

    #[test]
    fn 켠_앱이_꺼졌으면_물려받은_표시로_안다() {
        use std::process::{Command, Stdio};
        let by = |set: &[(&str, &str)]| {
            let mut c = Command::new("cmd");
            c.args(["/c", "set /p x="]).env_clear().env("PASSWORD", "TERM_PROGRAM=vscode");
            c.envs(set.iter().copied()).stdin(Stdio::piped()).stdout(Stdio::null());
            let mut child = c.spawn().unwrap();
            let by = marked_by(child.id());
            child.kill().unwrap();
            child.wait().unwrap();
            by
        };
        let app = |name: &str| By::App(name.into());
        assert_eq!(by(&[]), By::Unknown); // 값에 같은 글이 있어도 표시가 아니다
        assert_eq!(by(&[("Term_Program", "vscode")]), app("코드 편집기"));
        assert_eq!(by(&[("TERM_PROGRAM", "other")]), By::Unknown);
        // 앱이 켠 도우미가 다시 켠 것이면 앱을 앞세운다
        assert_eq!(by(&[("CLAUDECODE", "1"), ("T3CODE_THREAD_ID", "a")]), app("T3 Code"));
        assert_eq!(marked_by(4), By::Unknown);
    }

    #[test]
    fn 서버와_서버가_켠_것만_끈다() {
        let all = [
            p(1, 0, 0, "explorer"),
            p(5, 1, 1, "cmd"),
            p(6, 5, 2, "node"), // npm
            p(7, 6, 3, "node"), // 서버
            p(8, 7, 4, "node"),
            p(9, 8, 5, "esbuild"),
            p(12, 7, 6, "editor"), // 서버가 켰지만 창이 있는 앱
            p(13, 12, 7, "git"),
            p(14, 7, 1, "game"), // 서버보다 먼저 켜졌으니, 번호만 같은 남이 켠 것이다
            p(15, 7, 8, "autoboost"),
        ];
        let pids = |at: usize| -> Vec<u32> {
            family(&all[at], &all, &HashSet::from([5, 12]), 15).iter().map(|p| p.pid).collect()
        };
        assert_eq!(pids(3), [7, 8, 9]);
        assert_eq!(pids(5), [9]);
    }

    #[test]
    fn 포트를_열고_있지_않으면_끄지_않는다() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let born = Running::open(child.id()).unwrap().born().unwrap();
        // 이 포트는 우리가 열어 두었다
        let listen = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ports = vec![listen.local_addr().unwrap().port()];
        let s = |born| Server {
            pid: child.id(),
            born,
            ports: ports.clone(),
            link: None,
            name: "x".into(),
            kind: None,
            by: By::Shell,
            age: 0,
            memory: None,
        };
        let how = [stop(&s(born)), stop(&s(born - 1))];
        let alive = child.try_wait().unwrap().is_none();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!((how, alive), ([Stopped::Gone; 2], true));
    }

    #[test]
    fn 여는_주소를_만든다() {
        let at = |ip: &str| Port { number: 3000, pid: 1, at: ip.parse().unwrap() };
        for (ips, shared, want) in [
            (&["0.0.0.0"][..], false, "http://localhost:3000"),
            (&["::"], false, "http://localhost:3000"),
            (&["192.168.0.2", "127.0.0.1"], false, "http://localhost:3000"),
            (&["127.0.0.3"], false, "http://127.0.0.3:3000"),
            (&["fe80::1"], false, "http://[fe80::1]:3000"),
            // 같은 번호를 다른 프로그램도 쓴다
            (&["127.0.0.1"], true, "http://127.0.0.1:3000"),
            (&["::1"], true, "http://[::1]:3000"),
            (&["0.0.0.0", "::"], true, "http://127.0.0.1:3000"),
            (&["::"], true, "http://[::1]:3000"),
        ] {
            assert_eq!(link(3000, &ips.iter().map(|ip| at(ip)).collect::<Vec<_>>(), shared), want);
        }
    }

    #[test]
    fn 진짜_서버를_찾는다() {
        let listen = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listen.local_addr().unwrap().port();
        let me = std::process::id();
        assert!(ports().iter().any(|p| (p.number, p.pid) == (port, me) && p.at.is_loopback()));
        assert!(command(me).unwrap().contains("auto_boost"));
        let here = std::env::current_dir().unwrap().to_string_lossy().to_string();
        assert_eq!(folder(me).unwrap().to_lowercase(), here.to_lowercase());
        assert_eq!(folder(4), None);
    }

    /// 이 PC 에서 무엇이 보이는지 눈으로 볼 때: cargo test 둘러보기 -- --ignored --nocapture
    #[test]
    #[ignore]
    fn 둘러보기() {
        let mut f = Finder::default();
        let t = std::time::Instant::now();
        let seen = f.look();
        let first = t.elapsed();
        f.look();
        println!("처음 {first:?}, 다음 {:?}, 뺀 앱 {}", t.elapsed() - first, seen.hidden);
        seen.servers.iter().for_each(|s| println!("{s:?}"));
    }
}
