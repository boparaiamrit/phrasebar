//! Phrasebar — Type `;;` at the end of any sentence in any Windows chat or editor to select
//! and rephrase it in-place with local open GGUF models (zero keylogging, zero cloud, zero Ollama).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_views;
mod config;
mod llama_engine;
mod overlay;
mod rewrite;
mod tray;
mod trigger;
mod ui;
mod updater;

extern crate gpui_kit as gpui;

use crate::config::{AppConfig, INSTANCE_PORT, RewriteModel, RewriteStyle, set_autostart};
use crate::llama_engine::RuntimeReadiness;
use crate::overlay::{FloatOverlayState, FloatStatus};
use crate::tray::{Tray, TrayAction, TrayMood};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Studio,
    Models,
    Privacy,
    System,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub tone: ui::Tone,
    pub at: Instant,
}

pub enum WorkerEvent {
    Float(FloatStatus),
    DownloadProgress(Option<(String, f32)>),
    ServerState { warm: bool, on_gpu: bool },
    RephraseCompleted {
        elapsed_ms: u64,
        on_gpu: bool,
        original_opt: Option<String>,
    },
    PlaygroundDone(Result<(String, u64, bool), String>),
    Log(String),
    Toast(ui::Tone, String),
}

pub struct AppState {
    pub cfg: AppConfig,
    pub page: Page,
    pub close_hint: bool,
    pub autostart: bool,
    pub dark_applied: Option<bool>,
    pub demo_mode: bool,
    pub server_warm: bool,
    pub server_on_gpu: bool,
    pub download: Option<(String, f32)>,
    pub last_latency_ms: Option<u64>,
    pub rephrase_count: u64,
    pub last_original_ram: Option<String>,
    pub playground_input: String,
    pub playground_output: String,
    pub playground_busy: bool,
    pub logs: VecDeque<String>,
    pub toast: Option<Toast>,
    pub ui_tick: u64,
    pub worker_rx: mpsc::Receiver<WorkerEvent>,
    pub worker_tx: mpsc::Sender<WorkerEvent>,
    pub shared_cfg: Arc<Mutex<AppConfig>>,
    pub update_label: String,
}
impl Global for AppState {}

struct TrayGlobal(Option<Tray>);
impl Global for TrayGlobal {}

struct MainWindow(Option<AnyWindowHandle>);
impl Global for MainWindow {}

static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);
static NAV_REQUEST: Mutex<Option<String>> = Mutex::new(None);
static DOWNLOAD_LOCK: AtomicBool = AtomicBool::new(false);

gpui_kit::actions!(
    phrasebar,
    [GoStudio, GoModels, GoPrivacy, GoSystem, Dismiss, QuitApp]
);

pub fn app(cx: &App) -> &AppState {
    cx.global::<AppState>()
}

pub fn push_log(logs: &mut VecDeque<String>, msg: impl Into<String>) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() % 86_400)
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    if logs.len() >= 40 {
        logs.pop_front();
    }
    logs.push_back(format!("[{h:02}:{m:02}:{s:02}] {}", msg.into()));
}

pub fn notify(cx: &mut App, tone: ui::Tone, msg: impl Into<String>) {
    cx.global_mut::<AppState>().toast = Some(Toast {
        text: msg.into(),
        tone,
        at: Instant::now(),
    });
    cx.refresh_windows();
}

pub fn go(cx: &mut App, next: Page) {
    let s = cx.global_mut::<AppState>();
    if s.page != next {
        s.page = next;
        cx.refresh_windows();
    }
}

pub fn update_cfg(cx: &mut App, f: impl FnOnce(&mut AppConfig)) {
    let demo = app(cx).demo_mode;
    let st = cx.global_mut::<AppState>();
    f(&mut st.cfg);
    st.cfg.normalize();
    trigger::sync_hook_settings(
        st.cfg.enabled,
        st.cfg.double_tap_ms,
        st.cfg.skip_password_fields,
    );
    if let Ok(mut g) = st.shared_cfg.lock() {
        *g = st.cfg.clone();
    }
    if !demo {
        let _ = st.cfg.save();
    }
    cx.refresh_windows();
}

pub fn set_theme(cx: &mut App, choice: String) {
    update_cfg(cx, move |c| c.theme = choice);
    apply_theme(cx, true);
}

pub fn toggle_autostart(cx: &mut App) {
    let target = !cx.global::<AppState>().autostart;
    match set_autostart(target) {
        Ok(()) => {
            cx.global_mut::<AppState>().autostart = target;
            update_cfg(cx, move |c| c.start_at_login = target);
            notify(
                cx,
                ui::Tone::Ok,
                if target {
                    "Enabled Start at Windows Sign-In"
                } else {
                    "Disabled Start at Windows Sign-In"
                },
            );
        }
        Err(e) => notify(cx, ui::Tone::Err, e),
    }
}

pub fn preview_floating_pill(cx: &mut App) {
    let model_badge = app(cx).cfg.model.short_badge().to_string();
    let style_label = app(cx).cfg.style.label().to_string();
    let tx = app(cx).worker_tx.clone();
    let (_, ax, ay) = (0isize, 760i32, 160i32);
    let anchor = trigger::locate_caret_anchor(0, None);
    let pos = if anchor.0 > 0 && anchor.1 > 0 {
        anchor
    } else {
        (ax, ay)
    };

    cx.global_mut::<FloatOverlayState>().status = FloatStatus::Rephrasing {
        model_badge,
        style_label,
        preview: "hey can u check why prod deploy failed…".into(),
        anchor: pos,
    };
    overlay::sync_float_overlay(cx);

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1650));
        let _ = tx.send(WorkerEvent::Float(FloatStatus::Polished {
            elapsed_ms: 142,
            preview: "Could you check why the production deploy failed?".into(),
            anchor: pos,
            hide_at: Instant::now() + Duration::from_millis(1100),
        }));
    });
}

pub fn download_and_warm_model(cx: &mut App, model: RewriteModel) {
    if DOWNLOAD_LOCK.swap(true, Ordering::AcqRel) {
        notify(cx, ui::Tone::Info, "A model download is already running.");
        return;
    }
    let use_gpu = app(cx).cfg.use_gpu;
    let tx = app(cx).worker_tx.clone();
    cx.global_mut::<AppState>().download =
        Some((format!("Preparing {}…", model.display_name()), 0.02));
    cx.refresh_windows();

    std::thread::spawn(move || {
        let cancel = AtomicBool::new(false);
        let tx_prog = tx.clone();
        let res = llama_engine::ensure_runtime_and_model(model, &cancel, move |p| {
            let _ = tx_prog.send(WorkerEvent::DownloadProgress(Some((
                p.status.clone(),
                p.fraction(),
            ))));
        });
        let _ = tx.send(WorkerEvent::DownloadProgress(None));

        match res {
            Ok(_) => {
                let _ = tx.send(WorkerEvent::Log(format!(
                    "Verified local weights for {} — warming llama.cpp server on 127.0.0.1…",
                    model.display_name()
                )));
                match llama_engine::ensure_server_running(model, use_gpu) {
                    Ok((_, on_gpu)) => {
                        let _ = tx.send(WorkerEvent::ServerState {
                            warm: true,
                            on_gpu,
                        });
                        let _ = tx.send(WorkerEvent::Log(format!(
                            "{} warm and ready on {} (127.0.0.1)",
                            model.display_name(),
                            if on_gpu { "Vulkan GPU" } else { "CPU" }
                        )));
                        let _ = tx.send(WorkerEvent::Toast(
                            ui::Tone::Ok,
                            format!("{} is warm and ready for ;;", model.display_name()),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(WorkerEvent::Log(format!("Engine warm-up error: {e}")));
                        let _ = tx.send(WorkerEvent::Toast(ui::Tone::Err, e.to_string()));
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(WorkerEvent::Log(format!("Download failed: {e}")));
                let _ = tx.send(WorkerEvent::Toast(ui::Tone::Err, e.to_string()));
            }
        }
        DOWNLOAD_LOCK.store(false, Ordering::Release);
    });
}

pub fn stop_local_engine(cx: &mut App) {
    llama_engine::shutdown_server();
    let st = cx.global_mut::<AppState>();
    st.server_warm = false;
    push_log(&mut st.logs, "Unloaded local llama.cpp server and freed GPU VRAM");
    notify(cx, ui::Tone::Info, "Unloaded model from GPU memory");
}

pub fn run_playground_rephrase(cx: &mut App) {
    let draft = app(cx).playground_input.trim().to_string();
    if draft.is_empty() {
        notify(cx, ui::Tone::Warn, "Enter a sample sentence first.");
        return;
    }
    let clean = draft.trim_end_matches(';').trim().to_string();
    let cfg = app(cx).cfg.clone();
    let tx = app(cx).worker_tx.clone();
    cx.global_mut::<AppState>().playground_busy = true;
    cx.refresh_windows();

    std::thread::spawn(move || {
        let cancel = AtomicBool::new(false);
        if llama_engine::check_readiness(cfg.model) != RuntimeReadiness::Ready {
            let tx_dl = tx.clone();
            if let Err(e) = llama_engine::ensure_runtime_and_model(cfg.model, &cancel, move |p| {
                let _ = tx_dl.send(WorkerEvent::DownloadProgress(Some((
                    p.status.clone(),
                    p.fraction(),
                ))));
            }) {
                let _ = tx.send(WorkerEvent::DownloadProgress(None));
                let _ = tx.send(WorkerEvent::PlaygroundDone(Err(e.to_string())));
                return;
            }
            let _ = tx.send(WorkerEvent::DownloadProgress(None));
        }

        let res = rewrite::rephrase_sentence(
            cfg.model,
            cfg.use_gpu,
            &clean,
            cfg.style,
            &cfg.target_language,
            &cfg.custom_rule,
        )
        .map(|o| (o.rephrased, o.elapsed_ms, o.used_gpu));
        let _ = tx.send(WorkerEvent::PlaygroundDone(res));
    });
}

fn spawn_trigger_worker(
    rx: mpsc::Receiver<trigger::TriggerSignal>,
    tx: mpsc::Sender<WorkerEvent>,
    shared_cfg: Arc<Mutex<AppConfig>>,
) {
    std::thread::Builder::new()
        .name("phrasebar-rephrase-worker".into())
        .spawn(move || {
            while let Ok(sig) = rx.recv() {
                let cfg = shared_cfg
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| AppConfig::default());
                if !cfg.enabled {
                    continue;
                }

                trigger::set_rephrase_busy(true);
                let fallback_anchor = (sig.anchor_x, sig.anchor_y);

                let captured = match trigger::capture_and_highlight_sentence(
                    sig.fg_hwnd,
                    cfg.scope,
                    sig.kind,
                    cfg.skip_password_fields,
                ) {
                    Ok(c) => c,
                    Err(msg) => {
                        if msg != "Skipped password field." {
                            let _ = tx.send(WorkerEvent::Float(FloatStatus::Notice {
                                title: msg,
                                anchor: fallback_anchor,
                                hide_at: Instant::now() + Duration::from_millis(1250),
                            }));
                        }
                        trigger::set_rephrase_busy(false);
                        continue;
                    }
                };
                let anchor = captured.anchor;
                let plan_badge = captured.plan_used.badge_label();

                // Auto-download built-in engine & model seamlessly on first `;;` if missing!
                if llama_engine::check_readiness(cfg.model) != RuntimeReadiness::Ready {
                    let cancel = AtomicBool::new(false);
                    let badge = cfg.model.short_badge().to_string();
                    let tx_dl = tx.clone();
                    let dl_res =
                        llama_engine::ensure_runtime_and_model(cfg.model, &cancel, move |p| {
                            let _ = tx_dl.send(WorkerEvent::DownloadProgress(Some((
                                p.status.clone(),
                                p.fraction(),
                            ))));
                            let _ = tx_dl.send(WorkerEvent::Float(FloatStatus::Downloading {
                                model_badge: badge.clone(),
                                label: p.status.clone(),
                                fraction: p.fraction(),
                                anchor,
                            }));
                        });
                    let _ = tx.send(WorkerEvent::DownloadProgress(None));
                    if let Err(e) = dl_res {
                        trigger::collapse_selection_keep_original(
                            sig.fg_hwnd,
                            captured.saved_clipboard_text.as_deref(),
                        );
                        let _ = tx.send(WorkerEvent::Float(FloatStatus::Notice {
                            title: e.to_string(),
                            anchor,
                            hide_at: Instant::now() + Duration::from_millis(1800),
                        }));
                        trigger::set_rephrase_busy(false);
                        continue;
                    }
                }

                let _ = tx.send(WorkerEvent::Float(FloatStatus::Rephrasing {
                    model_badge: cfg.model.short_badge().into(),
                    style_label: format!("{} · {plan_badge}", cfg.style.label()),
                    preview: captured.target_text.clone(),
                    anchor,
                }));

                let outcome = rewrite::rephrase_sentence(
                    cfg.model,
                    cfg.use_gpu,
                    &captured.target_text,
                    cfg.style,
                    &cfg.target_language,
                    &cfg.custom_rule,
                );

                if trigger::is_cancel_requested() {
                    trigger::collapse_selection_keep_original(
                        sig.fg_hwnd,
                        captured.saved_clipboard_text.as_deref(),
                    );
                    let _ = tx.send(WorkerEvent::Float(FloatStatus::Notice {
                        title: "Cancelled · Kept original".into(),
                        anchor,
                        hide_at: Instant::now() + Duration::from_millis(950),
                    }));
                    trigger::set_rephrase_busy(false);
                    continue;
                }

                match outcome {
                    Ok(done) => {
                        match trigger::replace_highlighted_sentence(
                            sig.fg_hwnd,
                            &done.rephrased,
                            captured.saved_clipboard_text.as_deref(),
                        ) {
                            Ok(()) => {
                                let _ = tx.send(WorkerEvent::RephraseCompleted {
                                    elapsed_ms: done.elapsed_ms,
                                    on_gpu: done.used_gpu,
                                    original_opt: cfg
                                        .ram_undo_history
                                        .then_some(captured.target_text),
                                });
                                let _ = tx.send(WorkerEvent::Float(FloatStatus::Polished {
                                    elapsed_ms: done.elapsed_ms,
                                    preview: done.rephrased,
                                    anchor,
                                    hide_at: Instant::now() + Duration::from_millis(1000),
                                }));
                            }
                            Err(e) => {
                                trigger::collapse_selection_keep_original(
                                    sig.fg_hwnd,
                                    captured.saved_clipboard_text.as_deref(),
                                );
                                let _ = tx.send(WorkerEvent::Float(FloatStatus::Notice {
                                    title: e,
                                    anchor,
                                    hide_at: Instant::now() + Duration::from_millis(1500),
                                }));
                            }
                        }
                    }
                    Err(e) => {
                        trigger::collapse_selection_keep_original(
                            sig.fg_hwnd,
                            captured.saved_clipboard_text.as_deref(),
                        );
                        let _ = tx.send(WorkerEvent::Log(format!("Rephrase error: {e}")));
                        let _ = tx.send(WorkerEvent::Float(FloatStatus::Notice {
                            title: "Model busy · Kept original".into(),
                            anchor,
                            hide_at: Instant::now() + Duration::from_millis(1400),
                        }));
                    }
                }

                trigger::set_rephrase_busy(false);
            }
        })
        .ok();
}

pub fn apply_theme(cx: &mut App, force: bool) {
    let choice = app(cx).cfg.theme.clone();
    let dark = match choice.as_str() {
        "dark" => true,
        "light" => false,
        _ => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    if !force && app(cx).dark_applied == Some(dark) {
        return;
    }
    cx.global_mut::<AppState>().dark_applied = Some(dark);
    let p = if dark {
        ui::Pal::dark()
    } else {
        ui::Pal::light()
    };
    cx.set_global(ui::PalHolder(p));
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    let th = cx.global_mut::<Theme>();
    th.font_family = ui::sans().into();
    th.mono_font_family = ui::MONO.into();
    th.font_size = px(ui::BODY);
    th.radius = px(7.);
    let c = &mut th.colors;
    c.background = p.bg;
    c.foreground = p.text;
    c.border = p.line2;
    c.input = p.line2;
    c.muted = p.surface2;
    c.muted_foreground = p.text3;
    c.primary = p.accent;
    c.primary_hover = p.accent_hi;
    c.primary_active = p.accent;
    c.primary_foreground = p.accent_fg;
    c.ring = p.accent_hi;
    c.popover = p.surface2;
    c.popover_foreground = p.text;
    c.caret = p.text;
    c.accent = p.surface2;
    c.accent_foreground = p.text;
    cx.refresh_windows();
}

struct MainView;

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        app_views::root(window, cx)
    }
}

pub fn show_main_window(cx: &mut App) {
    if let Some(h) = cx.global::<MainWindow>().0
        && h.update(cx, |_, win, _| win.activate_window()).is_ok()
    {
        return;
    }

    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1080.), px(730.)),
            cx,
        ))),
        window_min_size: Some(size(px(840.), px(560.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Phrasebar".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        app_id: Some("dev.phrasebar.app".into()),
        window_background: if ui::window_material() {
            WindowBackgroundAppearance::MicaBackdrop
        } else {
            WindowBackgroundAppearance::Opaque
        },
        ..Default::default()
    };

    match gpui_kit::open_window(opts, cx, |window, cx| {
        window.on_window_should_close(cx, |_win, cx| {
            if app(cx).cfg.close_hint_seen {
                return true;
            }
            cx.global_mut::<AppState>().close_hint = true;
            cx.refresh_windows();
            false
        });
        cx.new(|_| MainView)
    }) {
        Ok((h, _)) => {
            cx.global_mut::<MainWindow>().0 = Some(h);
            cx.activate(true);
        }
        Err(e) => eprintln!("phrasebar: failed to open studio window: {e}"),
    }
}

pub fn close_main_window(window: &mut Window, cx: &mut App, quit_app: bool) {
    update_cfg(cx, |c| c.close_hint_seen = true);
    cx.global_mut::<AppState>().close_hint = false;
    if quit_app {
        llama_engine::shutdown_server();
        cx.quit();
    } else {
        window.remove_window();
    }
}

fn bind_shortcuts(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-1", GoStudio, None),
        KeyBinding::new("ctrl-2", GoModels, None),
        KeyBinding::new("ctrl-3", GoPrivacy, None),
        KeyBinding::new("ctrl-4", GoSystem, None),
        KeyBinding::new("escape", Dismiss, None),
        KeyBinding::new("ctrl-q", QuitApp, None),
    ]);
    cx.on_action(|_: &GoStudio, cx| go(cx, Page::Studio));
    cx.on_action(|_: &GoModels, cx| go(cx, Page::Models));
    cx.on_action(|_: &GoPrivacy, cx| go(cx, Page::Privacy));
    cx.on_action(|_: &GoSystem, cx| go(cx, Page::System));
    cx.on_action(|_: &Dismiss, cx| {
        cx.global_mut::<AppState>().close_hint = false;
        cx.refresh_windows();
    });
    cx.on_action(|_: &QuitApp, cx| {
        llama_engine::shutdown_server();
        cx.quit();
    });
}

fn handle_nav_command(cx: &mut App, cmd: &str) {
    let mut parts = cmd.trim().splitn(2, ':');
    let head = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("");
    match head {
        "studio" | "overview" | "home" => go(cx, Page::Studio),
        "models" => go(cx, Page::Models),
        "privacy" => go(cx, Page::Privacy),
        "system" => go(cx, Page::System),
        "theme" if !arg.is_empty() => set_theme(cx, arg.to_string()),
        "quit" => {
            llama_engine::shutdown_server();
            cx.quit();
        }
        _ => {}
    }
}

fn start_ui_loop(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            let _ = cx.update(|cx| {
                if SHOW_REQUESTED.swap(false, Ordering::SeqCst) {
                    show_main_window(cx);
                }
                if let Some(nav) = NAV_REQUEST.lock().ok().and_then(|mut g| g.take()) {
                    handle_nav_command(cx, &nav);
                }

                // Drain system tray events
                let actions = cx
                    .global::<TrayGlobal>()
                    .0
                    .as_ref()
                    .map(|t| t.poll())
                    .unwrap_or_default();
                for act in actions {
                    match act {
                        TrayAction::OpenStudio => show_main_window(cx),
                        TrayAction::PreviewAnimation => preview_floating_pill(cx),
                        TrayAction::ToggleEnabled => {
                            let next = !app(cx).cfg.enabled;
                            update_cfg(cx, move |c| c.enabled = next);
                        }
                        TrayAction::PickStyle(st) => {
                            update_cfg(cx, move |c| c.style = st);
                            notify(cx, ui::Tone::Ok, format!("Tone set to {}", st.label()));
                        }
                        TrayAction::CopyLastOriginal => {
                            if let Some(orig) = app(cx).last_original_ram.clone()
                                && let Ok(mut cb) = arboard::Clipboard::new()
                            {
                                let _ = cb.set_text(orig);
                                notify(cx, ui::Tone::Ok, "Copied original sentence to clipboard");
                            }
                        }
                        TrayAction::ToggleAutostart => toggle_autostart(cx),
                        TrayAction::OpenDataFolder => config::open_folder(&config::data_dir()),
                        TrayAction::UpdateClicked => updater::on_update_clicked(),
                        TrayAction::Quit => {
                            llama_engine::shutdown_server();
                            cx.quit();
                        }
                    }
                }

                // Drain background worker events
                let mut dirty = false;
                while let Ok(ev) = cx.global::<AppState>().worker_rx.try_recv() {
                    dirty = true;
                    match ev {
                        WorkerEvent::Float(fs) => {
                            cx.global_mut::<FloatOverlayState>().status = fs;
                        }
                        WorkerEvent::DownloadProgress(prog) => {
                            cx.global_mut::<AppState>().download = prog;
                        }
                        WorkerEvent::ServerState { warm, on_gpu } => {
                            let st = cx.global_mut::<AppState>();
                            st.server_warm = warm;
                            st.server_on_gpu = on_gpu;
                        }
                        WorkerEvent::RephraseCompleted {
                            elapsed_ms,
                            on_gpu,
                            original_opt,
                        } => {
                            let st = cx.global_mut::<AppState>();
                            st.server_warm = true;
                            st.server_on_gpu = on_gpu;
                            st.last_latency_ms = Some(elapsed_ms);
                            st.rephrase_count += 1;
                            if let Some(orig) = original_opt {
                                st.last_original_ram = Some(orig);
                            }
                            let model_name = st.cfg.model.display_name();
                            push_log(
                                &mut st.logs,
                                format!(
                                    "Polished trailing ;; sentence in {elapsed_ms} ms ({model_name} · {})",
                                    if on_gpu { "Vulkan GPU" } else { "CPU" }
                                ),
                            );
                        }
                        WorkerEvent::PlaygroundDone(res) => {
                            let st = cx.global_mut::<AppState>();
                            st.playground_busy = false;
                            match res {
                                Ok((out, ms, on_gpu)) => {
                                    st.playground_output = out;
                                    st.server_warm = true;
                                    st.server_on_gpu = on_gpu;
                                    st.last_latency_ms = Some(ms);
                                    st.rephrase_count += 1;
                                    let model_name = st.cfg.model.display_name();
                                    push_log(
                                        &mut st.logs,
                                        format!("Sandbox rephrase completed in {ms} ms ({model_name})"),
                                    );
                                }
                                Err(e) => {
                                    push_log(&mut st.logs, format!("Sandbox error: {e}"));
                                    notify(cx, ui::Tone::Err, e);
                                }
                            }
                        }
                        WorkerEvent::Log(line) => {
                            push_log(&mut cx.global_mut::<AppState>().logs, line);
                        }
                        WorkerEvent::Toast(tone, msg) => {
                            notify(cx, tone, msg);
                        }
                    }
                }

                let float_visible =
                    !matches!(cx.global::<FloatOverlayState>().status, FloatStatus::Hidden);
                if float_visible {
                    overlay::sync_float_overlay(cx);
                }

                let studio_open = cx.global::<MainWindow>().0.is_some();
                if studio_open && (cx.global::<AppState>().playground_busy || !app(cx).demo_mode) {
                    cx.global_mut::<AppState>().ui_tick =
                        cx.global::<AppState>().ui_tick.wrapping_add(1);
                    // Animate the Studio orb smoothly at ~20 fps while open without excessive idle redraws
                    if cx.global::<AppState>().ui_tick % 2 == 0 {
                        dirty = true;
                    }
                }

                // Expire toast
                if let Some(t) = &app(cx).toast
                    && t.at.elapsed() > Duration::from_secs(4)
                {
                    cx.global_mut::<AppState>().toast = None;
                    dirty = true;
                }

                // Sync tray mood & tooltip
                let enabled = app(cx).cfg.enabled;
                let warm = app(cx).server_warm;
                let style = app(cx).cfg.style;
                let autostart = app(cx).autostart;
                let has_undo = app(cx).last_original_ram.is_some();
                let mood = if !enabled {
                    TrayMood::Paused
                } else if float_visible {
                    TrayMood::Rephrasing
                } else if warm {
                    TrayMood::Ready
                } else {
                    TrayMood::Standby
                };
                let tip = if !enabled {
                    "Phrasebar · ;; Paused".to_string()
                } else if warm {
                    format!(
                        "Phrasebar · ;; Active ({} · {})",
                        app(cx).cfg.model.short_badge(),
                        style.label()
                    )
                } else {
                    format!(
                        "Phrasebar · ;; Listening ({})",
                        app(cx).cfg.model.short_badge()
                    )
                };
                if let Some(tray) = cx.global_mut::<TrayGlobal>().0.as_mut() {
                    tray.sync(mood, &tip, enabled, autostart, style, has_undo);
                }

                // Automatic updates: refresh status, then install silently when idle.
                if !app(cx).demo_mode {
                    let label = updater::status().label();
                    if label != app(cx).update_label {
                        cx.global_mut::<AppState>().update_label = label;
                        dirty = true;
                    }
                    let tray_label = updater::tray_label();
                    if let Some(tray) = cx.global_mut::<TrayGlobal>().0.as_mut() {
                        tray.sync_update(&tray_label);
                    }
                    let busy = app(cx).playground_busy
                        || float_visible
                        || app(cx).download.is_some();
                    let auto = app(cx).cfg.auto_update;
                    if let Some(v) = updater::maybe_install(busy, auto, autostart) {
                        push_log(
                            &mut cx.global_mut::<AppState>().logs,
                            format!("Installing update v{v} and restarting"),
                        );
                        llama_engine::shutdown_server();
                        cx.quit();
                        return;
                    }
                }

                if dirty {
                    cx.refresh_windows();
                }
            });

            cx.background_executor().timer(Duration::from_millis(36)).await;
        }
    })
    .detach();
}

fn run_cli_mode(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("phrasebar {}", env!("CARGO_PKG_VERSION"));
        return true;
    }

    let model_override = args
        .iter()
        .find_map(|a| a.strip_prefix("--model="))
        .and_then(RewriteModel::from_slug);

    if args.iter().any(|a| a == "--download-llm") {
        let cfg = AppConfig::load();
        let model = model_override.unwrap_or(cfg.model);
        let cancel = AtomicBool::new(false);
        println!(
            "Ensuring built-in llama.cpp Vulkan engine + {} ({})…",
            model.display_name(),
            model.size_label()
        );
        match llama_engine::ensure_runtime_and_model(model, &cancel, |p| {
            println!("  [{:>5.1}%] {}", p.fraction() * 100.0, p.status);
        }) {
            Ok(path) => {
                println!("Ready: {}", path.display());
                return true;
            }
            Err(e) => {
                eprintln!("Download error: {e}");
                std::process::exit(1);
            }
        }
    }

    if args.iter().any(|a| a == "--rewrite-stdin") {
        use std::io::Read;
        let mut input = String::new();
        let _ = std::io::stdin().read_to_string(&mut input);
        let cfg = AppConfig::load();
        let model = model_override.unwrap_or(cfg.model);
        let style = args
            .iter()
            .find_map(|a| a.strip_prefix("--style="))
            .map(RewriteStyle::from_str_lossy)
            .unwrap_or(cfg.style);
        let lang = args
            .iter()
            .find_map(|a| a.strip_prefix("--lang="))
            .map(|s| s.to_string())
            .unwrap_or(cfg.target_language);

        let cancel = AtomicBool::new(false);
        if llama_engine::check_readiness(model) != RuntimeReadiness::Ready
            && let Err(e) = llama_engine::ensure_runtime_and_model(model, &cancel, |_| {})
        {
            eprintln!("error: {e}");
            std::process::exit(1);
        }

        match rewrite::rephrase_sentence(model, cfg.use_gpu, input.trim(), style, &lang, &cfg.custom_rule) {
            Ok(done) => {
                println!("{}", done.rephrased);
                llama_engine::shutdown_server();
                return true;
            }
            Err(e) => {
                eprintln!("error: {e}");
                llama_engine::shutdown_server();
                std::process::exit(1);
            }
        }
    }

    let ipc_port: u16 = args
        .iter()
        .find_map(|a| a.strip_prefix("--ipc-port="))
        .and_then(|s| s.parse().ok())
        .unwrap_or(INSTANCE_PORT);

    if args.iter().any(|a| a == "--diag") {
        use std::io::{Read, Write};
        if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", ipc_port)) {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.write_all(b"diag\n");
            let mut resp = String::new();
            let _ = stream.read_to_string(&mut resp);
            print!("{resp}");
        } else {
            println!("Phrasebar is not currently running on 127.0.0.1:{ipc_port}.");
        }
        return true;
    }

    false
}

fn main() {
    trigger::enable_per_monitor_dpi_awareness();
    let args: Vec<String> = std::env::args().collect();
    if run_cli_mode(&args) {
        return;
    }

    let ipc_port: u16 = args
        .iter()
        .find_map(|a| a.strip_prefix("--ipc-port="))
        .and_then(|s| s.parse().ok())
        .unwrap_or(INSTANCE_PORT);

    let instance_listener = match std::net::TcpListener::bind(("127.0.0.1", ipc_port)) {
        Ok(l) => l,
        Err(_) => {
            if !args.iter().any(|a| a == "--background") {
                let _ = std::net::TcpStream::connect(("127.0.0.1", ipc_port));
            }
            return;
        }
    };

    let background = args.iter().any(|a| a == "--background");
    let demo_mode = args.iter().any(|a| a == "--demo-state");
    let cfg = if demo_mode {
        AppConfig::default()
    } else {
        AppConfig::load()
    };

    trigger::sync_hook_settings(cfg.enabled, cfg.double_tap_ms, cfg.skip_password_fields);

    let shared_cfg = Arc::new(Mutex::new(cfg.clone()));
    let (worker_tx, worker_rx) = mpsc::channel::<WorkerEvent>();

    if !demo_mode {
        let (sig_tx, sig_rx) = mpsc::channel::<trigger::TriggerSignal>();
        if let Err(e) = trigger::start_semicolon_hook(sig_tx) {
            let _ = worker_tx.send(WorkerEvent::Log(e));
        }
        spawn_trigger_worker(sig_rx, worker_tx.clone(), Arc::clone(&shared_cfg));

        // Pre-warm local GGUF model silently in background if already downloaded
        if cfg.auto_warm_on_start
            && llama_engine::check_readiness(cfg.model) == RuntimeReadiness::Ready
        {
            let m = cfg.model;
            let gpu = cfg.use_gpu;
            let tx_warm = worker_tx.clone();
            std::thread::spawn(move || {
                if let Ok((_, on_gpu)) = llama_engine::ensure_server_running(m, gpu) {
                    let _ = tx_warm.send(WorkerEvent::ServerState {
                        warm: true,
                        on_gpu,
                    });
                    let _ = tx_warm.send(WorkerEvent::Log(format!(
                        "Pre-warmed {} on {} (127.0.0.1)",
                        m.display_name(),
                        if on_gpu { "Vulkan GPU" } else { "CPU" }
                    )));
                }
            });
        }
    }

    // Local single-instance & sanitized `--diag` IPC listener
    {
        let cfg_ipc = Arc::clone(&shared_cfg);
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut conn in instance_listener.incoming().flatten() {
                let _ = conn.set_read_timeout(Some(Duration::from_millis(180)));
                let mut buf = [0u8; 128];
                let n = conn.read(&mut buf).unwrap_or(0);
                let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                if cmd == "diag" {
                    let c = cfg_ipc
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| AppConfig::default());
                    let srv = llama_engine::active_server_status();
                    let body = format!(
                        "=== Phrasebar v{} Live Diagnostics ===\nTrigger: ;; (enabled={}, window={}ms, skip_passwords={}, keystroke_buffer=0_bytes)\nModel: {} ({}) | Style: {} | Scope: {}\nEngine: ready={:?} | active_server={:?}\nStartAtLogin: {}\n",
                        env!("CARGO_PKG_VERSION"),
                        c.enabled,
                        c.double_tap_ms,
                        c.skip_password_fields,
                        c.model.display_name(),
                        c.model.size_label(),
                        c.style.label(),
                        c.scope.label(),
                        llama_engine::check_readiness(c.model),
                        srv,
                        config::is_autostart_enabled(),
                    );
                    let _ = conn.write_all(body.as_bytes());
                } else if let Some(target) = cmd.strip_prefix("go ") {
                    if let Ok(mut g) = NAV_REQUEST.lock() {
                        *g = Some(target.to_string());
                    }
                } else {
                    SHOW_REQUESTED.store(true, Ordering::SeqCst);
                }
            }
        });
    }

    let autostart = if demo_mode {
        true
    } else {
        config::sync_autostart_on_boot(&cfg)
    };
    if !demo_mode {
        updater::start(cfg.auto_update, config::data_dir());
    }

    let mut initial_logs = VecDeque::new();
    push_log(
        &mut initial_logs,
        "Zero-keylogging ;; listener armed (0-byte character buffer · 127.0.0.1 local engine)",
    );
    if demo_mode {
        push_log(
            &mut initial_logs,
            "Pre-warmed Gemma 4 · E4B on Vulkan GPU (127.0.0.1:18982)",
        );
        push_log(
            &mut initial_logs,
            "Polished ;; draft in 154 ms (Gemma 4 · E4B · Vulkan GPU)",
        );
    }

    application()
        .with_assets(assets::AllAssets)
        .run(move |cx| {
            init(cx);
            let _ = cx.text_system().add_fonts(vec![
                Cow::Borrowed(include_bytes!("../assets/fonts/Inter-400.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/Inter-500.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/Inter-600.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/Inter-700.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-400.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-500.ttf").as_slice()),
            ]);
            cx.set_quit_mode(QuitMode::Explicit);

            let tray = if demo_mode {
                None
            } else {
                Tray::new(cfg.enabled, autostart, cfg.style)
            };

            cx.set_global(AppState {
                cfg: cfg.clone(),
                page: Page::Studio,
                close_hint: false,
                autostart,
                dark_applied: None,
                demo_mode,
                server_warm: demo_mode,
                server_on_gpu: true,
                download: None,
                last_latency_ms: demo_mode.then_some(138),
                rephrase_count: if demo_mode { 14 } else { 0 },
                last_original_ram: None,
                playground_input: "hey can u check why prod deploy failed and let me know asap"
                    .into(),
                playground_output: if demo_mode {
                    "Hey, could you check why the production deploy failed and let me know as soon as possible?".into()
                } else {
                    String::new()
                },
                playground_busy: false,
                logs: initial_logs,
                toast: None,
                ui_tick: 12,
                worker_rx,
                worker_tx,
                shared_cfg,
                update_label: updater::status().label(),
            });
            cx.set_global(FloatOverlayState {
                handle: None,
                status: FloatStatus::Hidden,
                last_pos: None,
                anim_tick: 0,
            });
            cx.set_global(TrayGlobal(tray));
            cx.set_global(MainWindow(None));

            bind_shortcuts(cx);
            apply_theme(cx, true);
            start_ui_loop(cx);

            if !background {
                show_main_window(cx);
            }
        });
}
