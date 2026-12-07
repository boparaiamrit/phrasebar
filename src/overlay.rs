//! Non-activating floating animated Rephrase Capsule (`WindowKind::PopUp`, `344 x 58 px`).
//! Appears right above your active text caret when `;;` triggers, displays an orbiting 8-bead
//! luminous constellation ring + central sparkle emblem + sweeping comet progress ribbon while
//! the local open model rephrases your sentence, flashes `Polished`, and vanishes smoothly.

use crate::trigger::{monitor_dpi_at, style_floating_popup_hwnds};
use crate::ui::{MONO, c, ca, icon, sans};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Instant;

pub const FLOAT_W: f32 = 344.0;
pub const FLOAT_H: f32 = 58.0;

#[derive(Clone, Debug)]
pub enum FloatStatus {
    Hidden,
    Downloading {
        model_badge: String,
        label: String,
        fraction: f32,
        anchor: (i32, i32),
    },
    Rephrasing {
        model_badge: String,
        style_label: String,
        preview: String,
        anchor: (i32, i32),
    },
    Polished {
        elapsed_ms: u64,
        preview: String,
        anchor: (i32, i32),
        hide_at: Instant,
    },
    Notice {
        title: String,
        anchor: (i32, i32),
        hide_at: Instant,
    },
}

pub struct FloatOverlayState {
    pub handle: Option<AnyWindowHandle>,
    pub status: FloatStatus,
    pub last_pos: Option<(i32, i32)>,
    pub anim_tick: u64,
}
impl Global for FloatOverlayState {}

struct FloatCapsuleView;

impl Render for FloatCapsuleView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(st) = cx.try_global::<FloatOverlayState>() else {
            return div().size_full().into_any_element();
        };
        render_animated_capsule(&st.status, st.anim_tick, true)
    }
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = clean.chars().count();
    if count <= max_chars {
        clean
    } else {
        let mut head: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
        head.push('…');
        head
    }
}

/// Render the signature animated Rephrase Orb + Dynamic-Island capsule.
/// Used both for the live floating `WindowKind::PopUp` caret window AND the live preview inside
/// Phrasebar Studio so what you preview in Studio is pixel-for-pixel identical to the caret pill!
pub fn render_animated_capsule(
    status: &FloatStatus,
    tick: u64,
    fill_window: bool,
) -> AnyElement {
    let (mode_kind, headline, badge_txt, subline, progress_opt) = match status {
        FloatStatus::Downloading {
            model_badge,
            label,
            fraction,
            ..
        } => (
            0u8,
            label.clone(),
            model_badge.clone(),
            format!("{:.0}% downloaded locally", (fraction * 100.0).clamp(1.0, 100.0)),
            Some(*fraction),
        ),
        FloatStatus::Rephrasing {
            model_badge,
            style_label,
            preview,
            ..
        } => (
            1u8,
            format!("Rephrasing · {style_label}"),
            model_badge.clone(),
            truncate_preview(preview, 36),
            None,
        ),
        FloatStatus::Polished {
            elapsed_ms,
            preview,
            ..
        } => (
            2u8,
            format!("Polished in {elapsed_ms} ms"),
            "Ctrl+Z undo".to_string(),
            truncate_preview(preview, 38),
            Some(1.0),
        ),
        FloatStatus::Notice { title, .. } => (
            3u8,
            title.clone(),
            ";;".to_string(),
            "Original sentence kept intact".to_string(),
            None,
        ),
        FloatStatus::Hidden => (
            1u8,
            "Rephrasing · Natural & Clear".to_string(),
            "Qwen2.5 1.5B".to_string(),
            "Could you check why the deploy failed…".to_string(),
            None,
        ),
    };

    let border_col = match mode_kind {
        2 => ca(0x34d39978),
        3 => ca(0xfbbf2472),
        _ => ca(0xa78bfa76),
    };

    // Animated 36x36 Constellation Sparkle Orb
    let orb = render_constellation_orb(mode_kind, tick);

    // Bottom luminous comet / progress ribbon
    let track_w = FLOAT_W - 36.0;
    let bottom_ribbon = match mode_kind {
        2 => div()
            .mx(px(18.))
            .h(px(2.5))
            .rounded_full()
            .bg(ca(0x34d39930))
            .child(div().w(px(track_w)).h_full().rounded_full().bg(c(0x34d399))),
        3 => div()
            .mx(px(18.))
            .h(px(2.5))
            .rounded_full()
            .bg(ca(0xfbbf2444)),
        0 => {
            let f = progress_opt.unwrap_or(0.1).clamp(0.04, 1.0);
            div()
                .mx(px(18.))
                .h(px(2.5))
                .rounded_full()
                .bg(ca(0xffffff14))
                .overflow_hidden()
                .child(
                    div()
                        .w(px((track_w * f).round()))
                        .h_full()
                        .rounded_full()
                        .bg(c(0x38bdf8)),
                )
        }
        _ => {
            let comet_w = 104.0f32;
            let phase = ((tick % 44) as f32) / 44.0;
            let eased = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
            let offset = (eased * (track_w - comet_w)).round();
            let comet_col = if (tick / 11) % 2 == 0 {
                c(0xa78bfa)
            } else {
                c(0x38bdf8)
            };
            div()
                .mx(px(18.))
                .h(px(2.5))
                .rounded_full()
                .bg(ca(0xffffff14))
                .overflow_hidden()
                .child(
                    div()
                        .ml(px(offset))
                        .w(px(comet_w))
                        .h_full()
                        .rounded_full()
                        .bg(comet_col),
                )
        }
    };

    let root = div()
        .when(fill_window, |d| d.size_full())
        .when(!fill_window, |d| d.w(px(FLOAT_W)).h(px(FLOAT_H)))
        .font_family(sans())
        .rounded(px(29.))
        .bg(ca(0x0f101bf4))
        .border_1()
        .border_color(border_col)
        .flex()
        .flex_col()
        .justify_between()
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .px(px(11.))
                .pt(px(4.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(orb)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(0xf8fafc))
                                        .whitespace_nowrap()
                                        .child(headline),
                                )
                                .child(
                                    div()
                                        .px(px(6.5))
                                        .h(px(17.))
                                        .rounded_full()
                                        .bg(ca(0xffffff12))
                                        .flex()
                                        .items_center()
                                        .font_family(MONO)
                                        .text_size(px(10.5))
                                        .text_color(if mode_kind == 2 {
                                            c(0x6ee7b7)
                                        } else {
                                            c(0xc4b5fd)
                                        })
                                        .whitespace_nowrap()
                                        .child(badge_txt),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(c(0x9ca3c4))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(subline),
                        ),
                ),
        )
        .child(div().pb(px(3.)).child(bottom_ribbon));

    root.into_any_element()
}

fn render_constellation_orb(mode_kind: u8, tick: u64) -> Div {
    let orb_size = 36.0f32;
    let center = orb_size * 0.5;
    let orbit_r = 12.6f32;
    let base_angle = (tick as f32) * 0.24;

    let (ring_bg, center_icon, icon_col) = match mode_kind {
        2 => (ca(0x34d39924), "check", c(0x34d399)),
        3 => (ca(0xfbbf2422), "rotate-ccw", c(0xfbbf24)),
        0 => (ca(0x38bdf822), "download", c(0x7dd3fc)),
        _ => (
            if (tick / 8) % 2 == 0 {
                ca(0x8b5cf62e)
            } else {
                ca(0x38bdf826)
            },
            "sparkles",
            if (tick / 10) % 2 == 0 {
                c(0xd8b4fe)
            } else {
                c(0x7dd3fc)
            },
        ),
    };

    let mut container = div()
        .relative()
        .size(px(orb_size))
        .flex_none()
        .rounded_full()
        .bg(ring_bg)
        .border_1()
        .border_color(ca(0xffffff18))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(center_icon, 14.5, icon_col));

    // Add 8 procedural orbiting constellation beads around the central sparkle icon
    for i in 0..8 {
        let frac = i as f32 / 8.0;
        let theta = frac * std::f32::consts::TAU + base_angle;
        // Comet trail brightness: bead 7 is brightest head, bead 0 is softest tail
        let wave = ((theta - base_angle).cos() * 0.5 + 0.5).clamp(0.0, 1.0);
        let (dot_sz, dot_col) = if mode_kind == 2 {
            (3.4, ca(0x34d399cc))
        } else if mode_kind == 3 {
            (3.0, ca(0xfbbf2499))
        } else if i == 7 {
            (5.0, c(0x7dd3fc))
        } else if i >= 5 {
            (4.2, c(0xc4b5fd))
        } else if wave > 0.45 {
            (3.2, ca(0x8b5cf6bb))
        } else {
            (2.4, ca(0x6366f155))
        };

        let cx = center + orbit_r * theta.cos() - dot_sz * 0.5;
        let cy = center + orbit_r * theta.sin() - dot_sz * 0.5;

        container = container.child(
            div()
                .absolute()
                .left(px(cx))
                .top(px(cy))
                .size(px(dot_sz))
                .rounded_full()
                .bg(dot_col),
        );
    }

    container
}

pub fn sync_float_overlay(cx: &mut App) {
    let status = cx.global::<FloatOverlayState>().status.clone();
    let expired = match &status {
        FloatStatus::Polished { hide_at, .. } | FloatStatus::Notice { hide_at, .. } => {
            Instant::now() >= *hide_at
        }
        _ => false,
    };
    if expired {
        cx.global_mut::<FloatOverlayState>().status = FloatStatus::Hidden;
        close_float_overlay(cx);
        return;
    }

    let anchor = match &status {
        FloatStatus::Hidden => {
            close_float_overlay(cx);
            return;
        }
        FloatStatus::Downloading { anchor, .. }
        | FloatStatus::Rephrasing { anchor, .. }
        | FloatStatus::Polished { anchor, .. }
        | FloatStatus::Notice { anchor, .. } => *anchor,
    };

    let scale = (monitor_dpi_at(anchor.0, anchor.1) as f32 / 96.0).clamp(1.0, 3.5);
    let phys_w = (FLOAT_W * scale).round() as i32;
    let left_px = (anchor.0 - phys_w / 2).max(12);
    let top_px = anchor.1.max(12);

    cx.global_mut::<FloatOverlayState>().anim_tick =
        cx.global::<FloatOverlayState>().anim_tick.wrapping_add(1);

    if let Some(existing) = cx.global::<FloatOverlayState>().handle {
        let moved = cx.global::<FloatOverlayState>().last_pos != Some((left_px, top_px));
        if moved {
            cx.global_mut::<FloatOverlayState>().last_pos = Some((left_px, top_px));
            style_floating_popup_hwnds(Some((left_px, top_px)));
        }
        if existing.update(cx, |_, win, _| win.refresh()).is_ok() {
            return;
        }
        cx.global_mut::<FloatOverlayState>().handle = None;
    }

    let bounds = Bounds::new(
        point(px(left_px as f32 / scale), px(top_px as f32 / scale)),
        size(px(FLOAT_W), px(FLOAT_H)),
    );
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("dev.phrasebar.pill".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    if let Ok(hnd) = cx.open_window(opts, |_win, cx| cx.new(|_| FloatCapsuleView)) {
        style_floating_popup_hwnds(Some((left_px, top_px)));
        let st = cx.global_mut::<FloatOverlayState>();
        st.handle = Some(hnd.into());
        st.last_pos = Some((left_px, top_px));
    }
}

pub fn close_float_overlay(cx: &mut App) {
    let Some(h) = cx.global_mut::<FloatOverlayState>().handle.take() else {
        return;
    };
    cx.global_mut::<FloatOverlayState>().last_pos = None;
    if h.update(cx, |_, win, _| win.remove_window()).is_err() {
        cx.defer(move |cx| {
            let _ = h.update(cx, |_, win, _| win.remove_window());
        });
    }
}
