//! How much of their plans the coding assistants have used, and below that the tokens: read from the records they keep
//! on this computer, only after the user switched it on, and shown in the frame of the screen.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_agent::hooks::StatusLine;
use ol_core::window::Edge;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ModuleId, Router};
use ol_spend::limits::{on_day, since, until, Standing};
use ol_spend::{Book, Limits, Row, Source};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

const KEY: &str = "spend";
/// The last figures of Claude's plan that its status line told.
const CLAUDE: &str = "spend_claude";
const PERIODS: [i64; 3] = [1, 7, 30];
/// Dollars a day that can be chosen; nothing means no budget.
const BUDGETS: [f64; 12] = [0.0, 5.0, 10.0, 20.0, 30.0, 50.0, 80.0, 120.0, 200.0, 300.0, 500.0, 1000.0];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Prefs {
    on: bool,
    alerts: bool,
    edge: Edge,
    /// Where on the edge, as a share of the usable height.
    height: f64,
    period: usize,
    /// On the rings: the plans, money or tokens.
    show: usize,
    budget: f64,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { alerts: true, on: cfg!(windows), edge: Edge::Right, height: 0.5, period: 0, show: 0, budget: 0.0 }
    }
}
impl Prefs {
    fn days(&self) -> i64 {
        PERIODS[self.period.min(2)]
    }
}

#[derive(Default)]
pub struct Spend {
    history: Mutex<[Option<Limits>; 2]>,
    book: Mutex<Book>,
    #[cfg(windows)]
    codex: Mutex<Codex>,
    gemini: Mutex<Option<(i64, [Option<f64>; 2])>>,
    #[cfg(windows)]
    watching: std::sync::atomic::AtomicBool,
}

fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn change(app: &App, f: impl FnOnce(&mut Prefs)) -> AppResult<Prefs> {
    let mut p = load(app);
    f(&mut p);
    p.period = p.period.min(2);
    p.show = p.show.min(2);
    p.height = if p.height.is_finite() { p.height.clamp(0.0, 1.0) } else { 0.5 };
    p.budget = if p.budget.is_finite() { p.budget.clamp(0.0, 100_000.0) } else { 0.0 };
    let text = serde_json::to_string(&p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
    app.store().set_setting(KEY, &text)?;
    Ok(p)
}

#[cfg(any(windows, target_os = "macos", test))]
fn money(v: f64) -> String {
    if v >= 1000.0 {
        let n = v.round() as u64;
        format!("${},{:03}", n / 1000, n % 1000)
    } else if v >= 100.0 {
        format!("${v:.0}")
    } else {
        format!("${v:.2}")
    }
}
#[cfg(any(windows, target_os = "macos", test))]
fn count(n: u64) -> String {
    let v = n as f64;
    if v >= 1e9 {
        format!("{:.0}억", v / 1e8)
    } else if v >= 1e8 {
        format!("{:.1}억", v / 1e8)
    } else if v >= 1e4 {
        format!("{:.0}만", v / 1e4)
    } else {
        n.to_string()
    }
}

/// Everything the shape and the page show, worked out once.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(flatten)]
    row: Row,
    claude: bool,
    /// Part of the budget, or without one of all tokens.
    share: f64,
}

fn lines(rows: Vec<Row>, p: &Prefs) -> Vec<Line> {
    let all: u64 = rows.iter().map(|r| r.tokens).sum();
    let budget = p.budget * p.days() as f64;
    rows.into_iter()
        .map(|row| {
            let share = match row.cost {
                Some(cost) if budget > 0.0 => cost / budget,
                _ => row.tokens as f64 / all.max(1) as f64,
            };
            Line { claude: row.model.starts_with("claude"), row, share }
        })
        .collect()
}

/// One window of a plan in words.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Window {
    name: &'static str,
    /// Percent.
    used: f64,
    reset: String,
}
/// How far the plan of one assistant is used.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Plan {
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agy_tokens: Option<u64>,
    id: &'static str,
    name: &'static str,
    /// The five hours and the week. `None` is not known, and nothing is guessed.
    windows: [Option<Window>; 2],
    /// How old the figures are, when they are not of the last minutes.
    age: Option<String>,
    /// How to get figures, when there are none.
    hint: Option<&'static str>,
    /// The same for the page, which has a button for it. A connection that is missing is told even while there still
    /// are figures of before: there will be no new ones.
    state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    action: Option<&'static str>,
}
/// What it takes to get figures.
struct Need {
    state: &'static str,
    hint: &'static str,
}

fn plan(id: &'static str, s: [Option<Standing>; 2], need: Need, now: i64, offset: i32) -> Plan {
    let window = |i: usize| {
        let s = s[i]?;
        // A reset is not a new Claude status-line report, even if no local use was seen.
        if id == "claude" && s.over {
            return None;
        }
        let reset = match (s.over, s.resets_at) {
            (true, _) => "사용량이 초기화되었습니다.".into(),
            (false, None) => String::new(),
            (false, Some(t)) if i == 0 => until(t - now),
            (false, Some(t)) => on_day(t, offset),
        };
        Some(Window { name: ["5시간", "주간"][i], used: s.used, reset })
    };
    let windows = [window(0), window(1)];
    let none = windows.iter().all(Option::is_none);
    Plan {
        tokens: None,
        agy_tokens: None,
        id,
        name: if id == "claude" { "Claude" } else { "Codex" },
        age: s.iter().flatten().filter_map(|s| s.age).max().map(since),
        hint: none.then_some(need.hint),
        state: (none || need.state == "connect").then_some(need.state),
        action: None,
        windows,
    }
}

/// What is missing for the figures of Claude: its records only tell when a limit is used up. A line break where it reads
/// well: the narrow shape would break inside a word.
fn claude_needs(line: StatusLine) -> Need {
    match line {
        StatusLine::None => Need {
            state: "connect",
            hint: if cfg!(windows) {
                "사용량을 확인하면 한도가 조금 줄어듭니다."
            } else {
                "설정에서 연결하세요."
            },
        },
        StatusLine::Ours => Need {
            state: "wait",
            hint: if cfg!(windows) {
                "사용량을 확인하면 한도가 조금 줄어듭니다."
            } else {
                "Claude Code에서 한 번 대화하세요."
            },
        },
        StatusLine::Theirs => Need {
            state: "theirs",
            hint: "Claude Code에서 다른 상태 표시줄을 사용하고 있어\n사용량을 확인할 수 없습니다.",
        },
    }
}
#[cfg(any(not(windows), test))]
const CODEX_NEEDS: Need = Need { state: "use", hint: "Codex를 사용하면 표시됩니다." };

#[cfg(windows)]
#[derive(Default)]
struct Codex {
    limits: Limits,
    attempted: Option<std::time::Instant>,
    busy: bool,
    failure: Option<crate::codex_win::Failure>,
}

#[cfg(windows)]
fn visible(app: &AppHandle) -> bool {
    let state = app.state::<Arc<App>>();
    !state.demo
        && active(load(&state).on, state.is_enabled(ModuleId::Agent), state.is_paused())
        && ["meter", "main", "slide"].iter().any(|label| {
            app.get_webview_window(label)
                .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
        })
}

#[cfg(windows)]
fn codex_plan(app: &AppHandle, records: Limits, now: i64, offset: i32, retry: bool) -> Plan {
    use crate::codex_win::Failure;
    let spend = app.state::<Spend>();
    let shown = visible(app);
    let alerts = load(&app.state::<Arc<App>>()).alerts;
    let mut cache = spend.codex.lock().unwrap_or_else(PoisonError::into_inner);
    let limits = records.newest(cache.limits);
    let expired = [limits.five, limits.week]
        .into_iter()
        .flatten()
        .filter_map(|w| w.resets_at.filter(|&end| w.used > 60. && w.at < end && end <= now))
        .max();
    let due = cache.attempted.is_none_or(|t| t.elapsed().as_secs() >= 600);
    let check =
        alerts && expired.is_some_and(|end| cache.attempted.is_none_or(|t| t.elapsed().as_secs() > (now - end) as u64));
    let stale = check || stale_codex(limits, now);
    if shown && !cache.busy && stale && (due || retry || check) {
        cache.busy = true;
        cache.attempted = Some(std::time::Instant::now());
        let h = app.clone();
        std::thread::spawn(move || {
            let result = if visible(&h) { crate::codex_win::read() } else { Err(Failure::Retry) };
            let spend = h.state::<Spend>();
            let mut cache = spend.codex.lock().unwrap_or_else(PoisonError::into_inner);
            cache.busy = false;
            let state = h.state::<Arc<App>>();
            if !active(load(&state).on, state.is_enabled(ModuleId::Agent), state.is_paused()) {
                return;
            }
            cache.failure = result.err();
            if let Ok(news) = result {
                cache.limits = news;
            }
            drop(cache);
            shape::paint(&h);
            state.bus.publish("spend.changed", None, json!({}));
        });
    }
    let hint = if cache.busy {
        "사용량을 확인하고 있습니다."
    } else {
        match cache.failure {
            Some(Failure::Missing) => "Codex가 없습니다. 공식 설치 안내를 확인하세요.",
            Some(Failure::Login) => "Codex에 로그인하세요.",
            Some(Failure::Retry) => "사용량을 확인하지 못했습니다. 설정에서 사용량 보기를 누르세요.",
            None => "사용량을 확인하고 있습니다.",
        }
    };
    let busy = cache.busy;
    let failure = cache.failure;
    drop(cache);
    observe(app, 0, limits, now);
    let mut result = plan("codex", limits.standing(now, None), Need { state: "use", hint }, now, offset);
    if stale && (busy || failure.is_some()) {
        result.hint = Some(hint);
        result.state = Some("use");
        if !busy {
            result.action = Some(match failure {
                Some(Failure::Missing) => "install",
                Some(Failure::Login) => "login",
                _ => "retry",
            });
        }
    }
    result
}

#[cfg(windows)]
fn stale_codex(limits: Limits, now: i64) -> bool {
    [limits.five, limits.week].into_iter().flatten().all(|w| w.at < now - 600)
}

#[cfg(windows)]
#[test]
fn spend_codex_freshness() {
    let mut limits = Limits::default();
    assert!(stale_codex(limits, 1000));
    limits.week = Some(ol_spend::limits::Window { used: 22.0, resets_at: Some(2000), at: 400 });
    assert!(!stale_codex(limits, 1000));
    assert!(stale_codex(limits, 1001));
}

/// Figures from the status line of Claude Code. Kept only while the display is on.
#[cfg(any(windows, unix))]
pub fn hear(app: &AppHandle, news: Limits) {
    let state = app.state::<Arc<App>>();
    if !load(&state).on || news.is_empty() {
        return;
    }
    let old = told(&state);
    // An earlier status line is not proof of an early reset. The existing merge keeps
    // the high figure for the same period, so compare the incoming sample before that merge.
    observe(app, 1, news, crate::focus::unix());
    let new = old.hear(news);
    // The status line is drawn for every answer; the same figures again only say that they still hold.
    let at = |l: &Limits| l.five.iter().chain(&l.week).map(|w| w.at).max().unwrap_or(0);
    if new == old || (new.same_figures(&old) && at(&new) - at(&old) < 60) {
        return;
    }
    if serde_json::to_string(&new).map(|t| state.store().set_setting(CLAUDE, &t)).is_ok() {
        #[cfg(any(windows, target_os = "macos"))]
        shape::paint(app);
        state.bus.publish("spend.changed", None, json!({}));
    }
}
fn told(app: &App) -> Limits {
    app.store().setting(CLAUDE).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Reads what is new in the records and works out the plans and the lines. Waits on the disk, so never on the main thread.
fn count_up(app: &AppHandle, p: &Prefs) -> AppResult<(Vec<Plan>, Vec<Line>)> {
    let state = app.state::<Arc<App>>();
    let home = app.path().home_dir().map_err(|_| AppError::internal("홈 폴더를 찾지 못했습니다."))?;
    // A test reads made-up records, never those of the person at this computer.
    #[cfg(feature = "selftest")]
    let home = std::env::var_os("OL_FIND_HOME").map_or(home, std::path::PathBuf::from);
    let now = crate::focus::unix();
    let offset = state.platform.local_offset(now);
    let roots = [(Source::Claude, home.join(".claude/projects")), (Source::Codex, home.join(".codex/sessions"))];
    let spend = app.state::<Spend>();
    let mut book = spend.book.lock().unwrap_or_else(PoisonError::into_inner);
    book.refresh(&roots, now, &|| state.is_paused());
    let figures = told(&state).newest(book.claude_refused());
    let claude = figures.standing(now, book.claude_used_at());
    let records = book.codex_limits();
    let report = book.report(p.days(), now, offset);
    drop(book);
    observe(app, 1, figures, now);
    #[cfg(target_os = "macos")]
    observe(app, 0, records, now);
    #[cfg(windows)]
    let codex = codex_plan(app, records, now, offset, false);
    #[cfg(not(windows))]
    let codex = plan("codex", records.standing(now, None), CODEX_NEEDS, now, offset);
    let plans = vec![codex, plan("claude", claude, claude_needs(crate::progress::status_line(app)), now, offset)];
    #[cfg(any(windows, target_os = "macos"))]
    let plans = {
        let mut cards = plans;
        let shift = i64::from(offset) * 60;
        let since = ((now + shift).div_euclid(86400) + 1 - p.days()) * 86400 - shift;
        let tokens = if state.demo || state.is_paused() { None } else { ol_spend::gemini::total(&home, since) };
        let local = if state.demo || state.is_paused() { None } else { ol_spend::gemini::antigravity(&home, since) };
        let installed = !state.demo && agy().is_some();
        #[cfg(target_os = "macos")]
        let (action, hint) = (
            if installed { "refresh" } else { "unavailable" },
            Some(if installed { "Antigravity CLI · agy usage" } else { "Antigravity CLI가 필요합니다." }),
        );
        #[cfg(windows)]
        let (action, hint) = if installed {
            ("refresh", Some("Antigravity CLI · agy login"))
        } else {
            ("geminiinstall", Some("Google Antigravity CLI · Windows PowerShell"))
        };
        let mut windows = [None, None];
        if installed && !state.demo && !state.is_paused() {
            if let Some((_, values)) = spend
                .gemini
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .filter(|(at, _)| (0..300).contains(&(now - at)))
            {
                windows = std::array::from_fn(|i| {
                    values[i].map(|used| Window { name: ["5시간", "주간"][i], used, reset: String::new() })
                });
            }
        }
        cards.push(Plan {
            id: "gemini",
            name: "Gemini",
            agy_tokens: local,
            tokens,
            hint: if windows.iter().any(Option::is_some) { Some("Antigravity CLI") } else { hint },
            windows,
            age: None,
            state: None,
            action: Some(action),
        });
        cards
    };
    Ok((plans, lines(report, p)))
}

#[cfg(any(windows, target_os = "macos"))]
mod shape {
    use super::*;
    use crate::native::meter::{self, Bar, MeterEvent, Ring, Says, Sheet};
    use crate::native::on_main;

    /// Ours, not the brands': warm for Claude, cool for GPT, more for whatever comes after.
    const WARM: [[f64; 3]; 2] = [[0.95, 0.47, 0.46], [0.96, 0.70, 0.35]];
    const COOL: [[f64; 3]; 2] = [[0.64, 0.55, 0.95], [0.36, 0.89, 0.70]];

    #[cfg(not(windows))]
    const APPS: [&str; 2] = ["com.openai.codex", "com.anthropic.claudefordesktop"];
    #[cfg(windows)]
    const APPS: [&str; 2] = ["OpenAI.Codex_2p2nqsd0c76g0!App", "Claude_pzs8sxrjxfjjc!Claude"];

    fn plans(plans: &[Plan]) -> Vec<meter::Plan> {
        plans
            .iter()
            .map(|p| meter::Plan {
                name: p.name.into(),
                #[cfg(target_os = "macos")]
                bars: p
                    .windows
                    .iter()
                    .enumerate()
                    .map(|(i, w)| Bar {
                        name: ["5시간", "주간"][i],
                        share: w.as_ref().map_or(0., |w| w.used / 100.),
                        value: w.as_ref().map_or_else(|| "–".into(), |w| format!("{:.0}%", w.used)),
                        reset: w.as_ref().map_or_else(String::new, |w| w.reset.clone()),
                    })
                    .collect(),
                #[cfg(windows)]
                bars: p
                    .windows
                    .iter()
                    .flatten()
                    .map(|w| Bar {
                        name: w.name,
                        share: w.used / 100.0,
                        value: format!("{:.0}%", w.used),
                        reset: w.reset.clone(),
                    })
                    .collect(),
                #[cfg(windows)]
                probe: p.id == "claude" && matches!(p.state, Some("wait" | "connect" | "theirs")),
                note: p.hint.map(Into::into).or_else(|| p.age.clone()).unwrap_or_default(),
                color: match p.id {
                    "claude" => WARM[0],
                    "gemini" => COOL[0],
                    _ => COOL[1],
                },
            })
            .collect()
    }
    /// One ring for each assistant: the five hours, and around it the week.
    fn plan_rings(all: &[Plan]) -> Vec<Ring> {
        let percent = |w: &Window| format!("{:.0}%", w.used);
        plans(all)
            .into_iter()
            .zip(all)
            .map(|(says, p)| {
                if p.id == "gemini" && p.windows[0].is_none() {
                    if let Some(week) = &p.windows[1] {
                        return Ring {
                            name: p.name.into(),
                            share: week.used / 100.,
                            label: format!("주간 {}", percent(week)),
                            second: None,
                            color: says.color,
                            says: Says::Plan(says),
                            app: None,
                        };
                    }
                    // Token counts have no known denominator. Show the value without a percentage.
                    return Ring {
                        name: p.name.into(),
                        share: 0.,
                        label: p.agy_tokens.or(p.tokens).map_or_else(|| "–".into(), count),
                        second: None,
                        color: says.color,
                        app: None,
                        says: Says::Plan(meter::Plan {
                            note: p
                                .agy_tokens
                                .map(|n| format!("{n} 토큰 · Antigravity CLI"))
                                .or_else(|| p.tokens.map(|n| format!("{n} 토큰 · Gemini CLI")))
                                .unwrap_or(says.note),
                            ..says
                        }),
                    };
                }
                let [five, week] = &p.windows;
                Ring {
                    name: p.name.into(),
                    share: five.as_ref().map_or(0.0, |w| w.used / 100.0),
                    label: five.as_ref().map_or_else(|| "–".into(), percent),
                    second: week.as_ref().map(|w| (w.used / 100.0, format!("주간 {}", percent(w)))),
                    color: says.color,
                    says: Says::Plan(says),
                    app: (p.id != "gemini").then(|| APPS[usize::from(p.id == "claude")].into()),
                }
            })
            .collect()
    }

    pub fn rings(all: &[Plan], lines: &[Line], p: &Prefs) -> Vec<Ring> {
        if p.show == 0 {
            return plan_rings(all);
        }
        let (mut warm, mut cool) = (0, 0);
        let budget = p.budget * p.days() as f64;
        // What rounds to nothing gets no ring, unless there is nothing else.
        let worth = |l: &&Line| l.share >= 0.005 || lines.len() == 1;
        let mut out: Vec<Ring> = lines
            .iter()
            .filter(worth)
            .take(4)
            .map(|l| {
                let n = if l.claude { &mut warm } else { &mut cool };
                let color = if l.claude { WARM[*n % 2] } else { COOL[*n % 2] };
                *n += 1;
                let tokens = (count(l.row.tokens), "토큰".to_owned());
                let first = l.row.cost.map_or_else(|| tokens.clone(), |c| (money(c), "사용 금액".into()));
                let second = match l.row.cost {
                    Some(c) if budget > 0.0 && c > budget => (money(c - budget), "초과 금액".into()),
                    Some(c) if budget > 0.0 => (money(budget - c), "남은 예산".into()),
                    Some(_) => tokens,
                    None => (format!("{:.0}%", l.share * 100.0), "비중".into()),
                };
                let label = match (p.show, l.row.cost) {
                    (1, Some(c)) => money(c),
                    _ => count(l.row.tokens),
                };
                Ring {
                    name: l.row.name.clone(),
                    share: l.share,
                    label,
                    second: None,
                    says: Says::Figures([first, second]),
                    color,
                    app: Some(APPS[usize::from(l.claude)].into()),
                }
            })
            .collect();
        if out.is_empty() {
            out.push(Ring {
                name: [
                    "오늘은 사용 기록이 없습니다.",
                    "지난 7일간 사용 기록이 없습니다.",
                    "지난 30일간 사용 기록이 없습니다.",
                ][p.period.min(2)]
                .into(),
                share: 0.0,
                label: "0".into(),
                second: None,
                says: Says::Figures([("$0".into(), "사용 금액".into()), ("0".into(), "토큰".into())]),
                color: WARM[0],
                app: None,
            });
        }
        out
    }
    fn sheet(all: &[Plan], lines: &[Line], p: &Prefs) -> Sheet {
        let cost: f64 = lines.iter().filter_map(|l| l.row.cost).sum();
        Sheet {
            plans: plans(all),
            period: p.period,
            show: p.show,
            rows: lines
                .iter()
                .take(6)
                .map(|l| {
                    [l.row.name.clone(), count(l.row.tokens), l.row.cost.map_or_else(|| "알 수 없음".into(), money)]
                })
                .collect(),
            total: [count(lines.iter().map(|l| l.row.tokens).sum()), money(cost)],
            budget: if p.budget > 0.0 { format!("${:.0}", p.budget) } else { "없음".into() },
            note: "API 요금으로 계산한 값이며 구독료와 다릅니다.".into(),
        }
    }

    /// Fresh numbers onto the shape. Returns at once.
    pub fn paint(app: &AppHandle) {
        let app = app.clone();
        std::thread::spawn(move || {
            let state = app.state::<Arc<App>>();
            let p = load(&state);
            if !active(p.on, state.is_enabled(ModuleId::Agent), state.is_paused()) {
                return;
            }
            match count_up(&app, &p) {
                Ok((plans, l)) => {
                    let (r, s) = (rings(&plans, &l, &p), sheet(&plans, &l, &p));
                    let _ = on_main(move |m| meter::update(m, r, s));
                }
                Err(e) => eprintln!("usage failed: {}", e.message),
            }
        });
    }

    fn on_event(app: &AppHandle, e: MeterEvent) {
        let app = app.clone();
        // Settings are written and files are read away from the main thread.
        std::thread::spawn(move || {
            let state = app.state::<Arc<App>>().inner().clone();
            let next = |p: &mut Prefs, by: i32| {
                let at = BUDGETS.iter().rposition(|b| *b <= p.budget).unwrap_or(0);
                p.budget = BUDGETS[at.saturating_add_signed(by as isize).min(BUDGETS.len() - 1)];
            };
            let done = match e {
                MeterEvent::Opened => Ok(load(&state)),
                MeterEvent::Period(n) => change(&state, |p| p.period = n),
                MeterEvent::Show(n) => change(&state, |p| p.show = n),
                MeterEvent::Budget(by) => change(&state, |p| next(p, by)),
                // The shape is there already; only the settings and the page have to know.
                MeterEvent::Placed(edge, height) => change(&state, |p| (p.edge, p.height) = (edge, height)),
                MeterEvent::Moved(edge) => {
                    let _ = change(&state, |p| p.edge = edge);
                    let _ = super::refresh(&app);
                    state.bus.publish("spend.changed", None, json!({}));
                    return;
                }
            };
            if done.is_ok() {
                if e != MeterEvent::Opened {
                    state.bus.publish("spend.changed", None, json!({}));
                }
                paint(&app);
            }
        });
    }

    pub fn show(app: &AppHandle, p: &Prefs) -> AppResult<()> {
        let displays = app.state::<Arc<App>>().platform.list_displays()?;
        let main =
            displays.iter().find(|d| d.primary).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        let (area, at, reduce) = (main.work_area, (p.edge, p.height), crate::slide::reduce_motion(app));
        let h = app.clone();
        let lit = crate::slide::coloured(app);
        on_main(move |m| meter::show(m, area, at, reduce, lit, Arc::new(move |e| on_event(&h, e))))?;
        #[cfg(windows)]
        watch(app);
        paint(app);
        Ok(())
    }
    pub fn hide() -> AppResult<()> {
        on_main(meter::hide)
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn active(on: bool, enabled: bool, paused: bool) -> bool {
    on && enabled && !paused
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn only_read_while_active() {
    assert!(active(true, true, false));
    assert!(!active(true, false, false));
    assert!(!active(true, true, true));
    assert!(!active(false, true, false));
}
#[cfg(any(windows, target_os = "macos"))]
pub fn style(app: &AppHandle) {
    let reduce = crate::slide::reduce_motion(app);
    let lit = crate::slide::coloured(app);
    let _ = crate::native::on_main(move |m| crate::native::meter::style(m, reduce, lit));
}
/// Shows or hides the dot as the settings, the module and pause want it.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let state = app.state::<Arc<App>>();
        let p = load(&state);
        if active(p.on, state.is_enabled(ModuleId::Agent), state.is_paused()) {
            shape::show(app, &p)
        } else {
            shape::hide()
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
        Ok(())
    }
}

#[cfg(windows)]
mod probe;

fn reset_seen(old: ol_spend::limits::Window, new: ol_spend::limits::Window, now: i64, claude: bool) -> bool {
    if !old.used.is_finite() || !new.used.is_finite() || old.used <= 60.0 || old.at > new.at || now < new.at {
        return false;
    }
    let crossed = old.resets_at.is_some_and(|end| old.at < end && end <= now && (claude || new.at >= end));
    let early = new.at > old.at && new.used <= 20.0 && old.used - new.used >= 50.0;
    crossed || early
}

#[cfg(any(windows, target_os = "macos"))]
fn observe(app: &AppHandle, index: usize, limits: Limits, now: i64) {
    let state = app.state::<Arc<App>>();
    let prefs = load(&state);
    if state.demo || !active(prefs.on, state.is_enabled(ModuleId::Agent), state.is_paused()) {
        return;
    }
    let spend = app.state::<Spend>();
    let mut history = spend.history.lock().unwrap_or_else(PoisonError::into_inner);
    let prev = history[index].unwrap_or_default();
    let mut next = prev.newest(limits);
    let mut names = Vec::new();
    for (before, after, name) in [(prev.five, &mut next.five, "5시간"), (prev.week, &mut next.week, "주간")] {
        let (Some(old), Some(fresh)) = (before, *after) else { continue };
        if reset_seen(old, fresh, now, index == 1) {
            if fresh.at == old.at {
                // Consume a scheduled Claude reset even while the status line is silent.
                *after = Some(ol_spend::limits::Window { used: 0., at: now, resets_at: None });
            }
            names.push(name);
        }
    }
    history[index] = Some(next);
    drop(history);
    #[cfg(target_os = "macos")]
    if prefs.alerts && !names.is_empty() && !state.platform.is_locked() {
        let assistant = if index == 0 { "Codex" } else { "Claude" };
        crate::alarm::say(
            app,
            crate::alarm::Note {
                about: crate::alarm::About::Usage,
                title: format!("{assistant} 사용량"),
                text: format!("{} 사용량이 초기화되었습니다.", names.join(" 및 ")),
                buttons: Vec::new(),
                hold: Some(4.5),
                page: "progress",
            },
        );
    }
    #[cfg(windows)]
    if prefs.alerts && !names.is_empty() && crate::meter::can_notify(app) {
        state.bus.publish(
            "meter.changed",
            None,
            json!({ "reset": names, "assistant": (if index == 0 { "Codex" } else { "Claude" }) }),
        );
    }
}

#[test]
fn resets_require_high_usage_and_confirmation() {
    use ol_spend::limits::Window;
    let old = Window { used: 61., resets_at: Some(1000), at: 800 };
    assert!(!reset_seen(old, old, 999, true));
    assert!(reset_seen(old, old, 1000, true));
    assert!(!reset_seen(old, old, 1000, false));
    assert!(!reset_seen(old, Window { at: 700, used: 0., ..old }, 1000, false));
    assert!(!reset_seen(old, Window { at: 900, used: 0., ..old }, 899, true));
    assert!(reset_seen(old, Window { at: 1001, ..old }, 1001, false));
    let early = Window { at: 900, used: 3., ..old };
    assert!(reset_seen(old, early, 900, false));
    assert!(!reset_seen(early, early, 901, false));
    assert!(!reset_seen(old, Window { used: f64::NAN, ..early }, 1000, false));
    assert!(!reset_seen(Window { used: 60., ..old }, early, 900, false));
    assert!(!reset_seen(old, Window { used: 55., ..early }, 900, true));
}

#[cfg(windows)]
fn agy() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("agy/bin/agy.exe"))
        .filter(|p| p.is_file())
        .or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join("agy.exe"))
                .find(|exe| exe.is_file())
        })
}

#[cfg(target_os = "macos")]
fn agy() -> Option<std::path::PathBuf> {
    // Finder launches with a minimal PATH. Never search the working directory.
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    [
        home.join(".local/bin/agy"),
        home.join(".agy/bin/agy"),
        "/opt/homebrew/bin/agy".into(),
        "/usr/local/bin/agy".into(),
    ]
    .into_iter()
    .find(|p| p.is_absolute() && p.is_file())
}

#[cfg(any(windows, target_os = "macos"))]
fn usage() -> Result<[Option<f64>; 2], &'static str> {
    use std::{
        io::Read,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let exe = agy().ok_or("Antigravity CLI 설치 경로를 확인해 주세요.")?;
    let mut command = Command::new(&exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .current_dir(exe.parent().ok_or("agy.exe 경로를 확인해 주세요.")?)
        .arg("usage")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| if cfg!(windows) { "agy.exe를 열지 못했습니다." } else { "agy를 열지 못했습니다." })?;
    let pipe = child.stdout.take().ok_or("agy usage 출력을 열지 못했습니다.")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(262144).read_to_end(&mut bytes).ok()?;
        Some(ol_spend::gemini::quota(&bytes))
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(code)) if code.success() => {
                return reader
                    .join()
                    .ok()
                    .flatten()
                    .filter(|q| q.iter().any(Option::is_some))
                    .ok_or("agy usage에서 Gemini 한도 형식을 확인할 수 없습니다.")
            }
            Ok(Some(_)) => return Err("agy login으로 로그인한 뒤 한도를 다시 확인해 주세요."),
            Ok(None) if start.elapsed() < Duration::from_secs(8) => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("agy usage가 응답하지 않았습니다.");
            }
        }
    }
}

#[cfg(windows)]
fn watch(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    if app.state::<Spend>().watching.swap(true, Ordering::AcqRel) {
        return;
    }
    let h = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        if !visible(&h) {
            *h.state::<Spend>().history.lock().unwrap_or_else(PoisonError::into_inner) = [None; 2];
            h.state::<Spend>().watching.store(false, Ordering::Release);
            break;
        }
        shape::paint(&h);
    });
}
pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Agent), ..s };
    let h = handle.clone();
    #[cfg(target_os = "macos")]
    {
        let app = handle.clone();
        r.register(on(write("spend.probe")), move |_, args| {
            if args != json!({"codex":"geminirefresh"}) {
                return Err(AppError::invalid("Gemini 한도만 직접 확인할 수 있습니다."));
            }
            let state = app.state::<Arc<App>>();
            if state.demo || !active(load(&state).on, state.is_enabled(ModuleId::Agent), state.is_paused()) {
                return Err(AppError::invalid("사용량을 먼저 켜 주세요."));
            }
            let result = usage();
            *app.state::<Spend>().gemini.lock().unwrap_or_else(PoisonError::into_inner) =
                result.ok().map(|values| (crate::focus::unix(), values));
            shape::paint(&app);
            Ok(json!(result.map_or_else(|why| why, |_| "한도를 확인했습니다.")))
        });
    }
    #[cfg(windows)]
    {
        let app = handle.clone();
        r.register(on(write("spend.probe")), move |_, args| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Probe {
                #[serde(default)]
                codex: CodexAction,
            }
            #[derive(Default, Deserialize)]
            #[serde(rename_all = "lowercase")]
            enum CodexAction {
                #[default]
                #[serde(skip)]
                Claude,
                Retry,
                Install,
                Login,
                ClaudeInstall,
                GeminiInstall,
                GeminiRefresh,
                GeminiUsage,
                ClaudeUsage,
                CodexUsage,
            }
            match parse_args::<Probe>(args)?.codex {
                CodexAction::GeminiRefresh => {
                    let state = app.state::<Arc<App>>();
                    if state.demo || !active(load(&state).on, state.is_enabled(ModuleId::Agent), state.is_paused()) {
                        return Err(AppError::invalid("사용량을 먼저 켜 주세요."));
                    }
                    let result = usage();
                    *app.state::<Spend>().gemini.lock().unwrap_or_else(PoisonError::into_inner) =
                        result.ok().map(|values| (crate::focus::unix(), values));
                    Ok(json!(result.map_or_else(|why| why, |_| "한도를 확인했습니다.")))
                }
                CodexAction::Claude => Ok(json!(probe::start(&app)?)),
                CodexAction::Install => {
                    app.state::<Arc<App>>().platform.open_url("https://developers.openai.com/codex/cli/")?;
                    Ok(json!("Codex 공식 설치 안내를 열었습니다."))
                }
                CodexAction::Login => {
                    crate::codex_win::login()?;
                    Ok(json!("로그인 창을 열었습니다."))
                }
                action @ (CodexAction::ClaudeInstall
                | CodexAction::GeminiInstall
                | CodexAction::ClaudeUsage
                | CodexAction::CodexUsage
                | CodexAction::GeminiUsage) => {
                    let url = match action {
                        CodexAction::ClaudeInstall => "https://code.claude.com/docs/en/setup",
                        CodexAction::GeminiInstall => {
                            "https://antigravity.google/docs/getting-started/?platform=windows&tab=cli"
                        }
                        CodexAction::ClaudeUsage => "https://claude.ai/settings/usage",
                        CodexAction::CodexUsage => "https://chatgpt.com/codex/settings/usage",
                        _ => "https://antigravity.google/docs/cli/commands/usage/",
                    };
                    app.state::<Arc<App>>().platform.open_url(url)?;
                    Ok(json!("공식 페이지를 열었습니다."))
                }
                CodexAction::Retry => {
                    let now = crate::focus::unix();
                    let records =
                        app.state::<Spend>().book.lock().unwrap_or_else(PoisonError::into_inner).codex_limits();
                    codex_plan(&app, records, now, 0, true);
                    Ok(json!("사용량을 확인하고 있습니다."))
                }
            }
        });
    }
    r.register(on(read("spend.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let p = load(&h.state::<Arc<App>>());
        // Nothing is read before it is switched on.
        let (plans, lines) = if p.on { count_up(&h, &p)? } else { Default::default() };
        #[cfg(windows)]
        let plans = {
            let mut cards =
                serde_json::to_value(plans).map_err(|_| AppError::internal("사용량을 표시할 수 없습니다."))?;
            if p.on {
                let state = h.state::<Arc<App>>();
                let home = h.path().home_dir().map_err(|_| AppError::internal("홈 폴더를 찾지 못했습니다."))?;
                if let Some(c) = cards.as_array_mut().and_then(|list| list.iter_mut().find(|c| c["id"] == "claude")) {
                    if !state.demo && probe::executable(home).is_none() && c["state"].is_string() {
                        c["action"] = json!("claudeinstall");
                        c["hint"] = json!("Claude Code 설치가 필요합니다.");
                    }
                }
            }
            cards
        };
        Ok(json!({ "prefs": p, "plans": plans, "lines": lines, "budgets": BUDGETS }))
    });
    let h = handle.clone();
    r.register(on(write("spend.set")), move |_, args| {
        let wanted: Prefs = parse_args(args)?;
        let state = h.state::<Arc<App>>();
        let before = load(&state);
        let p = change(&state, |p| *p = wanted)?;
        if !p.on {
            #[cfg(target_os = "macos")]
            {
                let spend = h.state::<Spend>();
                *spend.history.lock().unwrap_or_else(PoisonError::into_inner) = [None; 2];
                *spend.gemini.lock().unwrap_or_else(PoisonError::into_inner) = None;
            }
            #[cfg(windows)]
            {
                let spend = h.state::<Spend>();
                *spend.history.lock().unwrap_or_else(PoisonError::into_inner) = [None; 2];
                let mut cache = spend.codex.lock().unwrap_or_else(PoisonError::into_inner);
                cache.limits = Limits::default();
                cache.failure = None;
            }
            state.store().set_setting(CLAUDE, "")?;
        }
        if (before.on, before.edge, before.height) != (p.on, p.edge, p.height) {
            refresh(&h)?;
        }
        #[cfg(any(windows, target_os = "macos"))]
        shape::paint(&h);
        state.bus.publish("spend.changed", None, json!({}));
        Ok(json!(p))
    });
}

/// For the photographs: a pose of the shape with made-up numbers, and its window.
#[cfg(all(feature = "selftest", target_os = "macos"))]
pub fn pose(what: u32, slow: f32) -> Option<isize> {
    use ol_platform_macos::{meter, on_main};
    on_main(move |m| {
        meter::slow(m, slow);
        // A hundred means: as it is.
        if what < 100 {
            meter::pose(m, what);
        }
        meter::window_number(m)
    })
    .ok()
    .flatten()
}

/// For the photographs: a pointer made up by the test, where the shape is now, and the window of the drop.
#[cfg(all(feature = "selftest", target_os = "macos"))]
pub fn finger(at: Option<((f64, f64), bool)>) -> (serde_json::Value, Option<isize>) {
    use ol_platform_macos::{meter, on_main};
    on_main(move |m| {
        meter::point(m, at);
        (json!(meter::place(m)), meter::hand_number(m))
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(model: &str, tokens: u64, cost: Option<f64>) -> Row {
        Row { model: model.into(), name: model.into(), tokens, cost }
    }
    #[test]
    fn a_ring_is_a_part_of_the_budget() {
        let rows = || vec![row("claude-opus-5-6", 750, Some(6.0)), row("gpt-6.3-astra", 250, None)];
        let free = lines(rows(), &Prefs::default());
        assert_eq!((free[0].share, free[1].share), (0.75, 0.25));
        let p = Prefs { budget: 5.0, ..Prefs::default() };
        let set = lines(rows(), &p);
        assert_eq!((set[0].share, set[1].share), (1.2, 0.25));
        // Seven days have seven budgets.
        assert!((lines(rows(), &Prefs { period: 1, ..p })[0].share - 6.0 / 35.0).abs() < 1e-9);
        assert_eq!(Prefs::default().on, cfg!(windows));
    }
    #[test]
    fn gemini_tokens_are_not_a_plan_percentage() {
        let card = Plan {
            id: "gemini",
            name: "Gemini",
            windows: [None, None],
            tokens: Some(31),
            agy_tokens: None,
            action: Some("refresh"),
            age: None,
            state: None,
            hint: None,
        };
        let prefs = Prefs { show: 0, ..Default::default() };
        let rings = shape::rings(std::slice::from_ref(&card), &[], &prefs);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].label, "31");
        assert!(rings[0].app.is_none());
        assert!(rings[0].second.is_none());
        let weekly = Window { name: "주간", used: 23., reset: String::new() };
        let card = Plan { windows: [None, Some(weekly)], ..card };
        let rings = shape::rings(&[card], &[], &prefs);
        assert_eq!(rings[0].share, 0.23);
        assert!(rings[0].app.is_none());
    }

    #[test]
    fn older_settings_still_load() {
        // As version 0.2.0 wrote it: percent was the first choice, and there was no height.
        let old = r#"{"on":true,"edge":"left","period":1,"show":0,"budget":20.0}"#;
        let p: Prefs = serde_json::from_str(old).unwrap();
        assert_eq!(
            p,
            Prefs { alerts: true, on: true, edge: Edge::Left, height: 0.5, period: 1, show: 0, budget: 20.0 }
        );
        let new = serde_json::to_string(&Prefs { height: 0.12, ..p }).unwrap();
        assert_eq!(serde_json::from_str::<Prefs>(&new).unwrap().height, 0.12);
    }
    #[test]
    fn a_plan_in_words() {
        let now = 1_798_160_400;
        let s = |used, resets_at, over, age| Some(Standing { used, resets_at, over, age });
        let p = plan(
            "codex",
            [s(47.0, Some(now + 7800), false, Some(1500)), s(91.0, Some(now + 86_400), false, Some(1500))],
            CODEX_NEEDS,
            now,
            540,
        );
        let [five, week] = p.windows.map(Option::unwrap);
        assert_eq!((five.name, five.used, five.reset.as_str()), ("5시간", 47.0, "2시간 10분 뒤에 초기화됩니다."));
        assert_eq!((week.name, week.used, week.reset.as_str()), ("주간", 91.0, "토요일 오전 10시에 초기화됩니다."));
        assert_eq!((p.age.as_deref(), p.hint, p.state), (Some("25분 전 기준"), None, None));
        // Over: nothing used, and no age for a figure that is no longer shown.
        let p = plan("codex", [s(0.0, None, true, None), None], CODEX_NEEDS, now, 540);
        assert_eq!(
            p.windows[0].as_ref().map(|w| (w.used, w.reset.as_str())),
            Some((0.0, "사용량이 초기화되었습니다."))
        );
        assert_eq!((p.windows[1].is_none(), p.age, p.hint), (true, None, None));
        // Without a figure there is only the way to get one.
        let claude = |figures, line| plan("claude", figures, claude_needs(line), now, 540);
        let partial = claude([s(0., None, false, None), s(0., None, true, None)], StatusLine::Ours);
        assert_eq!(partial.windows[0].as_ref().unwrap().used, 0.);
        assert!(partial.windows[1].is_none());
        let none = claude([None, None], StatusLine::Ours);
        assert_eq!((none.hint.is_some(), none.state), (true, Some("wait")));
        // Figures of before say nothing about a connection that is gone, and one that stands needs no words.
        let old = [s(12.0, None, false, Some(90_000)), None];
        assert_eq!(claude(old, StatusLine::None).state, Some("connect"));
        assert_eq!((claude(old, StatusLine::None).hint, claude(old, StatusLine::Ours).state), (None, None));
    }
    #[test]
    fn the_words_follow_the_connection() {
        let states = [StatusLine::None, StatusLine::Ours, StatusLine::Theirs].map(|l| claude_needs(l).state);
        assert_eq!(states, ["connect", "wait", "theirs"]);
    }
    #[test]
    fn figures_people_can_read() {
        assert_eq!([money(107.12), money(12.4), money(1234.6), money(0.0)], ["$107", "$12.40", "$1,235", "$0.00"]);
        assert_eq!(
            [count(285_194_865), count(24_019_109), count(950), count(1_060_988_093)],
            ["2.9억", "2402만", "950", "11억"]
        );
    }
}
