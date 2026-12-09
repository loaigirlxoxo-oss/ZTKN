// AI ツールのプラン使用量(残量%・リセット時刻)を取得するコレクタ。
// - Claude  : /api/oauth/usage REST API（OAuth token 認証）
// - Codex   : ローカル CLI app-server への stdio JSON-RPC
// - Antigravity: Antigravity CLI の `agy usage --json`
// - Muse    : muse.ai 設定画面の読み取り処理（Muse アプリの Python 経由。muse_usage.py）
// 非公開/内部 API が多いので防御的にパースし、失敗はソフトに扱う。

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

// フロントへ渡す Claude 使用量。% は 0..100、reset は unix epoch ミリ秒（0=不明）。
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct ClaudeUsage {
    pub session_pct: f64, // 5時間枠の使用率
    pub session_reset: i64,
    pub weekly_pct: f64, // 7日枠の使用率
    pub weekly_reset: i64,
    pub scoped_pct: f64, // モデル別週枠(Opus/Fable等)。無ければ0
    pub scoped_reset: i64,
    pub scoped_label: String,
    pub overage_enabled: bool, // 従量オーバー可否
}

const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const OAUTH_BETA: &str = "oauth-2025-04-20";

// 0..100 に丸めた百分率。数値でなければ 0。
fn pct(v: &Value) -> f64 {
    v.as_f64().map(|f| f.clamp(0.0, 100.0)).unwrap_or(0.0)
}

// RFC3339("...+00:00" / "...Z") を epoch ミリ秒へ。解釈不能は 0。
fn iso_to_epoch_ms(v: &Value) -> i64 {
    v.as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

// /api/oauth/usage のレスポンス本文を ClaudeUsage へ。欠損は 0/空にフォールバック（パニックさせない）。
pub fn parse_claude_usage(body: &str) -> Result<ClaudeUsage, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("bad json: {e}"))?;
    if !v.is_object() {
        return Err("unexpected /api/oauth/usage payload".into());
    }
    let five = &v["five_hour"];
    let seven = &v["seven_day"];

    // モデル別週枠は limits[] の kind=="weekly_scoped"。使用率が最大の1件を採る
    // （＝ユーザーが最も枠に近いモデル。将来モデルが増えてもコード変更不要）。
    let mut scoped_pct = 0.0;
    let mut scoped_reset = 0;
    let mut scoped_label = String::new();
    if let Some(limits) = v["limits"].as_array() {
        let mut best = -1.0;
        for lim in limits {
            if lim["kind"].as_str() != Some("weekly_scoped") {
                continue;
            }
            let label = lim["scope"]["model"]["display_name"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            if label.is_empty() {
                continue;
            }
            let p = pct(&lim["percent"]);
            if p > best {
                best = p;
                scoped_pct = p;
                scoped_reset = iso_to_epoch_ms(&lim["resets_at"]);
                scoped_label = label;
            }
        }
    }

    Ok(ClaudeUsage {
        session_pct: pct(&five["utilization"]),
        session_reset: iso_to_epoch_ms(&five["resets_at"]),
        weekly_pct: pct(&seven["utilization"]),
        weekly_reset: iso_to_epoch_ms(&seven["resets_at"]),
        scoped_pct,
        scoped_reset,
        scoped_label,
        overage_enabled: v["extra_usage"]["is_enabled"].as_bool().unwrap_or(false),
    })
}

// 使用量を既存 sensor パイプライン互換の {source, sensors:[...]} JSON にする。
// フロントは既存のカタログ/ピッカー/valueOf/ゲージ描画をそのまま使える（id は hw|name|type）。
// 値は使用率(used%) 0..100。リセット時刻は段階3(カウントダウン)で別途扱う。
// 使用率(0..100, unit=%) と リセット時刻(epoch ms, type=Reset) の2系統を sensor エントリ配列にする。
// リセットはフロントで %t トークン＝残り時間カウントダウンとして描画する。
fn claude_sensors(u: &ClaudeUsage) -> Vec<Value> {
    let pct = |name: &str, value: f64| {
        json!({ "id": format!("Claude|{name}|Usage"), "name": name, "hw": "Claude", "type": "Usage", "unit": "%", "value": value })
    };
    let reset = |name: &str, value: i64| {
        json!({ "id": format!("Claude|{name}|Reset"), "name": name, "hw": "Claude", "type": "Reset", "unit": "", "value": value })
    };
    let mut sensors = vec![
        pct("5h 使用率", u.session_pct),
        reset("5h リセット", u.session_reset),
        pct("7d 使用率", u.weekly_pct),
        reset("7d リセット", u.weekly_reset),
    ];
    if !u.scoped_label.is_empty() {
        sensors.push(pct(&format!("{} 週枠", u.scoped_label), u.scoped_pct));
        sensors.push(reset(&format!("{} 週枠リセット", u.scoped_label), u.scoped_reset));
    }
    sensors
}

// 全 AI ツールを1つの usage イベントにまとめる。常に全部入りで出す（片方だけ出すともう片方が消えるため）。
pub fn usage_event_json(
    claude: Option<&ClaudeUsage>,
    codex: Option<&CodexUsage>,
    antigravity: Option<&AntigravityUsage>,
    muse: Option<&MuseUsage>,
) -> String {
    let mut sensors: Vec<Value> = vec![];
    if let Some(c) = claude { sensors.extend(claude_sensors(c)); }
    if let Some(c) = codex { sensors.extend(codex_sensors(c)); }
    if let Some(a) = antigravity { sensors.extend(antigravity_sensors(a)); }
    if let Some(m) = muse { sensors.extend(muse_sensors(m)); }
    json!({ "source": "usage", "sensors": sensors }).to_string()
}

// 起動時シード等で Claude 単体を出す薄いラッパ。
pub fn claude_usage_event_json(u: &ClaudeUsage) -> String {
    usage_event_json(Some(u), None, None, None)
}

// OAuth アクセストークンを Claude Code と同じ探索順で得る。
// 環境変数 CLAUDE_CODE_OAUTH_TOKEN → ~/.claude/.credentials.json の claudeAiOauth.accessToken。
fn load_claude_token() -> Option<String> {
    if let Ok(t) = std::env::var("CLAUDE_CODE_OAUTH_TOKEN") {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Some(t);
        }
    }
    let path = dirs::home_dir()?.join(".claude").join(".credentials.json");
    let blob = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&blob).ok()?;
    let tok = v["claudeAiOauth"]["accessToken"].as_str()?.trim().to_string();
    if tok.is_empty() {
        None
    } else {
        Some(tok)
    }
}

// 実 API を叩いて Claude 使用量を取得。外部通信なのでタイムアウトを付ける。
pub fn fetch_claude_usage() -> Result<ClaudeUsage, String> {
    let token =
        load_claude_token().ok_or_else(|| "no Claude credentials (run `claude` to log in)".to_string())?;
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("tls init: {e}"))?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .tls_connector(std::sync::Arc::new(tls))
        .build();
    let resp = agent
        .get(CLAUDE_USAGE_URL)
        .set("Authorization", &format!("Bearer {token}"))
        .set("anthropic-beta", OAUTH_BETA)
        .set("User-Agent", "ZTKN")
        .call();
    let body = match resp {
        Ok(r) => r.into_string().map_err(|e| format!("read body: {e}"))?,
        Err(ureq::Error::Status(code, _)) => {
            return Err(match code {
                401 => "unauthorized (credentials expired? re-login)".into(),
                429 => "rate limited".into(),
                _ => format!("http {code}"),
            })
        }
        Err(e) => return Err(format!("request failed: {e}")),
    };
    parse_claude_usage(&body)
}

// ---- Codex（OpenAI）の使用量。ローカル codex CLI の app-server に stdio JSON-RPC で問い合わせる ----

// フロントへ渡す Codex 使用量。% は 0..100、reset は epoch ミリ秒。
// プランにより 5h枠だけ／7d枠だけ／両方 とまちまちなので、存在する枠だけ has_* で持つ。
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct CodexUsage {
    pub h5_pct: f64,
    pub h5_reset: i64,
    pub has_5h: bool,
    pub d7_pct: f64,
    pub d7_reset: i64,
    pub has_7d: bool,
    /// 長い方の枠の呼び名。枠の長さはプランで違う（plus は7日、Go は30日）ので、実際の長さから付ける。
    pub long_label: String,
}

// 枠の長さ(分)を呼び名に。日単位で割り切れれば "7d" "30d"、そうでなければ時間で "12h"。
fn window_label(mins: i64) -> String {
    if mins > 0 && mins % 1440 == 0 {
        format!("{}d", mins / 1440)
    } else if mins > 0 && mins % 60 == 0 {
        format!("{}h", mins / 60)
    } else {
        "7d".into() // 長さが返ってこないときは、従来の呼び名にしておく
    }
}

fn codex_sensors(u: &CodexUsage) -> Vec<Value> {
    let pct = |name: &str, value: f64| {
        json!({ "id": format!("Codex|{name}|Usage"), "name": name, "hw": "Codex", "type": "Usage", "unit": "%", "value": value })
    };
    let reset = |name: &str, value: i64| {
        json!({ "id": format!("Codex|{name}|Reset"), "name": name, "hw": "Codex", "type": "Reset", "unit": "", "value": value })
    };
    let mut s = vec![];
    if u.has_5h {
        s.push(pct("5h 使用率", u.h5_pct));
        s.push(reset("5h リセット", u.h5_reset));
    }
    if u.has_7d {
        s.push(pct(&format!("{} 使用率", u.long_label), u.d7_pct));
        s.push(reset(&format!("{} リセット", u.long_label), u.d7_reset));
    }
    s
}

// account/rateLimits/read の result を CodexUsage へ（防御的）。
// primary/secondary を位置ではなく windowDurationMins で 5h枠(≤720分)/長い枠 に振り分ける
// （実機 plus は primary=10080分=7d の1枠のみ等、プラン差があるため）。resetsAt は epoch秒→ms。
pub fn parse_codex_rate_limits(result: &Value) -> Option<CodexUsage> {
    let limits = result.get("rateLimits")?;
    let mut u = CodexUsage::default();
    let mut any = false;
    for key in ["primary", "secondary"] {
        let block = &limits[key];
        let Some(pct) = block.get("usedPercent").and_then(|v| v.as_f64()) else {
            continue;
        };
        let pct = pct.clamp(0.0, 100.0);
        let reset = block.get("resetsAt").and_then(|r| r.as_i64()).unwrap_or(0);
        let reset_ms = if reset > 0 && reset < 1_000_000_000_000 { reset * 1000 } else { reset };
        let mins = block.get("windowDurationMins").and_then(|v| v.as_i64()).unwrap_or(0);
        any = true;
        if mins > 0 && mins <= 720 {
            u.h5_pct = pct;
            u.h5_reset = reset_ms;
            u.has_5h = true;
        } else {
            u.d7_pct = pct;
            u.d7_reset = reset_ms;
            u.has_7d = true;
            u.long_label = window_label(mins);
        }
    }
    if any {
        Some(u)
    } else {
        None
    }
}

// PATH から codex を解決。実行可能拡張子(.exe/.cmd/.bat)を優先（where は拡張子なしのshimも返す）。
fn find_codex() -> Option<String> {
    if let Ok(p) = std::env::var("CODEX_BIN") {
        let p = p.trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    let mut cmd = Command::new("where");
    cmd.arg("codex");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    lines.sort_by_key(|l| {
        let low = l.to_ascii_lowercase();
        if low.ends_with(".exe") { 0 } else if low.ends_with(".cmd") || low.ends_with(".bat") { 1 } else { 2 }
    });
    lines.into_iter().next()
}

fn codex_command(bin: &str) -> Command {
    let low = bin.to_ascii_lowercase();
    // .cmd/.bat は cmd.exe 経由でないと起動できない
    let mut c = if low.ends_with(".cmd") || low.ends_with(".bat") {
        let mut c = Command::new("cmd");
        c.args(["/C", bin, "app-server"]);
        c
    } else {
        let mut c = Command::new(bin);
        c.arg("app-server");
        c
    };
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    // cmd.exe 経由起動だと子(node)が残るため、ツリーごと確実に終了させる
    let mut cmd = Command::new("taskkill");
    cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x08000000);
    let _ = cmd.output();
}

// initialize -> initialized -> account/rateLimits/read を1往復する。
fn codex_rpc(stdin: &mut std::process::ChildStdin, stdout: std::process::ChildStdout) -> Result<CodexUsage, String> {
    fn send(w: &mut std::process::ChildStdin, v: &Value) -> Result<(), String> {
        let mut line = v.to_string();
        line.push('\n');
        w.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())
    }
    send(stdin, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"ZTKN","title":"ZTKN","version":"0"}}}))?;
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("codex app-server closed before init".into());
        }
        if let Ok(msg) = serde_json::from_str::<Value>(line.trim()) {
            if msg.get("id").and_then(|i| i.as_i64()) == Some(1) {
                break;
            }
        }
    }
    send(stdin, &json!({"jsonrpc":"2.0","method":"initialized"}))?;
    thread::sleep(Duration::from_millis(600)); // ハンドシェイク直後は一拍置かないと取りこぼす
    send(stdin, &json!({"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read","params":{}}))?;
    loop {
        line.clear();
        if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("codex app-server closed before rateLimits".into());
        }
        if let Ok(msg) = serde_json::from_str::<Value>(line.trim()) {
            if msg.get("id").and_then(|i| i.as_i64()) == Some(2) {
                let result = msg.get("result").ok_or_else(|| format!("codex rateLimits: no result in {msg}"))?;
                return parse_codex_rate_limits(result).ok_or_else(|| format!("codex rateLimits: no usable windows in {result}"));
            }
        }
    }
}

// codex app-server を起動して使用量を取る。spawnが重く固まり得るのでタイムアウト＋ツリー終了。
pub fn fetch_codex_usage() -> Result<CodexUsage, String> {
    let bin = find_codex().ok_or("codex not found on PATH")?;
    let mut child = codex_command(&bin).spawn().map_err(|e| format!("spawn codex: {e}"))?;
    let pid = child.id();
    let mut stdin = child.stdin.take().ok_or("codex: no stdin")?;
    let stdout = child.stdout.take().ok_or("codex: no stdout")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(codex_rpc(&mut stdin, stdout));
    });
    let outcome = rx.recv_timeout(Duration::from_secs(30)); // app-serverのコールドスタート耐性
    #[cfg(windows)]
    kill_tree(pid);
    #[cfg(not(windows))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
    match outcome {
        Ok(inner) => inner,
        Err(_) => Err("codex app-server timeout".into()),
    }
}

// ---- 外部コマンドの出力を時間制限つきで受け取る ----

// 子プロセスの標準出力を最後まで読む。固まったらツリーごと終了させてエラーにする。
fn run_capture(mut cmd: Command, timeout: Duration, what: &str) -> Result<String, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("{what}: spawn: {e}"))?;
    let pid = child.id();
    let mut stdout = child.stdout.take().ok_or_else(|| format!("{what}: no stdout"))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut s);
        let _ = tx.send(s);
    });
    let outcome = rx.recv_timeout(timeout);
    if outcome.is_err() {
        #[cfg(windows)]
        kill_tree(pid);
        #[cfg(not(windows))]
        {
            let _ = pid;
            let _ = child.kill();
        }
    }
    let _ = child.wait();
    outcome.map_err(|_| format!("{what}: timeout"))
}

// ---- Antigravity (Google) の使用量 ----
// Antigravity CLI の `agy usage --json` を呼ぶ。App / IDE / CLI は同じ枠を共有するので、
// どれも起動していなくても取れる（以前は IDE の language_server を叩いていて、IDE 起動中しか取れなかった）。
// 1回 5〜6 秒かかり、使用量は消費しない（2026-12-10 実測）。
// 枠は「モデルのグループ × 5時間／週」。残量(remaining_fraction)で返るので使用率へ直す。

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AgBucket {
    pub id: String,   // "gemini-5h" など。センサー ID に使う（表示名は変わりうる）
    pub name: String, // "Gemini 5h"
    pub used_pct: f64,
    pub reset_ms: i64, // 0 = 返ってこない（使っていない枠はリセット時刻が無い）
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct AntigravityUsage {
    pub buckets: Vec<AgBucket>,
}

fn ag_group_label(name: &str) -> String {
    match name {
        "Gemini Models" => "Gemini".into(),
        "Claude and GPT models" => "Claude/GPT".into(),
        other => other.into(),
    }
}

fn ag_window_label(window: &str) -> String {
    match window {
        "weekly" => "週".into(),
        other => other.into(), // "5h"
    }
}

pub fn parse_antigravity_usage(body: &str) -> Result<AntigravityUsage, String> {
    let v: Value = serde_json::from_str(body.trim()).map_err(|e| format!("json: {e}"))?;
    if v["status"].as_str() != Some("SUCCESS") {
        return Err(format!("status={} {}", v["status"], v["response"].as_str().unwrap_or("").trim()));
    }
    let groups = v["command"]["data"]["groups"].as_array().ok_or("no groups")?;
    let mut buckets = vec![];
    for g in groups {
        let group = ag_group_label(g["name"].as_str().unwrap_or("?"));
        for b in g["buckets"].as_array().into_iter().flatten() {
            let (Some(id), Some(remaining)) = (b["id"].as_str(), b["remaining_fraction"].as_f64()) else { continue };
            buckets.push(AgBucket {
                id: id.to_string(),
                name: format!("{group} {}", ag_window_label(b["window"].as_str().unwrap_or("?"))),
                used_pct: ((1.0 - remaining) * 100.0).clamp(0.0, 100.0),
                reset_ms: iso_to_epoch_ms(&b["reset_time"]),
            });
        }
    }
    Ok(AntigravityUsage { buckets })
}

fn antigravity_sensors(u: &AntigravityUsage) -> Vec<Value> {
    let mut s = vec![];
    for b in &u.buckets {
        s.push(json!({
            "id": format!("Antigravity|{}|Usage", b.id), "name": format!("{} 使用率", b.name),
            "hw": "Antigravity", "type": "Usage", "unit": "%", "value": b.used_pct
        }));
        if b.reset_ms > 0 {
            s.push(json!({
                "id": format!("Antigravity|{}|Reset", b.id), "name": format!("{} リセット", b.name),
                "hw": "Antigravity", "type": "Reset", "unit": "", "value": b.reset_ms
            }));
        }
    }
    s
}

// agy の場所: 環境変数 AGY_BIN → 標準のインストール先 → PATH。
fn find_agy() -> Option<String> {
    if let Ok(p) = std::env::var("AGY_BIN") {
        if !p.trim().is_empty() {
            return Some(p.trim().to_string());
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = std::path::Path::new(&local).join("agy").join("bin").join("agy.exe");
        if p.is_file() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    let mut cmd = Command::new("where");
    cmd.arg("agy");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().map(str::trim).find(|l| !l.is_empty()).map(String::from)
}

pub fn fetch_antigravity_usage() -> Result<AntigravityUsage, String> {
    let bin = find_agy().ok_or("agy (Antigravity CLI) not found")?;
    let mut cmd = Command::new(bin);
    cmd.args(["usage", "--json"]);
    parse_antigravity_usage(&run_capture(cmd, Duration::from_secs(30), "agy usage")?)
}

// ---- Muse (muse.ai) の使用量 ----
// 公開 API が無い。設定画面が使う読み取り処理を、Muse アプリ（利用者が別に入れている自作クライアント）の
// Python とログイン情報で呼ぶ。仕組みと理由は muse_usage.py の冒頭を参照。
// Muse アプリのフォルダが設定されているときだけ動く。

const MUSE_SCRIPT: &str = include_str!("muse_usage.py");

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct MuseUsage {
    pub tier: String,
    pub weekly_pct: f64,
    pub weekly_reset: i64,          // epoch ミリ秒。0 = 不明
    pub topup_pct: Option<f64>,     // トップアップ（追加購入分）の使用率
    pub topup_tokens_left: Option<f64>, // トップアップの残りトークン数（設定画面の表示から。2桁ほどの概数）
}

pub fn parse_muse_usage(line: &str) -> Result<MuseUsage, String> {
    let v: Value = serde_json::from_str(line.trim()).map_err(|e| format!("json: {e}"))?;
    if v["ok"].as_bool() != Some(true) {
        return Err(v["error"].as_str().unwrap_or("unknown error").to_string());
    }
    Ok(MuseUsage {
        tier: v["tier"].as_str().unwrap_or("").to_string(),
        weekly_pct: v["weeklyPct"].as_f64().ok_or("no weeklyPct")?.clamp(0.0, 100.0),
        weekly_reset: v["weeklyResetsAt"].as_i64().map(|s| s * 1000).unwrap_or(0),
        topup_pct: v["topupPct"].as_f64().map(|p| p.clamp(0.0, 100.0)),
        topup_tokens_left: v["topupTokensLeft"].as_f64(),
    })
}

fn muse_sensors(u: &MuseUsage) -> Vec<Value> {
    let mut s = vec![json!({
        "id": "Muse|週 使用率|Usage", "name": "週 使用率", "hw": "Muse", "type": "Usage", "unit": "%", "value": u.weekly_pct
    })];
    if u.weekly_reset > 0 {
        s.push(json!({
            "id": "Muse|週 リセット|Reset", "name": "週 リセット", "hw": "Muse", "type": "Reset", "unit": "", "value": u.weekly_reset
        }));
    }
    if let Some(p) = u.topup_pct {
        s.push(json!({
            "id": "Muse|トップアップ使用率|Usage", "name": "トップアップ使用率", "hw": "Muse", "type": "Usage", "unit": "%", "value": p
        }));
    }
    // 億単位の数を桁で読ませないよう、10億（B）単位で出す。設定画面と同じ表し方。
    if let Some(t) = u.topup_tokens_left {
        s.push(json!({
            "id": "Muse|トップアップ残り|Tokens", "name": "トップアップ残り", "hw": "Muse", "type": "Tokens", "unit": "B", "value": t / 1e9
        }));
    }
    s
}

// muse_dir = Muse アプリのフォルダ、action_cache = 呼び出し識別子を覚えておくファイル。
// 識別子の探し直し（muse.ai の更新後）は静的ファイルを間隔を空けて約1,400件読むので、3分ほどかかる。
pub fn fetch_muse_usage(muse_dir: &std::path::Path, action_cache: &std::path::Path) -> Result<MuseUsage, String> {
    let python = muse_dir.join(".venv").join("Scripts").join("python.exe");
    if !python.is_file() {
        return Err(format!("Muse の Python が無い: {}", python.display()));
    }
    let mut cmd = Command::new(python);
    cmd.arg("-I").arg("-c").arg(MUSE_SCRIPT).arg(muse_dir).arg(action_cache);
    cmd.env("PYTHONIOENCODING", "utf-8");
    parse_muse_usage(&run_capture(cmd, Duration::from_secs(420), "muse usage")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_and_picks_highest_scoped() {
        let body = r#"{
            "five_hour": { "utilization": 42.5, "resets_at": "2026-07-20T15:00:00+00:00" },
            "seven_day": { "utilization": 12, "resets_at": "2026-07-25T00:00:00Z" },
            "extra_usage": { "is_enabled": true },
            "limits": [
                { "kind": "weekly_scoped", "percent": 30, "resets_at": "2026-07-25T00:00:00Z",
                  "scope": { "model": { "display_name": "Opus" } } },
                { "kind": "weekly_scoped", "percent": 70, "resets_at": "2026-07-25T00:00:00Z",
                  "scope": { "model": { "display_name": "Fable" } } }
            ]
        }"#;
        let u = parse_claude_usage(body).unwrap();
        assert_eq!(u.session_pct, 42.5);
        assert_eq!(u.weekly_pct, 12.0);
        assert!(u.overage_enabled);
        // 使用率最大(Fable 70)が採用される
        assert_eq!(u.scoped_pct, 70.0);
        assert_eq!(u.scoped_label, "Fable");
        assert!(u.session_reset > 0);
        assert!(u.weekly_reset > 0);
    }

    #[test]
    fn missing_fields_default_to_zero_not_panic() {
        let u = parse_claude_usage("{}").unwrap();
        assert_eq!(u.session_pct, 0.0);
        assert_eq!(u.session_reset, 0);
        assert_eq!(u.scoped_label, "");
        assert!(!u.overage_enabled);
    }

    #[test]
    fn non_object_payload_is_error() {
        assert!(parse_claude_usage("[]").is_err());
        assert!(parse_claude_usage("not json").is_err());
    }

    #[test]
    fn event_json_has_expected_sensor_entries() {
        let u = ClaudeUsage {
            session_pct: 46.0,
            weekly_pct: 66.0,
            scoped_pct: 6.0,
            scoped_label: "Fable".into(),
            ..Default::default()
        };
        let u = ClaudeUsage { session_reset: 1_700_000_000_000, ..u };
        let v: Value = serde_json::from_str(&claude_usage_event_json(&u)).unwrap();
        assert_eq!(v["source"], "usage");
        let sensors = v["sensors"].as_array().unwrap();
        assert_eq!(sensors.len(), 6); // 5h%, 5hリセット, 7d%, 7dリセット, scoped%, scopedリセット
        assert_eq!(sensors[0]["id"], "Claude|5h 使用率|Usage");
        assert_eq!(sensors[0]["hw"], "Claude");
        assert_eq!(sensors[0]["unit"], "%");
        assert_eq!(sensors[0]["value"], 46.0);
        // リセットは type=Reset・エポックmsをそのまま値に
        assert_eq!(sensors[1]["type"], "Reset");
        assert_eq!(sensors[1]["value"], 1_700_000_000_000_i64);
        assert_eq!(sensors[2]["value"], 66.0); // 7d%
        assert_eq!(sensors[4]["name"], "Fable 週枠");
        assert_eq!(sensors[4]["value"], 6.0);
        assert_eq!(sensors[5]["name"], "Fable 週枠リセット");
    }

    #[test]
    fn event_json_omits_scoped_when_absent() {
        let u = ClaudeUsage { scoped_label: String::new(), ..Default::default() };
        let v: Value = serde_json::from_str(&claude_usage_event_json(&u)).unwrap();
        assert_eq!(v["sensors"].as_array().unwrap().len(), 4); // scoped無しなら 5h%/5hリセット/7d%/7dリセット
    }

    #[test]
    fn parses_codex_windows_by_duration() {
        // 5h枠(300分)と7d枠(10080分)が両方ある場合、期間で振り分ける
        let result = json!({ "rateLimits": {
            "primary": { "usedPercent": 23.0, "resetsAt": 1_700_000_000_i64, "windowDurationMins": 300 },
            "secondary": { "usedPercent": 41.0, "resetsAt": 1_700_500_000_i64, "windowDurationMins": 10080 }
        }});
        let u = parse_codex_rate_limits(&result).unwrap();
        assert!(u.has_5h && u.has_7d);
        assert_eq!(u.h5_pct, 23.0);
        assert_eq!(u.h5_reset, 1_700_000_000_000); // 秒→ms
        assert_eq!(u.d7_pct, 41.0);
        assert_eq!(u.d7_reset, 1_700_500_000_000);
    }

    #[test]
    fn codex_single_7d_window_only() {
        // 実機 plus: primary=10080分(7d) の1枠のみ、secondary=null
        let result = json!({ "rateLimits": {
            "primary": { "usedPercent": 1.0, "resetsAt": 1_784_994_943_i64, "windowDurationMins": 10080 },
            "secondary": null
        }});
        let u = parse_codex_rate_limits(&result).unwrap();
        assert!(!u.has_5h);
        assert!(u.has_7d);
        assert_eq!(u.d7_pct, 1.0);
        // codex_sensors は 7d の2件だけ（5hは出さない）
        let s = codex_sensors(&u);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0]["id"], "Codex|7d 使用率|Usage");
        assert_eq!(s[1]["id"], "Codex|7d リセット|Reset");
    }

    // Go プランは 30日（43200分）の1枠だけ（2026-12-10 実測）。7d と呼ばず 30d と呼ぶ。
    #[test]
    fn codex_names_long_window_by_its_length() {
        let result = json!({ "rateLimits": {
            "primary": { "usedPercent": 0, "resetsAt": 1_799_424_575_i64, "windowDurationMins": 43200 },
            "secondary": null
        }});
        let u = parse_codex_rate_limits(&result).unwrap();
        assert_eq!(u.long_label, "30d");
        let s = codex_sensors(&u);
        assert_eq!(s[0]["id"], "Codex|30d 使用率|Usage");
        assert_eq!(s[1]["id"], "Codex|30d リセット|Reset");
        assert_eq!(window_label(10080), "7d");
        assert_eq!(window_label(0), "7d");
    }

    #[test]
    fn codex_none_when_empty() {
        assert!(parse_codex_rate_limits(&json!({})).is_none());
        assert!(parse_codex_rate_limits(&json!({ "rateLimits": {} })).is_none());
    }

    // codex app-server を実起動する実測テスト（このPCに codex 導入済み）。
    // 実行: cargo test real_codex_usage -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_codex_usage() {
        match fetch_codex_usage() {
            Ok(u) => {
                println!(
                    "REAL Codex usage: has5h={} 5h={:.1}%(reset_ms={}) / has7d={} 7d={:.1}%(reset_ms={})",
                    u.has_5h, u.h5_pct, u.h5_reset, u.has_7d, u.d7_pct, u.d7_reset
                );
                println!("EVENT JSON: {}", usage_event_json(None, Some(&u), None, None));
                assert!(u.has_5h || u.has_7d);
            }
            Err(e) => panic!("codex fetch failed: {e}"),
        }
    }

    // 2026-12-10 に実機の `agy usage --json` で取った応答（説明文は短くした）。
    const AGY_USAGE_JSON: &str = r#"{"conversation_id":"","status":"SUCCESS","response":"...","command":{"name":"usage","data":{"description":"...","groups":[
        {"name":"Gemini Models","buckets":[
            {"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.4688991904258728,"reset_time":"2026-12-15T14:43:55Z"},
            {"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0.3826774060726166,"reset_time":"2026-12-09T16:05:11Z"}]},
        {"name":"Claude and GPT models","buckets":[
            {"id":"3p-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":1},
            {"id":"3p-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":1}]}]}}}"#;

    #[test]
    fn antigravity_parses_cli_usage() {
        let u = parse_antigravity_usage(AGY_USAGE_JSON).unwrap();
        assert_eq!(u.buckets.len(), 4);
        let g5 = u.buckets.iter().find(|b| b.id == "gemini-5h").unwrap();
        assert_eq!(g5.name, "Gemini 5h");
        assert!((g5.used_pct - 61.73).abs() < 0.01); // 残り 38.27% → 使用 61.73%
        assert!(g5.reset_ms > 0);
        let cw = u.buckets.iter().find(|b| b.id == "3p-weekly").unwrap();
        assert_eq!(cw.name, "Claude/GPT 週");
        assert_eq!(cw.used_pct, 0.0);
        assert_eq!(cw.reset_ms, 0); // 使っていない枠はリセット時刻が無い
    }

    // リセット時刻の無い枠はリセットのセンサーを出さない。ID は表示名ではなく枠の id で作る。
    #[test]
    fn antigravity_sensors_use_bucket_ids() {
        let s = antigravity_sensors(&parse_antigravity_usage(AGY_USAGE_JSON).unwrap());
        assert_eq!(s.len(), 6); // 使用率 4 + リセット 2（Gemini の2枠だけ）
        assert!(s.iter().any(|x| x["id"] == "Antigravity|gemini-5h|Usage" && x["name"] == "Gemini 5h 使用率"));
        assert!(s.iter().any(|x| x["id"] == "Antigravity|gemini-weekly|Reset" && x["type"] == "Reset"));
        assert!(!s.iter().any(|x| x["id"] == "Antigravity|3p-5h|Reset"));
    }

    // ログインしていない等で SUCCESS 以外が返ったら、空の値ではなくエラーにする。
    #[test]
    fn antigravity_rejects_non_success() {
        let e = parse_antigravity_usage(r#"{"status":"ERROR","response":"You are not logged into Antigravity"}"#).unwrap_err();
        assert!(e.contains("not logged"));
        assert!(parse_antigravity_usage("not json").is_err());
    }

    #[test]
    fn muse_parses_helper_output() {
        let u = parse_muse_usage(r#"{"ok": true, "tier": "Power", "weeklyPct": 3, "weeklyResetsAt": 1797268888, "topupPct": 20.9067625, "topupTokensLeft": 5500000000.0}"#).unwrap();
        assert_eq!(u.tier, "Power");
        assert_eq!(u.weekly_pct, 3.0);
        assert_eq!(u.weekly_reset, 1_797_268_888_000); // 秒 → ミリ秒
        let s = muse_sensors(&u);
        assert_eq!(s.len(), 4);
        assert_eq!(s[0]["id"], "Muse|週 使用率|Usage");
        assert_eq!(s[3]["id"], "Muse|トップアップ残り|Tokens");
        assert_eq!(s[3]["value"], 5.5); // 10億単位
        assert_eq!(s[1]["value"], 1_797_268_888_000i64);
        assert!((s[2]["value"].as_f64().unwrap() - 20.91).abs() < 0.01);
    }

    #[test]
    fn muse_reports_helper_errors() {
        let e = parse_muse_usage(r#"{"ok": false, "error": "fetchSubscriptionAction returned no subscription"}"#).unwrap_err();
        assert!(e.contains("no subscription"));
        assert!(parse_muse_usage("").is_err());
    }

    // 実機の agy を呼ぶ実測テスト。実行: cargo test real_antigravity_usage -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_antigravity_usage() {
        let u = fetch_antigravity_usage().expect("agy usage");
        for b in &u.buckets {
            println!("  {} ({}) used={:.1}% reset_ms={}", b.name, b.id, b.used_pct, b.reset_ms);
        }
        assert!(!u.buckets.is_empty());
    }

    // 実エンドポイントを叩く実測テスト（このPCの実トークンを使用）。
    // 通常は無視。実行: cargo test real_claude_usage -- --ignored --nocapture
    // 秘密のトークンは出力しない。数値のみ表示する。
    #[test]
    #[ignore]
    fn real_claude_usage() {
        match fetch_claude_usage() {
            Ok(u) => {
                println!(
                    "REAL Claude usage: 5h={:.1}% (reset_ms={}) 7d={:.1}% (reset_ms={}) scoped=[{}] {:.1}% overage={}",
                    u.session_pct, u.session_reset, u.weekly_pct, u.weekly_reset, u.scoped_label, u.scoped_pct, u.overage_enabled
                );
                println!("EVENT JSON (フロントへ流れる実ペイロード): {}", claude_usage_event_json(&u));
                assert!((0.0..=100.0).contains(&u.session_pct));
                assert!((0.0..=100.0).contains(&u.weekly_pct));
            }
            Err(e) => panic!("fetch failed: {e}"),
        }
    }
}
