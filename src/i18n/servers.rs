use super::Lang;

messages! {
    sorted: "메모리를 많이 쓰는 순서예요" => "Sorted by memory use",
    unsaved_work: "저장하지 않은 작업이 있으면 사라져요" => "Unsaved work will be lost.",
    port_hint: "포트를 누르면 브라우저로 열려요" => "Click a port to open it in your browser.",
    stopping: "끄는 중" => "Wait…",
    confirm_stop: "정말 끌까요?" => "Stop now?",
    stop: "끄기" => "Stop",
    no_servers: "켜져 있는 서버가 없어요" => "No servers running",
    server_intro: "개발할 때 켠 로컬 서버와 데이터베이스가 여기에 나와요" => "Local development servers and databases appear here.",
    server_intro_more: "누가 켰는지 보고, 쓰지 않는 것은 바로 끌 수 있어요" => "See what started them and stop any you no longer need.",
    shell: "명령 창에서 켬" => "From terminal",
    windows: "Windows가 켬" => "From Windows",
    unknown: "켠 곳은 알 수 없어요" => "Unknown source",
    service: "Windows 서비스" => "Windows service",
    docker: "Docker에서 끌 수 있어요" => "Stop in Docker",
    wsl: "WSL에서 끌 수 있어요" => "Stop in WSL",
}

formats! {
    restarted_by(port: u16, app: &str): "{port}번이 다시 켜졌어요. {app}에서 꺼 주세요" => "Port {port} restarted. Stop it in {app}.",
    restarted(port: u16): "{port}번이 다시 켜졌어요. 처음 켠 곳에서 꺼 주세요" => "Port {port} restarted. Stop it in the original app.",
    server_stopped(port: u16): "{port}번 서버를 껐어요" => "Stopped the server on port {port}.",
    already_off(port: u16): "{port}번은 이미 꺼져 있었어요" => "Port {port} was already closed.",
    stop_denied(port: u16): "Windows가 막아서 {port}번을 끄지 못했어요" => "Windows blocked stopping port {port}.",
    running(n: usize): "켜져 있는 서버 {n}개" => "Running servers · {n}",
    hidden_apps(n: usize): "앱 {n}개가 속에서 쓰는 것은 뺐어요" => "Apps with hidden internal ports · {n}",
    server_total(size: &str, about: &str): "모두 합쳐 {size} · {about}" => "{size} total · {about}",
    stopping_port(port: u16): "{port}번 서버를 끄는 중이에요" => "Stopping the server on port {port}…",
    more_ports(n: usize): "외 {n}개" => "+{n} more",
    started_by(app: &str): "{app}에서 켬" => "From {app}",
    uptime_minutes(m: u64): "{m}분째" => "{m}m",
    uptime_hours(h: u64): "{h}시간째" => "{h}h",
    uptime_days(d: u64): "{d}일째" => "{d}d",
}
