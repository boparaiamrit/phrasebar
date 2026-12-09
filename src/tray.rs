//! Procedural 32x32 RGBA system tray icon (`;;` -> sparkle emblem across 4 live states:
//! Paused slate, Standby amber, Ready violet-indigo, Rephrasing electric cyan-violet) and menu.

use crate::config::RewriteStyle;
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayMood {
    Paused,
    Standby,
    Ready,
    Rephrasing,
}

pub enum TrayAction {
    OpenStudio,
    ToggleEnabled,
    PreviewAnimation,
    PickStyle(RewriteStyle),
    CopyLastOriginal,
    ToggleAutostart,
    OpenDataFolder,
    UpdateClicked,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    last_mood: Option<TrayMood>,
    last_tip: String,
    last_enabled: bool,
    last_autostart: bool,
    last_style: RewriteStyle,
    last_has_undo: bool,
    open_id: MenuId,
    preview_id: MenuId,
    enabled_item: CheckMenuItem,
    style_items: Vec<(RewriteStyle, CheckMenuItem)>,
    undo_item: MenuItem,
    autostart_item: CheckMenuItem,
    folder_id: MenuId,
    quit_id: MenuId,
    update_item: MenuItem,
    last_update_label: String,
}

fn make_icon(mood: TrayMood) -> Icon {
    const N: usize = 32;
    let mut rgba = vec![0u8; N * N * 4];

    for y in 0..N {
        for x in 0..N {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let qx = (fx - 16.0).abs() - 9.0;
            let qy = (fy - 16.0).abs() - 9.0;
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 6.0;
            let alpha = (0.65 - d).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }

            let t = (fx * 0.45 + fy * 0.55) / N as f32;
            let (mut r, mut g, mut b) = match mood {
                TrayMood::Paused => (
                    38.0 + 14.0 * t,
                    41.0 + 14.0 * t,
                    56.0 + 16.0 * t,
                ),
                TrayMood::Standby => (
                    146.0 + 52.0 * t,
                    82.0 + 44.0 * t,
                    16.0 + 18.0 * t,
                ),
                TrayMood::Ready => (
                    92.0 + 48.0 * t,
                    52.0 + 38.0 * t,
                    218.0 + 32.0 * t,
                ),
                TrayMood::Rephrasing => (
                    42.0 + 84.0 * t,
                    158.0 + 62.0 * t,
                    245.0 + 10.0 * t,
                ),
            };

            // Crisp white `;;` motif on the left + 4-point sparkle star on the right
            for sx in [9.5f32, 14.8f32] {
                let top_dot = ((fx - sx).hypot(fy - 12.2) - 1.75).max(0.0);
                let bot_dot = ((fx - sx + 0.35).hypot(fy - 18.0) - 1.85).max(0.0);
                let tail = ((fx - (sx - 0.85)).hypot(fy - 20.6) - 1.25).max(0.0);
                let glyph = (1.0 - top_dot.min(bot_dot).min(tail)).clamp(0.0, 1.0);
                if glyph > 0.0 {
                    r = r + (250.0 - r) * glyph;
                    g = g + (250.0 - g) * glyph;
                    b = b + (255.0 - b) * glyph;
                }
            }

            // 4-point sparkle star centered at (22.2, 14.2)
            let dx = (fx - 22.2).abs();
            let dy = (fy - 14.2).abs();
            let star_d = (dx * 0.42 + dy).min(dy * 0.42 + dx);
            let star_r = (dx.hypot(dy) / 5.4).clamp(0.0, 1.0);
            let star = ((1.45 - star_d) * (1.0 - star_r * 0.65)).clamp(0.0, 1.0);
            if star > 0.0 {
                r = r + (196.0 - r).max(0.0) * star + 55.0 * star;
                g = g + (248.0 - g).max(0.0) * star;
                b = 255.0_f32.min(b + 80.0 * star);
            }

            let idx = (y * N + x) * 4;
            rgba[idx] = r.clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0) as u8;
        }
    }

    Icon::from_rgba(rgba, N as u32, N as u32).expect("valid 32x32 tray RGBA")
}

impl Tray {
    pub fn new(enabled: bool, autostart_on: bool, style: RewriteStyle) -> Option<Self> {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open Phrasebar Studio", true, None);
        let enabled_item =
            CheckMenuItem::new("Enable ;; Sentence Rephrase", true, enabled, None);
        let preview_item = MenuItem::new("Preview Floating Animation", true, None);

        let style_menu = Submenu::new("Rephrase Tone", true);
        let mut style_items = Vec::new();
        for st in RewriteStyle::ALL {
            let item = CheckMenuItem::new(st.label(), true, st == style, None);
            let _ = style_menu.append(&item);
            style_items.push((st, item));
        }

        let undo_item = MenuItem::new("Copy Original Before Last ;;", false, None);
        let autostart_item =
            CheckMenuItem::new("Start at Windows Sign-In", true, autostart_on, None);
        let folder_item = MenuItem::new("Open Models & Settings Folder", true, None);
        let update_item = MenuItem::new("Check for Updates", true, None);
        let quit_item = MenuItem::new("Quit Phrasebar", true, None);

        let sep1 = PredefinedMenuItem::separator();
        let sep2 = PredefinedMenuItem::separator();
        let sep3 = PredefinedMenuItem::separator();

        let _ = menu.append_items(&[
            &open_item,
            &preview_item,
            &sep1,
            &enabled_item,
            &style_menu,
            &undo_item,
            &sep2,
            &autostart_item,
            &update_item,
            &folder_item,
            &sep3,
            &quit_item,
        ]);

        let mood = if enabled {
            TrayMood::Ready
        } else {
            TrayMood::Paused
        };
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Phrasebar · Type ;; at the end of any sentence to rephrase")
            .with_icon(make_icon(mood))
            .build()
            .ok()?;

        Some(Self {
            icon,
            last_mood: Some(mood),
            last_tip: String::new(),
            last_enabled: enabled,
            last_autostart: autostart_on,
            last_style: style,
            last_has_undo: false,
            open_id: open_item.id().clone(),
            preview_id: preview_item.id().clone(),
            enabled_item,
            style_items,
            undo_item,
            autostart_item,
            folder_id: folder_item.id().clone(),
            quit_id: quit_item.id().clone(),
            update_item,
            last_update_label: String::new(),
        })
    }

    /// Keep the tray "Check for Updates" entry in sync with the background updater.
    pub fn sync_update(&mut self, label: &str) {
        if label != self.last_update_label {
            self.update_item.set_text(label);
            self.last_update_label = label.to_string();
        }
    }

    pub fn sync(
        &mut self,
        mood: TrayMood,
        tip: &str,
        enabled: bool,
        autostart_on: bool,
        style: RewriteStyle,
        has_undo: bool,
    ) {
        if self.last_mood != Some(mood) {
            let _ = self.icon.set_icon(Some(make_icon(mood)));
            self.last_mood = Some(mood);
        }
        if self.last_tip != tip {
            let _ = self.icon.set_tooltip(Some(tip));
            self.last_tip = tip.to_string();
        }
        if self.last_enabled != enabled {
            self.enabled_item.set_checked(enabled);
            self.last_enabled = enabled;
        }
        if self.last_autostart != autostart_on {
            self.autostart_item.set_checked(autostart_on);
            self.last_autostart = autostart_on;
        }
        if self.last_style != style {
            for (st, item) in &self.style_items {
                item.set_checked(*st == style);
            }
            self.last_style = style;
        }
        if self.last_has_undo != has_undo {
            self.undo_item.set_enabled(has_undo);
            self.last_has_undo = has_undo;
        }
    }

    pub fn poll(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                out.push(TrayAction::OpenStudio);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            let id = ev.id;
            if id == self.open_id {
                out.push(TrayAction::OpenStudio);
            } else if id == self.preview_id {
                out.push(TrayAction::PreviewAnimation);
            } else if id == *self.enabled_item.id() {
                out.push(TrayAction::ToggleEnabled);
            } else if id == *self.undo_item.id() {
                out.push(TrayAction::CopyLastOriginal);
            } else if id == *self.autostart_item.id() {
                out.push(TrayAction::ToggleAutostart);
            } else if id == self.folder_id {
                out.push(TrayAction::OpenDataFolder);
            } else if id == *self.update_item.id() {
                out.push(TrayAction::UpdateClicked);
            } else if id == self.quit_id {
                out.push(TrayAction::Quit);
            } else {
                for (st, item) in &self.style_items {
                    if id == *item.id() {
                        out.push(TrayAction::PickStyle(*st));
                        break;
                    }
                }
            }
        }
        out
    }
}
