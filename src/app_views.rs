//! Phrasebar Studio desktop interface (4 pages: Studio & Playground, Open Models,
//! Privacy & ;; Trigger, and System & Startup) built with GPUI Kit.

use crate::config::{
    self, LANGUAGE_CHOICES, RewriteModel, RewriteStyle, SelectionScope, is_model_downloaded,
};
use crate::llama_engine::{self, RuntimeReadiness};
use crate::overlay::{FloatStatus, render_animated_capsule};
use crate::ui::{
    Kind, MONO, Pal, Tone, banner, button, c, ca, cardbox, chip, code_block, field, h1, h2, icon,
    input_el, muted, pal, pill, pill_icon, rows, sans, seg, sid, sub, switch, text_input,
};
use crate::{
    AppState, Page, app, close_main_window, download_and_warm_model, go, preview_floating_pill,
    run_playground_rephrase, set_theme, stop_local_engine, toggle_autostart, update_cfg,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

pub fn root(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let p = pal(cx);
    let page = app(cx).page;
    let close_hint = app(cx).close_hint;
    let toast = app(cx).toast.clone();

    div()
        .size_full()
        .font_family(sans())
        .bg(p.bg)
        .text_color(p.text)
        .relative()
        .flex()
        .flex_row()
        .child(render_sidebar(&p, cx))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .flex_col()
                .child(render_topbar(&p, cx))
                .child(
                    div()
                        .id("pb-main-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .px(px(28.))
                        .py(px(22.))
                        .child(match page {
                            Page::Studio => render_studio_page(window, &p, cx),
                            Page::Models => render_models_page(&p, cx),
                            Page::Privacy => render_privacy_page(window, &p, cx),
                            Page::System => render_system_page(&p, cx),
                        }),
                ),
        )
        .when_some(toast, |d, t| {
            let (fg, bg) = p.tone(t.tone);
            d.child(
                div()
                    .absolute()
                    .bottom(px(18.))
                    .right(px(22.))
                    .px(px(14.))
                    .py(px(9.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(p.line2)
                    .bg(p.surface)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(20.))
                            .rounded_full()
                            .bg(bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("sparkles", 11.5, fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(t.text),
                    ),
            )
        })
        .when(close_hint, |d| d.child(render_close_modal(&p)))
}

fn render_sidebar(p: &Pal, cx: &App) -> Div {
    let st = app(cx);
    let page = st.page;
    let enabled = st.cfg.enabled;
    let model = st.cfg.model;
    let ready = st.demo_mode || llama_engine::check_readiness(model) == RuntimeReadiness::Ready;
    let warm = st.server_warm;

    let nav_item = |target: Page, icon_name: &'static str, label: &'static str| {
        let active = page == target;
        let pp = *p;
        div()
            .id(sid(format!("nav-{label}")))
            .cursor_pointer()
            .h(px(36.))
            .px(px(12.))
            .rounded(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .when(active, |d| d.bg(pp.accent_soft))
            .when(!active, |d| d.hover(move |s| s.bg(pp.surface2)))
            .child(icon(
                icon_name,
                15.5,
                if active { pp.accent_text } else { pp.text3 },
            ))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active { pp.text } else { pp.text2 })
                    .child(label),
            )
            .on_click(move |_, _, cx| go(cx, target))
    };

    div()
        .w(px(236.))
        .flex_none()
        .h_full()
        .bg(p.side)
        .border_r_1()
        .border_color(p.line)
        .px(px(14.))
        .py(px(18.))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(18.))
                .child(
                    div()
                        .px(px(6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(11.))
                        .child(
                            div()
                                .size(px(36.))
                                .rounded(px(10.))
                                .bg(p.accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .font_family(MONO)
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(0xffffff))
                                        .child(";;"),
                                )
                                .child(icon("sparkles", 11.5, c(0xe0e7ff))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text)
                                        .child("Phrasebar"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.text3)
                                        .child(format!("v{} · Local Open LLM", env!("CARGO_PKG_VERSION"))),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(nav_item(Page::Studio, "sparkles", "Studio & Playground"))
                        .child(nav_item(Page::Models, "cpu", "Open Models (GGUF)"))
                        .child(nav_item(Page::Privacy, "shield-check", "Privacy & ;; Trigger"))
                        .child(nav_item(Page::System, "settings", "System & Startup")),
                ),
        )
        .child(
            div()
                .p(px(12.))
                .rounded(px(10.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .child(icon("shield-check", 13.5, p.green))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text)
                                        .child("Zero Keylogging"),
                                ),
                        )
                        .child(pill(
                            p,
                            if !enabled {
                                Tone::Neutral
                            } else if warm {
                                Tone::Ok
                            } else if ready {
                                Tone::Accent
                            } else {
                                Tone::Warn
                            },
                            if !enabled {
                                "Paused"
                            } else if warm {
                                "Warm"
                            } else if ready {
                                "Ready"
                            } else {
                                "Setup"
                            },
                            true,
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(p.text3)
                        .child("0 characters buffered. Reads active sentence only after ;; on 127.0.0.1."),
                ),
        )
}

fn render_topbar(p: &Pal, cx: &App) -> Div {
    let st = app(cx);
    let enabled = st.cfg.enabled;
    let model = st.cfg.model;
    let warm = st.server_warm;
    let gpu = st.server_on_gpu;

    div()
        .h(px(56.))
        .flex_none()
        .px(px(28.))
        .border_b_1()
        .border_color(p.line)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(pill_icon(
                    p,
                    if enabled { Tone::Ok } else { Tone::Warn },
                    if enabled { "zap" } else { "pause" },
                    if enabled {
                        ";; & Ctrl+; Listening"
                    } else {
                        ";; Trigger Paused"
                    },
                ))
                .child(chip(p, model.display_name()))
                .when(warm, |d| {
                    d.child(pill_icon(
                        p,
                        Tone::Info,
                        "cpu",
                        if gpu {
                            "Vulkan GPU Warm"
                        } else {
                            "Local CPU Warm"
                        },
                    ))
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(
                    button(
                        "btn-top-preview",
                        p,
                        Kind::Secondary,
                        true,
                        Some("sparkles"),
                        Some("Preview Floating Icon"),
                    )
                    .on_click(|_, _, cx| preview_floating_pill(cx)),
                )
                .child(
                    button(
                        "btn-top-toggle",
                        p,
                        if enabled {
                            Kind::Secondary
                        } else {
                            Kind::Primary
                        },
                        true,
                        Some(if enabled { "pause" } else { "play" }),
                        Some(if enabled { "Pause ;;" } else { "Resume ;;" }),
                    )
                    .on_click(move |_, _, cx| {
                        update_cfg(cx, move |c| c.enabled = !enabled);
                    }),
                ),
        )
}

fn render_studio_page(window: &mut Window, p: &Pal, cx: &mut App) -> AnyElement {
    let cfg = app(cx).cfg.clone();
    let readiness = if app(cx).demo_mode {
        RuntimeReadiness::Ready
    } else {
        llama_engine::check_readiness(cfg.model)
    };
    let dl = app(cx).download.clone();
    let anim_tick = app(cx).ui_tick;
    let last_ms = app(cx).last_latency_ms;
    let total_count = app(cx).rephrase_count;
    let pg_in = app(cx).playground_input.clone();
    let pg_out = app(cx).playground_output.clone();
    let pg_busy = app(cx).playground_busy;

    let preview_status = if pg_busy {
        FloatStatus::Rephrasing {
            model_badge: cfg.model.short_badge().into(),
            style_label: cfg.style.label().into(),
            preview: pg_in.clone(),
            anchor: (0, 0),
        }
    } else if let Some((label, frac)) = &dl {
        FloatStatus::Downloading {
            model_badge: cfg.model.short_badge().into(),
            label: label.clone(),
            fraction: *frac,
            anchor: (0, 0),
        }
    } else {
        FloatStatus::Rephrasing {
            model_badge: cfg.model.short_badge().into(),
            style_label: cfg.style.label().into(),
            preview: if pg_out.is_empty() {
                "Could you check why the production deploy failed?".into()
            } else {
                pg_out.clone()
            },
            anchor: (0, 0),
        }
    };

    let draft_entity = text_input(
        window,
        cx,
        "playground-draft",
        &pg_in,
        "Type a rough chat sentence (e.g. hey can u check why prod deploy failed asap)...",
        Rc::new(|val, cx| {
            cx.global_mut::<AppState>().playground_input = val;
        }),
    );

    let style_options: Vec<(&str, &str)> = RewriteStyle::ALL
        .iter()
        .map(|s| (s.as_str(), s.label()))
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(h1(p, "Type ;; Anywhere — or Press Ctrl+; on Any Selection"))
                        .child(sub(
                            p,
                            "Smart UIA auto-selects your whole chat box (<= 600 chars) or just the current paragraph in long docs/emails — with zero character-counting drift.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .when_some(last_ms, |d, ms| {
                            d.child(pill_icon(p, Tone::Ok, "zap", format!("{ms} ms last")))
                        })
                        .child(pill(
                            p,
                            Tone::Accent,
                            format!("{total_count} polished this session"),
                            false,
                        )),
                ),
        )
        .when(readiness != RuntimeReadiness::Ready, |d| {
            let model_to_dl = cfg.model;
            let is_downloading = dl.is_some();
            d.child(
                cardbox(p)
                    .p(px(16.))
                    .border_color(p.accent)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(icon("download", 16., p.accent_text))
                                    .child(h2(
                                        p,
                                        format!(
                                            "1-Click Local Open-Model Setup ({} · {})",
                                            cfg.model.display_name(),
                                            cfg.model.size_label()
                                        ),
                                    )),
                            )
                            .child(muted(
                                p,
                                if let Some((msg, frac)) = &dl {
                                    format!("{msg} ({:.0}%)", frac * 100.0)
                                } else {
                                    "Downloads Phrasebar's self-contained llama.cpp Vulkan engine + open GGUF model once from Hugging Face. Zero Ollama or API keys needed.".into()
                                },
                            )),
                    )
                    .child(
                        button(
                            "btn-hero-dl",
                            p,
                            Kind::Primary,
                            false,
                            Some("download"),
                            Some(if is_downloading {
                                "Downloading…"
                            } else {
                                "Download & Warm Up"
                            }),
                        )
                        .on_click(move |_, _, cx| {
                            if !is_downloading {
                                download_and_warm_model(cx, model_to_dl);
                            }
                        }),
                    ),
            )
        })
        // Live Floating Animated Capsule Showcase + Style & Scope Configuration
        .child(
            cardbox(p).child(rows(
                p,
                vec![
                    div()
                        .px(px(18.))
                        .py(px(16.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(18.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(260.))
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(h2(p, "Live Caret Rephrase Indicator"))
                                        .child(pill(p, Tone::Info, "Non-Focus-Stealing", false)),
                                )
                                .child(muted(
                                    p,
                                    "Floats right above your active text cursor with an 8-bead constellation animation while your highlighted sentence transforms.",
                                )),
                        )
                        .child(render_animated_capsule(&preview_status, anim_tick, false))
                        .into_any_element(),
                    field(
                        p,
                        "Rephrase Tone",
                        Some(cfg.style.description()),
                        seg(
                            "seg-style",
                            p,
                            &style_options,
                            cfg.style.as_str(),
                            Rc::new(|v, cx| {
                                let next = RewriteStyle::from_str_lossy(&v);
                                update_cfg(cx, move |c| c.style = next);
                            }),
                        ),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "How Much ;; Selects",
                        Some("Smart Auto grabs Whole Field in chat boxes (<= 600 chars) & Current Paragraph in long docs · Ctrl+; rephrases manual highlights"),
                        seg(
                            "seg-scope",
                            p,
                            &[
                                ("auto", "Smart Auto"),
                                ("paragraph", "Current Paragraph"),
                                ("field", "Entire Field (Ctrl+A)"),
                            ],
                            cfg.scope.as_str(),
                            Rc::new(|v, cx| {
                                let next = SelectionScope::from_str_lossy(&v);
                                update_cfg(cx, move |c| c.scope = next);
                            }),
                        ),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "Output Language",
                        Some("Rephrase in your current language or translate inline on ;;"),
                        seg(
                            "seg-lang",
                            p,
                            LANGUAGE_CHOICES,
                            &cfg.target_language,
                            Rc::new(|v, cx| {
                                update_cfg(cx, move |c| c.target_language = v.clone());
                            }),
                        ),
                    )
                    .into_any_element(),
                ],
            )),
        )
        // Interactive Local Rephrase Playground
        .child(
            cardbox(p)
                .p(px(18.))
                .flex()
                .flex_col()
                .gap(px(13.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(h2(p, "Interactive Local Sandbox"))
                                .child(muted(
                                    p,
                                    "Test your active open model & tone right here, or type any sentence ending with ;; inside Notepad, Slack, Teams, WhatsApp, or Chrome.",
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    button(
                                        "preset-1",
                                        p,
                                        Kind::Ghost,
                                        true,
                                        None,
                                        Some("Slack Bug Ask"),
                                    )
                                    .on_click(|_, _, cx| {
                                        cx.global_mut::<AppState>().playground_input =
                                            "hey can u check why prod deploy failed and let me know asap".into();
                                        cx.refresh_windows();
                                    }),
                                )
                                .child(
                                    button(
                                        "preset-2",
                                        p,
                                        Kind::Ghost,
                                        true,
                                        None,
                                        Some("Tentative ETA"),
                                    )
                                    .on_click(|_, _, cx| {
                                        cx.global_mut::<AppState>().playground_input =
                                            "i will maybe finish the api migration tmrw morning if staging works".into();
                                        cx.refresh_windows();
                                    }),
                                )
                                .child(
                                    button(
                                        "preset-3",
                                        p,
                                        Kind::Ghost,
                                        true,
                                        None,
                                        Some("Client Update"),
                                    )
                                    .on_click(|_, _, cx| {
                                        cx.global_mut::<AppState>().playground_input =
                                            "sry for late reply we fixed the billing webhook bug pls retry now".into();
                                        cx.refresh_windows();
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().child(input_el(&draft_entity, false)))
                        .child(
                            button(
                                "btn-run-pg",
                                p,
                                Kind::Primary,
                                false,
                                Some("sparkles"),
                                Some(if pg_busy {
                                    "Rephrasing…"
                                } else {
                                    "Rephrase Now"
                                }),
                            )
                            .on_click(move |_, _, cx| {
                                if !pg_busy {
                                    run_playground_rephrase(cx);
                                }
                            }),
                        ),
                )
                .when(!pg_out.is_empty(), |d| {
                    let out_copy = pg_out.clone();
                    d.child(
                        div()
                            .p(px(13.))
                            .rounded(px(8.))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.line2)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(icon("check", 13., p.green))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.green)
                                                    .child("POLISHED OUTPUT"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .text_color(p.text)
                                            .child(pg_out),
                                    ),
                            )
                            .child(
                                button(
                                    "btn-copy-pg",
                                    p,
                                    Kind::Secondary,
                                    true,
                                    Some("copy"),
                                    Some("Copy"),
                                )
                                .on_click(move |_, _, cx| {
                                    if let Ok(mut cb) = arboard::Clipboard::new() {
                                        let _ = cb.set_text(&out_copy);
                                        crate::notify(cx, Tone::Ok, "Copied polished sentence");
                                    }
                                }),
                            ),
                    )
                }),
        )
        .into_any_element()
}

fn render_models_page(p: &Pal, cx: &App) -> AnyElement {
    let st = app(cx);
    let active = st.cfg.model;
    let dl = st.download.clone();
    let demo = st.demo_mode;
    let warm = st.server_warm;
    let has_engine = demo || llama_engine::find_llama_server().is_some();

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(h1(p, "Local Open Models (Zero Ollama)"))
                        .child(sub(
                            p,
                            "Phrasebar bundles its own Vulkan/CPU llama.cpp runner and downloads verified open-weight GGUF models directly from Hugging Face.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(pill_icon(
                            p,
                            if has_engine { Tone::Ok } else { Tone::Warn },
                            "cpu",
                            if has_engine {
                                "llama.cpp Vulkan Installed"
                            } else {
                                "Engine Auto-Downloads on Pick"
                            },
                        ))
                        .when(warm, |d| {
                            d.child(
                                button(
                                    "btn-unload-vram",
                                    p,
                                    Kind::Secondary,
                                    true,
                                    Some("power"),
                                    Some("Free GPU VRAM"),
                                )
                                .on_click(|_, _, cx| stop_local_engine(cx)),
                            )
                        }),
                ),
        )
        .when_some(dl.clone(), |d, (label, frac)| {
            let pct = (frac * 100.0).clamp(1.0, 100.0);
            d.child(
                cardbox(p)
                    .p(px(16.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(label),
                            )
                            .child(chip(p, format!("{pct:.0}%"))),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(p.surface3)
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(relative(frac.clamp(0.02, 1.0)))
                                    .h_full()
                                    .rounded_full()
                                    .bg(p.accent),
                            ),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .children(RewriteModel::ALL.iter().map(|&m| {
                    let is_selected = m == active;
                    let downloaded = demo || (is_model_downloaded(m) && has_engine);
                    let is_busy = dl.is_some();
                    let is_warm_here = warm && is_selected;

                    cardbox(p)
                        .p(px(16.))
                        .when(is_selected, |d| d.border_color(p.accent))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(14.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(280.))
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(h2(p, m.display_name()))
                                        .child(chip(p, m.size_label()))
                                        .child(pill(p, Tone::Accent, m.tag_badge(), false))
                                        .when(is_warm_here, |d| {
                                            d.child(pill(p, Tone::Ok, "Loaded in GPU", true))
                                        })
                                        .when(downloaded && !is_warm_here, |d| {
                                            d.child(pill(p, Tone::Info, "Downloaded", false))
                                        }),
                                )
                                .child(muted(p, m.subtitle())),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    button(
                                        sid(format!("model-act-{}", m.cli_slug())),
                                        p,
                                        if is_selected && is_warm_here {
                                            Kind::Secondary
                                        } else {
                                            Kind::Primary
                                        },
                                        true,
                                        Some(if downloaded { "zap" } else { "download" }),
                                        Some(if is_warm_here {
                                            "Active & Warm"
                                        } else if downloaded {
                                            "Activate & Warm"
                                        } else if is_busy {
                                            "Queued…"
                                        } else {
                                            "Download & Use"
                                        }),
                                    )
                                    .on_click(move |_, _, cx| {
                                        if !is_busy {
                                            update_cfg(cx, move |c| c.model = m);
                                            download_and_warm_model(cx, m);
                                        }
                                    }),
                                ),
                        )
                })),
        )
        .into_any_element()
}

fn render_privacy_page(window: &mut Window, p: &Pal, cx: &mut App) -> AnyElement {
    let cfg = app(cx).cfg.clone();
    let streak = crate::trigger::current_semicolon_streak();
    let tap_str = match cfg.double_tap_ms {
        0..=480 => "400",
        481..=800 => "650",
        _ => "950",
    };

    let rule_entity = text_input(
        window,
        cx,
        "custom-rule",
        &cfg.custom_rule,
        "Optional personal rule (e.g. Keep Jira IDs like SEC-142 and technical acronyms exact)...",
        Rc::new(|val, cx| {
            update_cfg(cx, move |c| c.custom_rule = val.clone());
        }),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(h1(p, "Security-First Zero-Keylogging Architecture"))
                .child(sub(
                    p,
                    "Phrasebar is engineered so normal typing, passwords, and private conversations are never monitored, buffered, or written to disk.",
                )),
        )
        .child(banner(
            p,
            Tone::Ok,
            "shield-check",
            "16-Byte ;; State Machine — Zero Character Buffer in RAM or Disk",
            "The Windows WH_KEYBOARD_LL callback stores only a 1-byte semicolon counter (0 or 1) and a timestamp. Letters, digits, symbols, and Shift+; (:) immediately reset the counter to 0 and pass straight through untouched.",
        ))
        .child(
            cardbox(p).child(rows(
                p,
                vec![
                    field(
                        p,
                        "Live ;; Counter State",
                        Some("Watch the 1-byte counter stay at 0 / 2 for every normal key"),
                        pill_icon(
                            p,
                            if streak == 0 { Tone::Neutral } else { Tone::Accent },
                            "shield-check",
                            format!("Streak: {streak} / 2 · Buffer: 0 bytes"),
                        ),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "Double-Semicolon (;;) Timing Window",
                        Some("How quickly two consecutive ; presses must arrive to trigger rephrasing"),
                        seg(
                            "seg-tap-ms",
                            p,
                            &[
                                ("400", "Fast (400 ms)"),
                                ("650", "Balanced (650 ms)"),
                                ("950", "Relaxed (950 ms)"),
                            ],
                            tap_str,
                            Rc::new(|v, cx| {
                                let ms: u64 = v.parse().unwrap_or(650);
                                update_cfg(cx, move |c| c.double_tap_ms = ms);
                            }),
                        ),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "Skip Password Fields Automatically (Win32 + Browser UIA)",
                        Some("Checks UIA CurrentIsPassword & Win32 ES_PASSWORD so web & desktop password boxes are never touched"),
                        switch("sw-skip-pw", p, cfg.skip_password_fields).on_click(
                            move |_, _, cx| {
                                let next = !cfg.skip_password_fields;
                                update_cfg(cx, move |c| c.skip_password_fields = next);
                            },
                        ),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "Keep Last Original Sentence in RAM for Tray Recovery",
                        Some("OFF by default for strict zero-retention privacy (Ctrl+Z undo always works natively in apps)"),
                        switch("sw-ram-undo", p, cfg.ram_undo_history).on_click(move |_, _, cx| {
                            let next = !cfg.ram_undo_history;
                            if !next {
                                cx.global_mut::<AppState>().last_original_ram = None;
                            }
                            update_cfg(cx, move |c| c.ram_undo_history = next);
                        }),
                    )
                    .into_any_element(),
                ],
            )),
        )
        .child(
            cardbox(p)
                .p(px(18.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(h2(p, "Personal Author Rule (Optional)"))
                .child(muted(
                    p,
                    "Add a short rule applied locally to every ;; rephrase (stored only in your local settings.json).",
                ))
                .child(input_el(&rule_entity, false)),
        )
        .into_any_element()
}

fn update_field(p: &Pal, auto_on: bool, status_label: &str) -> AnyElement {
    use crate::updater::{self, UpdateStatus};
    let st = updater::status();
    let (btn_icon, btn_label) = match &st {
        UpdateStatus::Ready { .. } => ("refresh-cw", "Restart & Update"),
        UpdateStatus::Available { .. } => ("download", "Download"),
        UpdateStatus::Checking | UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. } => {
            ("loader", "Working…")
        }
        _ => ("refresh-cw", "Check Now"),
    };
    let help = format!(
        "{status_label} · installs from GitHub Releases when you're away from the keyboard"
    );
    field(
        p,
        "Automatic Updates",
        Some(&help),
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .child(
                button(
                    "btn-update-now",
                    p,
                    if st.is_ready() { Kind::Primary } else { Kind::Secondary },
                    true,
                    Some(btn_icon),
                    Some(btn_label),
                )
                .on_click(|_, _, _| updater::on_update_clicked()),
            )
            .child(switch("sw-auto-update", p, auto_on).on_click(move |_, _, cx| {
                let next = !auto_on;
                update_cfg(cx, move |c| c.auto_update = next);
                updater::set_enabled(next);
            })),
    )
    .into_any_element()
}

fn render_system_page(p: &Pal, cx: &App) -> AnyElement {
    let st = app(cx);
    let cfg = &st.cfg;
    let autostart = st.autostart;
    let use_gpu = cfg.use_gpu;
    let auto_warm = cfg.auto_warm_on_start;
    let logs = st.logs.iter().cloned();

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(h1(p, "System, GPU & Windows Sign-In"))
                .child(sub(
                    p,
                    "Configure login autostart, Vulkan GPU acceleration, appearance, and inspect sanitized engine telemetry.",
                )),
        )
        .child(
            cardbox(p).child(rows(
                p,
                vec![
                    field(
                        p,
                        if cfg!(target_os = "macos") {
                            "Start Automatically at macOS Login"
                        } else if cfg!(target_os = "linux") {
                            "Start Automatically at Desktop Sign-In"
                        } else {
                            "Start Automatically with Windows"
                        },
                        Some("Enabled by default — launches Phrasebar silently in the system tray at login"),
                        switch("sw-autostart", p, autostart).on_click(|_, _, cx| {
                            toggle_autostart(cx);
                        }),
                    )
                    .into_any_element(),
                    update_field(p, cfg.auto_update, &st.update_label),
                    field(
                        p,
                        "Pre-Warm Open Model at Startup",
                        Some("Loads your selected GGUF model into GPU memory in the background so the first ;; is instant"),
                        switch("sw-autowarm", p, auto_warm).on_click(move |_, _, cx| {
                            let next = !auto_warm;
                            update_cfg(cx, move |c| c.auto_warm_on_start = next);
                        }),
                    )
                    .into_any_element(),
                    field(
                        p,
                        if cfg!(target_os = "macos") {
                            "Apple Metal GPU Hardware Acceleration"
                        } else {
                            "Vulkan GPU Hardware Acceleration"
                        },
                        Some(if cfg!(target_os = "macos") {
                            "Offloads GGUF layers to Apple Silicon unified Metal GPU with automatic CPU fallback"
                        } else {
                            "Offloads GGUF layers to NVIDIA, AMD, or Intel GPU with automatic CPU fallback"
                        }),
                        switch("sw-gpu", p, use_gpu).on_click(move |_, _, cx| {
                            let next = !use_gpu;
                            update_cfg(cx, move |c| c.use_gpu = next);
                        }),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "Appearance",
                        None,
                        seg(
                            "seg-theme",
                            p,
                            &[("dark", "Dark"), ("system", "System"), ("light", "Light")],
                            &cfg.theme,
                            Rc::new(|v, cx| set_theme(cx, v)),
                        ),
                    )
                    .into_any_element(),
                    field(
                        p,
                        "Local Models & Settings Folder",
                        Some(if config::is_portable_mode() {
                            "Portable mode active (phrasebar-data beside binary)"
                        } else if cfg!(target_os = "macos") {
                            "Stored locally under ~/Library/Application Support/phrasebar"
                        } else if cfg!(target_os = "linux") {
                            "Stored locally under ~/.local/share/phrasebar"
                        } else {
                            "Stored locally under %LOCALAPPDATA%\\phrasebar"
                        }),
                        button(
                            "btn-open-data",
                            p,
                            Kind::Secondary,
                            true,
                            Some("folder-open"),
                            Some("Open Folder"),
                        )
                        .on_click(|_, _, _| config::open_folder(&config::data_dir())),
                    )
                    .into_any_element(),
                ],
            )),
        )
        .child(
            cardbox(p)
                .p(px(18.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(h2(p, "Sanitized Engine Activity Log"))
                        .child(pill(p, Tone::Ok, "Zero user text logged", false)),
                )
                .child(code_block(p, logs)),
        )
        .into_any_element()
}

fn render_close_modal(p: &Pal) -> Stateful<Div> {
    div()
        .id("close-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(ca(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .child(
            cardbox(p)
                .w(px(430.))
                .p(px(22.))
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(icon("sparkles", 18., p.accent_text))
                        .child(h2(p, "Keep Phrasebar Running in the System Tray?")),
                )
                .child(muted(
                    p,
                    "Minimizing to the system tray keeps the ;; sentence rephrase shortcut ready across all your chat and browser windows.",
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(10.))
                        .child(
                            button(
                                "btn-quit-full",
                                p,
                                Kind::Danger,
                                true,
                                None,
                                Some("Quit Completely"),
                            )
                            .on_click(|_, win, cx| close_main_window(win, cx, true)),
                        )
                        .child(
                            button(
                                "btn-keep-tray",
                                p,
                                Kind::Primary,
                                true,
                                Some("check"),
                                Some("Keep in System Tray"),
                            )
                            .on_click(|_, win, cx| close_main_window(win, cx, false)),
                        ),
                ),
        )
}
