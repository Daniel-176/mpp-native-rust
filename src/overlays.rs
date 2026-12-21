use crate::app::*;
use crate::i18n::LANGS;
use crate::model::*;
use crate::anim;
use crate::config::Config;
use crate::theme::Theme;
use crate::ui::{shadow_text, text_w};
use eframe::egui::{
    self, pos2, vec2, Align2, Area, Color32, Context, CursorIcon, FontId, Frame, Id, Margin, Order, Rect, RichText,
    ScrollArea, Sense, Shadow, Stroke, StrokeKind,
};
use serde_json::json;

const WHITE: Color32 = Color32::WHITE;

/// Drop-down list that opens on the `Order::Tooltip` layer, like the dialog itself. `egui::ComboBox` always opens its
/// popup on `Order::Foreground`, which is drawn *behind* the modal dialog. Returns the index picked this frame.
fn dropdown(ui: &mut egui::Ui, id: &str, min_width: f32, size: f32, current: &str, items: &[&str]) -> Option<usize> {
    let popup_id = Id::new(("dropdown", id));
    let open = ui.data(|d| d.get_temp::<bool>(popup_id)).unwrap_or(false);
    let btn = ui.add(egui::Button::new(RichText::new(format!("{current}  \u{25be}")).size(size)).min_size(vec2(min_width, 0.0)));
    let mut open_now = open;
    if btn.clicked() {
        open_now = !open;
    }
    let mut picked = None;
    if open_now {
        let open_p = anim::open_progress(ui.ctx(), id, 0.14);
        let area = Area::new(popup_id).order(Order::Tooltip).fade_in(false).fixed_pos(btn.rect.left_bottom() + vec2(0.0, 2.0 - (1.0 - open_p) * 6.0)).show(ui.ctx(), |ui| {
            ui.set_opacity(open_p);
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width((btn.rect.width() - 12.0).max(0.0));
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ScrollArea::vertical().auto_shrink([true, true]).max_height(240.0).show(ui, |ui| {
                    for (i, it) in items.iter().enumerate() {
                        if ui.selectable_label(*it == current, RichText::new(*it).size(size)).clicked() {
                            picked = Some(i);
                        }
                    }
                });
            });
        });
        let clicked_outside = ui.ctx().input(|i| {
            i.pointer.primary_clicked() && i.pointer.interact_pos().map_or(false, |p| !area.response.rect.contains(p) && !btn.rect.contains(p))
        });
        if picked.is_some() || clicked_outside || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            open_now = false;
        }
    }
    if open_now != open {
        ui.data_mut(|d| d.insert_temp(popup_id, open_now));
    }
    picked
}

/// `.dialog { height: 100px }` plus the per-dialog overrides in screen.css (content height, without padding)
fn dlg_height(id: &str) -> f32 {
    match id {
        "roomset" => 400.0,
        "localstorage" => 450.0,
        "client" => 330.0,
        "account" => 300.0,
        "lang" => 80.0,
        "tokenprompt" => 200.0,
        _ => 100.0,
    }
}

const DLG_PAD: &str = "dlg_pad";

/// `#modal .bg`: translucent backdrop over the whole window (blurred first when the theme asks for it). True if clicked.
fn backdrop(ctx: &Context, id: &str) -> bool {
    let screen = ctx.screen_rect();
    let th = Theme::current(ctx);
    let mut clicked = false;
    Area::new(Id::new((id, "bg"))).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        if th.modal_blur {
            ui.painter().add(crate::blur::shape(ctx, r));
        }
        // fades in with the dialog
        let p = anim::open_progress(ctx, &format!("bg-{id}"), 0.2);
        ui.painter().rect_filled(r, 0.0, th.modal_bg.gamma_multiply(p));
        clicked = resp.clicked();
    });
    clicked
}

/// CSS `text-shadow: <shadow> 1px 1px` is inherited by every label inside a dialog or notification. egui labels have no
/// shadow, so put an offset copy of each text shape drawn in `text` colour (inputs and buttons use other colours) under it.
fn add_text_shadows(ctx: &Context, layer: egui::LayerId, from: usize, texts: &[Color32], shadow: Color32) {
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx().0;
        for i in from..end {
            list.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                let orig = std::mem::replace(&mut cs.shape, egui::Shape::Noop);
                if let egui::Shape::Text(t) = &orig {
                    let section = t.galley.job.sections.first().map(|s| s.format.color).unwrap_or(t.fallback_color);
                    let section = if section == Color32::PLACEHOLDER { t.fallback_color } else { section };
                    if texts.contains(&t.override_text_color.unwrap_or(section)) {
                        let mut s = t.clone();
                        s.pos += vec2(1.0, 1.0);
                        s.override_text_color = Some(shadow);
                        cs.shape = egui::Shape::Vec(vec![egui::Shape::Text(s), orig]);
                        return;
                    }
                }
                cs.shape = orig;
            });
        }
    });
}

enum SettingsAction {
    None,
    Close,
    /// close the dialog and press this bottom-bar button (language, account)
    Button(&'static str),
}

/// Section title inside a settings tab: small caps in the accent colour (modern) or the underlined heading.
fn section_label(ui: &mut egui::Ui, th: &Theme, text: &str) {
    if th.modern_modals {
        ui.add_space(6.0);
        ui.label(RichText::new(text.to_uppercase()).size(11.5).color(th.accent.gamma_multiply(0.85)));
        ui.add_space(2.0);
    } else {
        ui.label(RichText::new(text).size(16.0).underline().color(th.dialog_heading));
    }
}

const ACCENTS: [&str; 8] = ["#4a90e2", "#ff5a00", "#3f9a5a", "#9b59b6", "#e84393", "#e2b100", "#1aa8a8", "#e74c4c"];

/// The Settings dialog: title bar, tabs with a sliding underline, the tab's settings and a footer. Changes are written to
/// `cfg` as they are made (the caller saves them), so Ok only closes it.
fn settings_modal(ctx: &Context, th: &Theme, cfg: &mut Config, tr: &dyn Fn(&str) -> String, ok_text: &str) -> SettingsAction {
    const W: f32 = 520.0;
    const H: f32 = 440.0;
    let screen = ctx.screen_rect();
    let mut action = SettingsAction::None;
    if backdrop(ctx, "client") {
        action = SettingsAction::Close;
    }
    let p = anim::open_progress(ctx, "dlg-client", 0.18);
    let min = pos2(screen.center().x - W / 2.0 - 10.0, screen.center().y - H / 2.0 + (1.0 - p) * 14.0);
    Area::new(Id::new(("client", "dlg"))).order(Order::Tooltip).fade_in(false).fixed_pos(min).show(ctx, |ui| {
        ui.set_opacity(p);
        let (layer, shadow_from) = (ui.layer_id(), ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0));
        Frame::new()
            .fill(th.dialog_fill)
            .stroke(Stroke::new(1.0_f32, th.dialog_stroke))
            .corner_radius(if th.modern_modals { 12.0 } else { 4.0 })
            .inner_margin(Margin::same(10))
            .shadow(Shadow { offset: [0, if th.modern_modals { 8 } else { 0 }], blur: th.dialog_glow, spread: 0, color: Color32::BLACK })
            .show(ui, |ui| {
                ui.set_width(W);
                ui.set_height(H);
                let pad = ui.max_rect().expand(10.0);
                ui.set_clip_rect(pad.intersect(ui.clip_rect()));
                ui.data_mut(|d| d.insert_temp(Id::new(DLG_PAD), pad));
                if th.modern_modals {
                    modern_visuals(ui, th);
                } else {
                    let v = ui.visuals_mut();
                    v.override_text_color = Some(th.dialog_text);
                    v.extreme_bg_color = Color32::WHITE;
                    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x76, 0x76, 0x76));
                    v.widgets.inactive.corner_radius = egui::CornerRadius::same(2);
                    v.widgets.hovered.corner_radius = egui::CornerRadius::same(2);
                    v.selection.stroke = Stroke::new(2.0_f32, Color32::from_rgb(0x10, 0x6f, 0xe6));
                }
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if modern_header(ui, th, &tr("Settings")) {
                    action = SettingsAction::Close;
                }

                // tabs
                let tabs = [tr("Chat"), tr("Piano"), tr("Appearance"), tr("Misc"), tr("Account")];
                let cur: usize = ui.data(|d| d.get_temp(Id::new("settings_tab"))).unwrap_or(0).min(tabs.len() - 1);
                let tab_col = if th.dialog_heading != th.dialog_text { th.dialog_heading } else { th.accent };
                let (row, _) = ui.allocate_exact_size(vec2(W, 32.0), Sense::hover());
                let tp = ui.painter().clone();
                tp.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(1.0_f32, Color32::from_white_alpha(28)));
                let (mut x, mut new_cur, mut target) = (row.min.x + 4.0, cur, (row.min.x, 40.0));
                for (i, label) in tabs.iter().enumerate() {
                    let w = text_w(&tp, label, 14.0) + 24.0;
                    let r = Rect::from_min_size(pos2(x, row.min.y), vec2(w, 32.0));
                    let resp = ui.interact(r, Id::new(("settings_tab_btn", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    let hot = anim::toggle(ctx, Id::new(("settings_tab_hot", i)), resp.hovered() || i == cur, 0.15);
                    let col = anim::mix(th.dialog_text.gamma_multiply(0.6), th.dialog_text, hot);
                    tp.text(r.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, label, FontId::proportional(14.0), col);
                    if resp.clicked() {
                        new_cur = i;
                    }
                    if i == cur {
                        target = (r.min.x, w);
                    }
                    x += w + 2.0;
                }
                // the underline slides to the selected tab
                let ux = ctx.animate_value_with_time(Id::new("settings_tab_x"), target.0, 0.18);
                let uw = ctx.animate_value_with_time(Id::new("settings_tab_w"), target.1, 0.18);
                tp.rect_filled(Rect::from_min_size(pos2(ux, row.max.y - 2.0), vec2(uw, 2.0)), 1.0, tab_col);
                if new_cur != cur {
                    ui.data_mut(|d| d.insert_temp(Id::new("settings_tab"), new_cur));
                }
                ui.add_space(8.0);

                // the tab's settings
                let card_h = H - 40.0 - 32.0 - 8.0 - 72.0;
                Frame::new()
                    .fill(if th.modern_modals { Color32::from_white_alpha(9) } else { Color32::TRANSPARENT })
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(W - 24.0, card_h - 24.0));
                        ScrollArea::vertical().id_salt(("settings_scroll", cur)).auto_shrink([false, false]).max_height(card_h - 24.0).show(ui, |ui| match cur {
                            0 => {
                                web_checkbox(ui, &mut cfg.show_timestamps, tr("Show timestamps in chat:"), 14.0);
                                web_checkbox(ui, &mut cfg.show_ids, tr("Show user IDs in chat:"), 14.0);
                                web_checkbox(ui, &mut cfg.no_chat_colors, tr("No chat colors:"), 14.0);
                                web_checkbox(ui, &mut cfg.hide_chat, tr("Hide chat:"), 14.0);
                                web_checkbox(ui, &mut cfg.markdown, "Render markdown:", 14.0);
                            }
                            1 => {
                                web_checkbox(ui, &mut cfg.show_piano_notes, tr("Show piano notes:"), 14.0);
                                web_checkbox(ui, &mut cfg.hide_piano, tr("Hide piano:"), 14.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Highlighted notes:").size(14.0));
                                    let cur = if cfg.highlight_scale_notes.is_empty() { "No highlighted notes".to_string() } else { cfg.highlight_scale_notes.clone() };
                                    let mut items: Vec<&str> = vec!["No highlighted notes"];
                                    items.extend(crate::piano::SCALES.iter().map(|(n, _)| *n));
                                    if let Some(i) = dropdown(ui, "hl_scale", 170.0, 13.0, &cur, &items) {
                                        cfg.highlight_scale_notes = if i == 0 { String::new() } else { items[i].to_string() };
                                    }
                                });
                            }
                            2 => {
                                section_label(ui, th, "Theme");
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Theme:").size(14.0));
                                    let cur = crate::theme::ThemeId::from_key(&cfg.theme);
                                    let labels: Vec<&str> = crate::theme::ThemeId::ALL.iter().map(|t| t.label()).collect();
                                    if let Some(i) = dropdown(ui, "theme", 150.0, 13.0, cur.label(), &labels) {
                                        cfg.theme = crate::theme::ThemeId::ALL[i].key().to_string();
                                    }
                                });
                                if th.modern_modals {
                                    ui.add_space(8.0);
                                    section_label(ui, th, "UI color");
                                    ui.label(RichText::new("Used for highlights, selections, switches and the active tab.").size(12.0).color(th.dialog_text.gamma_multiply(0.65)));
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        for hex in ACCENTS {
                                            let (r, resp) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::click());
                                            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                            let hot = anim::toggle(ctx, Id::new(("accent_hot", hex)), resp.hovered(), 0.15);
                                            let rr = r.expand(hot * 2.0);
                                            ui.painter().rect_filled(rr, 6.0, parse_color(hex));
                                            if cfg.accent.eq_ignore_ascii_case(hex) {
                                                ui.painter().rect_stroke(rr.expand(2.0), 7.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Outside);
                                            }
                                            if resp.clicked() {
                                                cfg.accent = hex.to_string();
                                            }
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Custom (hex)").size(14.0));
                                        ui.add(egui::TextEdit::singleline(&mut cfg.accent).desired_width(90.0).font(FontId::monospace(13.0)));
                                        let (r, _) = ui.allocate_exact_size(vec2(28.0, 22.0), Sense::hover());
                                        ui.painter().rect_filled(r, 5.0, parse_color(&cfg.accent));
                                    });
                                }
                                ui.add_space(8.0);
                                section_label(ui, th, "Display");
                                web_checkbox(ui, &mut cfg.force_dark_bg, tr("Force dark background:"), 14.0);
                                web_checkbox(ui, &mut cfg.hide_cursors, tr("Hide all cursors:"), 14.0);
                            }
                            3 => {
                                web_checkbox(ui, &mut cfg.hide_bots, tr("Hide all bots:"), 14.0);
                                ui.add_space(8.0);
                                section_label(ui, th, "Language");
                                if ui.button(RichText::new("Change language...").size(13.0)).clicked() {
                                    action = SettingsAction::Button("lang");
                                }
                            }
                            _ => {
                                ui.label(RichText::new("Sign in with a token to use your account's name and color.").size(13.0));
                                ui.add_space(6.0);
                                if ui.button(RichText::new("Account settings...").size(13.0)).clicked() {
                                    action = SettingsAction::Button("account");
                                }
                            }
                        });
                    });

                // footer
                let p = ui.painter().clone();
                p.text(pos2(pad.min.x + 22.0, pad.max.y - 22.0), Align2::LEFT_CENTER, tr("Changes apply right away."), FontId::proportional(12.0), th.dialog_text.gamma_multiply(0.6));
                if yellow_button(ui, ok_text) {
                    action = SettingsAction::Close;
                }
            });
        if !th.modern_modals {
            add_text_shadows(ctx, layer, shadow_from, &[th.dialog_text, th.dialog_heading], th.dialog_shadow);
        }
    });
    action
}

enum RoomAction {
    None,
    Close,
    Join(String),
    New,
}

/// mppnet-experimental `#room-list` (screen.css + rooms.ts): a 520x560 dialog with a sort row, the rooms (green
/// background from 3 players up, gold marker on the most popular one) and a Close bar. Bot counts come from a
/// server-specific HTTP API in the web client and are not shown here.
fn room_list_modal(ctx: &Context, th: &Theme, channels: &[ChannelInfo], icons: (egui::TextureId, egui::TextureId), sort: &mut String) -> RoomAction {
    let screen = ctx.screen_rect();
    let mut action = RoomAction::None;
    if backdrop(ctx, "roomlist") || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        action = RoomAction::Close;
    }
    // `#room-list { left: 220px }` on top of `.dialog { margin-left: -200px }`; `margin-top: -280px`
    let min = pos2(20.0, screen.center().y - 280.0);
    let (hi, white) = (Color32::from_rgb(0xdd, 0xdd, 0xdd), Color32::WHITE);
    Area::new(Id::new("roomlist_dlg")).order(Order::Tooltip).fixed_pos(min).show(ctx, |ui| {
        let (layer, shadow_from) = (ui.layer_id(), ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0));
        Frame::new()
            .fill(th.dialog_fill)
            .stroke(Stroke::new(1.0_f32, th.dialog_stroke))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .shadow(Shadow { offset: [0, 4], blur: 24, spread: 0, color: Color32::from_black_alpha(153) })
            .show(ui, |ui| {
                ui.set_width(520.0);
                ui.set_height(560.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let painter = ui.painter().clone();

                // `#room-list > p`
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new("ROOMS").size(15.0).color(hi));
                });
                ui.add_space(6.0);

                // `.room-sort-row`
                // allocate_exact_size advances the layout cursor (allocate_rect doesn't), so the entries start below the row
                let (row, _) = ui.allocate_exact_size(vec2(520.0, 36.0), Sense::hover());
                painter.rect_filled(row, 0.0, Color32::from_rgb(0x2a, 0x2a, 0x2a));
                painter.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(1.0_f32, Color32::from_rgb(0x44, 0x44, 0x44)));
                painter.text(pos2(row.min.x + 10.0, row.center().y), Align2::LEFT_CENTER, "Sort:", FontId::proportional(11.0), Color32::from_rgb(0x99, 0x99, 0x99));
                let sort_w = text_w(&painter, "Sort:", 11.0);
                let sel_rect = Rect::from_min_size(pos2(row.min.x + 10.0 + sort_w + 6.0, row.min.y + 6.0), vec2(120.0, 24.0));
                let modes = ["Popularity", "Name", "Capacity"];
                let keys = ["popularity", "name", "capacity"];
                let cur = keys.iter().position(|k| *k == sort.as_str()).unwrap_or(0);
                // a detached child Ui: `scope_builder` would allocate its (small) rect in the parent and pull the layout
                // cursor back up into the sort row, so the first room overlapped it
                {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sel_rect));
                    let ui = &mut child;
                    let v = ui.visuals_mut();
                    v.override_text_color = Some(Color32::from_rgb(0xcc, 0xcc, 0xcc));
                    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                        w.weak_bg_fill = Color32::from_rgb(0x1e, 0x1e, 0x1e);
                        w.bg_fill = Color32::from_rgb(0x1e, 0x1e, 0x1e);
                        w.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x55, 0x55, 0x55));
                        w.corner_radius = egui::CornerRadius::same(4);
                    }
                    if let Some(i) = dropdown(ui, "room_sort", 90.0, 11.0, modes[cur], &modes) {
                        *sort = keys[i].to_string();
                    }
                }
                // `.new`
                let nw = text_w(&painter, "+ New Room", 11.0) + 24.0;
                let nr = Rect::from_min_size(pos2(row.max.x - 10.0 - nw, row.center().y - 11.0), vec2(nw, 22.0));
                let nresp = ui.interact(nr, Id::new("roomlist_new"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                painter.rect_filled(nr, 4.0, if nresp.hovered() { Color32::from_rgb(0x3a, 0x7a, 0x3a) } else { Color32::from_rgb(0x2d, 0x5a, 0x2d) });
                painter.rect_stroke(nr, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(0x3a, 0x7a, 0x3a)), StrokeKind::Inside);
                painter.text(nr.center(), Align2::CENTER_CENTER, "+ New Room", FontId::proportional(11.0), Color32::from_rgb(0xaa, 0xff, 0xaa));
                if nresp.clicked() {
                    action = RoomAction::New;
                }

                // `#room-list-entries`
                let mut rooms: Vec<&ChannelInfo> = channels.iter().collect();
                match sort.as_str() {
                    "name" => rooms.sort_by(|a, b| a.id.to_lowercase().cmp(&b.id.to_lowercase())),
                    "capacity" => rooms.sort_by(|a, b| {
                        let cap = |c: &ChannelInfo| c.count as f64 / c.limit().max(1) as f64;
                        cap(b).partial_cmp(&cap(a)).unwrap_or(std::cmp::Ordering::Equal)
                    }),
                    _ => rooms.sort_by(|a, b| b.count.cmp(&a.count)),
                }
                // `mostPopularRoom` (defaults to the lobby until a room has players)
                let (mut cheez, mut best) = ("lobby", 0);
                for c in channels {
                    if c.count > best {
                        best = c.count;
                        cheez = c.id.as_str();
                    }
                }
                let last = rooms.len().saturating_sub(1);
                ScrollArea::vertical().id_salt("roomlist_entries").max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, c) in rooms.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        let is_cheez = c.id == cheez;
                        let inline_bg = if c.count >= 10 {
                            Some(Color32::from_rgb(0x44, 0xaa, 0x44))
                        } else if c.count >= 5 {
                            Some(Color32::from_rgb(0x44, 0x99, 0x44))
                        } else if c.count >= 3 {
                            Some(Color32::from_rgb(0x44, 0x66, 0x44))
                        } else {
                            None
                        };
                        // `transition: background 0.15s` on hover
                        let base = inline_bg.or(if is_cheez { Some(Color32::from_rgb(0x3a, 0x3a, 0x1a)) } else { None });
                        let ht = anim::toggle(ctx, Id::new(("room_row_hover", i)), resp.hovered(), 0.15);
                        let bg = if ht > 0.01 { Some(anim::mix(base.unwrap_or(Color32::TRANSPARENT), Color32::from_rgb(0x3a, 0x3a, 0x3a), ht)) } else { base };
                        let p = ui.painter();
                        if let Some(bg) = bg {
                            p.rect_filled(r, 0.0, bg);
                        }
                        if is_cheez {
                            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, Color32::from_rgb(0xff, 0xd7, 0x00));
                        }
                        if i != last {
                            p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0_f32, Color32::from_white_alpha(10)));
                        }
                        let col = if c.flag("lobby") {
                            Color32::from_rgb(0xee, 0xff, 0xbb)
                        } else if !c.settings.get("visible").and_then(|v| v.as_bool()).unwrap_or(true) {
                            th.room_hidden
                        } else {
                            white
                        };
                        let tx = r.min.x + 10.0 + if is_cheez { 3.0 } else { 0.0 };
                        shadow_text(p, pos2(tx, r.center().y), Align2::LEFT_CENTER, &format!("{}/{} {}", c.count, c.limit(), c.id), 13.0, col);
                        let mut ix = r.max.x - 22.0;
                        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        if !c.chat_enabled() {
                            p.image(icons.0, Rect::from_min_size(pos2(ix, r.center().y - 6.0), vec2(12.0, 12.0)), uv, WHITE);
                            ix -= 14.0;
                        }
                        if c.flag("crownsolo") {
                            p.image(icons.1, Rect::from_min_size(pos2(ix, r.center().y - 6.0), vec2(12.0, 12.0)), uv, WHITE);
                        }
                        if resp.clicked() {
                            action = RoomAction::Join(c.id.clone());
                        }
                    }
                });

                // `#room-list-close`
                let (cr, cresp) = ui.allocate_exact_size(vec2(520.0, 28.0), Sense::click());
                let cresp = cresp.on_hover_cursor(CursorIcon::PointingHand);
                painter.rect_filled(cr, 0.0, if cresp.hovered() { Color32::from_rgb(0x44, 0x44, 0x44) } else { Color32::from_rgb(0x33, 0x33, 0x33) });
                painter.line_segment([cr.left_top(), cr.right_top()], Stroke::new(1.0_f32, Color32::from_rgb(0x55, 0x55, 0x55)));
                painter.text(cr.center(), Align2::CENTER_CENTER, "CLOSE", FontId::proportional(13.0), if cresp.hovered() { white } else { Color32::from_rgb(0xcc, 0xcc, 0xcc) });
                if cresp.clicked() {
                    action = RoomAction::Close;
                }
            });
        add_text_shadows(ctx, layer, shadow_from, &[th.dialog_text, th.dialog_heading], th.dialog_shadow);
    });
    action
}

/// `.dialog`: 400px wide content box + 10px padding + 1px #555 border, `left: 50%; margin-left: -200px;
/// margin-top: -height/2`, `overflow: hidden`, on the blue translucent `#modal .bg`. Returns true if the backdrop was clicked.
/// Title of a dialog in the modern (NextFrontend) skin.
fn modal_title(id: &str) -> &'static str {
    match id {
        "motd" => "Message of the Day",
        "newroom" => "New Room",
        "rename" => "Rename",
        "roomset" => "Room Settings",
        "lang" => "Language",
        "tokenprompt" => "Sign In",
        "localstorage" => "Saved Settings",
        "account" => "Account",
        _ => "Settings",
    }
}

/// Flat controls for the modern skin: rounded, subtle borders, accent on focus and selection.
fn modern_visuals(ui: &mut egui::Ui, th: &Theme) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(th.dialog_text);
    v.extreme_bg_color = Color32::from_black_alpha(110);
    v.selection.bg_fill = th.accent.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.5_f32, th.accent);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = egui::CornerRadius::same(6);
        w.weak_bg_fill = Color32::from_white_alpha(14);
        w.bg_fill = Color32::from_white_alpha(14);
    }
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(30));
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, th.accent.gamma_multiply(0.8));
    v.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(24);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, th.accent);
}

/// Title row of the modern skin: the dialog name and a close button. True when closed.
fn modern_header(ui: &mut egui::Ui, th: &Theme, title: &str) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = ui.painter().clone();
    p.text(pos2(row.min.x + 10.0, row.center().y), Align2::LEFT_CENTER, title, FontId::proportional(21.0), th.dialog_text);
    let xr = Rect::from_center_size(pos2(row.max.x - 14.0, row.center().y), vec2(26.0, 26.0));
    let resp = ui.interact(xr, Id::new(("modal_close", title)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let t = anim::toggle(ui.ctx(), Id::new(("modal_close_hover", title)), resp.hovered(), 0.15);
    p.rect_filled(xr, 6.0, Color32::from_rgba_unmultiplied(0xe7, 0x4c, 0x4c, (60.0 * t) as u8));
    let c = anim::mix(Color32::from_rgb(0xd0, 0x55, 0x5f), Color32::from_rgb(0xff, 0x6b, 0x6b), t);
    let m = xr.center();
    let s = Stroke::new(2.0_f32, c);
    p.line_segment([m + vec2(-5.0, -5.0), m + vec2(5.0, 5.0)], s);
    p.line_segment([m + vec2(-5.0, 5.0), m + vec2(5.0, -5.0)], s);
    resp.clicked()
}

fn modal(ctx: &Context, id: &str, _width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let screen = ctx.screen_rect();
    let th = Theme::current(ctx);
    let mut closed = backdrop(ctx, id);
    let head = if th.modern_modals { 40.0 } else { 0.0 };
    let h = dlg_height(id) + head;
    let p = anim::open_progress(ctx, &format!("dlg-{id}"), 0.18);
    let min = pos2(screen.center().x - 200.0, screen.center().y - h / 2.0 + (1.0 - p) * 14.0);
    Area::new(Id::new((id, "dlg"))).order(Order::Tooltip).fade_in(false).fixed_pos(min).show(ctx, |ui| {
        ui.set_opacity(p);
        let (layer, shadow_from) = (ui.layer_id(), ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0));
        Frame::new()
            .fill(th.dialog_fill)
            .stroke(Stroke::new(1.0_f32, th.dialog_stroke))
            .corner_radius(if th.modern_modals { 12.0 } else { 4.0 })
            .inner_margin(Margin::same(10))
            .shadow(Shadow { offset: [0, if th.modern_modals { 8 } else { 0 }], blur: th.dialog_glow, spread: 0, color: Color32::BLACK })
            .show(ui, |ui| {
                ui.set_width(400.0);
                ui.set_height(h);
                // overflow: hidden clips at the padding box
                let pad = ui.max_rect().expand(10.0);
                ui.set_clip_rect(pad.intersect(ui.clip_rect()));
                ui.data_mut(|d| d.insert_temp(Id::new(DLG_PAD), pad));
                if th.modern_modals {
                    modern_visuals(ui, &th);
                    if modern_header(ui, &th, modal_title(id)) {
                        closed = true;
                    }
                    Frame::new().fill(Color32::from_white_alpha(9)).corner_radius(8.0).inner_margin(Margin::same(10)).show(ui, |ui| {
                        ScrollArea::vertical().auto_shrink([false, false]).max_height(h - head - 30.0).show(ui, |ui| add(ui));
                    });
                } else {
                    {
                        let v = ui.visuals_mut();
                        v.override_text_color = Some(th.dialog_text);
                        // browser-default <input>: white field, thin grey border, blue focus ring
                        v.extreme_bg_color = Color32::WHITE;
                        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x76, 0x76, 0x76));
                        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x4f, 0x4f, 0x4f));
                        v.widgets.inactive.corner_radius = egui::CornerRadius::same(2);
                        v.widgets.hovered.corner_radius = egui::CornerRadius::same(2);
                        v.selection.stroke = Stroke::new(2.0_f32, Color32::from_rgb(0x10, 0x6f, 0xe6));
                    }
                    // `.dialog p { margin: 10px }`
                    Frame::new().inner_margin(Margin { left: 10, right: 10, top: 10, bottom: 0 }).show(ui, |ui| {
                        ScrollArea::vertical().auto_shrink([false, false]).max_height(h - 10.0).show(ui, |ui| add(ui));
                    });
                }
            });
        if !th.modern_modals {
            add_text_shadows(ctx, layer, shadow_from, &[th.dialog_text, th.dialog_heading], th.dialog_shadow);
        }
    });
    closed
}

/// `.dialog .submit`: yellow button pinned to the bottom-right corner of the padding box (`bottom/right: -10px`),
/// so only its top-left part is visible. `padding: 7px 40px 20px 30px; font-size: 20px; text-shadow: #444 2px 2px 2px`.
fn yellow_button(ui: &mut egui::Ui, text: &str) -> bool {
    let pad: Rect = ui.data(|d| d.get_temp(Id::new(DLG_PAD))).unwrap_or_else(|| ui.max_rect());
    let font = FontId::proportional(20.0);
    let painter = ui.painter().clone();
    let txt = Theme::current(ui.ctx()).submit_text;
    let galley = painter.layout_no_wrap(text.to_string(), font.clone(), txt);
    let (w, h) = (30.0 + galley.size().x + 40.0, 7.0 + galley.size().y + 20.0);
    let rect = Rect::from_min_size(pos2(pad.max.x + 10.0 - w, pad.max.y + 10.0 - h), vec2(w, h));
    let vis = rect.intersect(pad);
    let id = Id::new(("submit", text));
    let resp = ui.interact(vis, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.25);
    let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    let p = painter.with_clip_rect(vis);
    p.rect_filled(rect, 4.0, Color32::from_rgb(lerp(0xff, 0xff), lerp(0xee, 0xff), lerp(0x44, 0x88)));
    // box-shadow: inset 0 0 4px #000
    for (i, a) in [90u8, 55, 25].into_iter().enumerate() {
        p.rect_stroke(rect.shrink(i as f32), 4.0, Stroke::new(1.0_f32, Color32::from_black_alpha(a)), StrokeKind::Inside);
    }
    let tp = rect.min + vec2(30.0, 7.0);
    p.galley(tp + vec2(2.0, 2.0), painter.layout_no_wrap(text.to_string(), font, Color32::from_rgba_unmultiplied(0x44, 0x44, 0x44, 150)), Color32::BLACK);
    p.galley(tp, galley, txt);
    resp.clicked()
}

fn label20(ui: &mut egui::Ui, s: &str) {
    ui.label(RichText::new(s).size(20.0));
}

/// `<input type=text>` as the browser draws it (`.dialog input.text { font-size: 20px }`).
fn web_edit(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .font(FontId::proportional(20.0))
        .text_color(Color32::BLACK)
        .background_color(Color32::WHITE)
        .margin(Margin::symmetric(3, 2))
}

fn hint(s: impl Into<String>) -> RichText {
    RichText::new(s).color(Color32::from_rgb(0x75, 0x75, 0x75))
}

/// Native-looking checkbox (`input.checkbox { margin: 0 5px }`) with the inherited `text-shadow: #444 1px 1px` label.
fn web_checkbox(ui: &mut egui::Ui, v: &mut bool, text: impl AsRef<str>, size: f32) -> bool {
    let text = text.as_ref();
    let th = Theme::current(ui.ctx());
    let painter = ui.painter().clone();
    let tw = text_w(&painter, text, size);
    let (rect, resp) = ui.allocate_exact_size(vec2(5.0 + 13.0 + 5.0 + tw, size * 1.2), Sense::click());
    if resp.clicked() {
        *v = !*v;
    }
    // the box eases to its checked colour and the tick draws itself
    let t = anim::toggle(ui.ctx(), resp.id.with("tick"), *v, 0.14);
    let hov = anim::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered(), 0.15);
    let b = Rect::from_min_size(pos2(rect.min.x + 5.0, rect.center().y - 6.0), vec2(13.0, 13.0));
    if th.modern_modals {
        painter.rect_filled(b, 4.0, anim::mix(Color32::from_white_alpha(12), th.accent, t));
        let edge = anim::mix(Color32::from_white_alpha(70), th.accent.gamma_multiply(1.0), t.max(hov * 0.7));
        painter.rect_stroke(b, 4.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    } else {
        let blue = Color32::from_rgb(0x00, 0x75, 0xff);
        painter.rect_filled(b, 2.0, anim::mix(WHITE, blue, t));
        if t < 0.99 {
            let c = anim::mix(Color32::from_rgb(0x76, 0x76, 0x76), Color32::from_rgb(0x4f, 0x4f, 0x4f), hov);
            painter.rect_stroke(b, 2.0, Stroke::new(1.0_f32, c.gamma_multiply(1.0 - t)), StrokeKind::Inside);
        }
    }
    if t > 0.01 {
        let pt = |x: f32, y: f32| pos2(b.min.x + x * 13.0, b.min.y + y * 13.0);
        let (a0, m0, e0) = (pt(0.22, 0.52), pt(0.42, 0.72), pt(0.80, 0.28));
        let (p1, p2) = ((t * 2.0).clamp(0.0, 1.0), (t * 2.0 - 1.0).clamp(0.0, 1.0));
        let s = Stroke::new(2.0_f32, WHITE);
        painter.line_segment([a0, a0 + (m0 - a0) * p1], s);
        if p2 > 0.0 {
            painter.line_segment([m0, m0 + (e0 - m0) * p2], s);
        }
    }
    if th.modern_modals {
        painter.text(pos2(b.max.x + 6.0, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(size), th.dialog_text);
    } else {
        shadow_text(&painter, pos2(b.max.x + 5.0, rect.center().y), Align2::LEFT_CENTER, text, size, th.dialog_text);
    }
    resp.clicked()
}

/// Notification-style box (`.notification`). `pivot` says which corner of the box sits at `pos`,
/// so popups can be anchored relative to the button that opened them.
fn roman(n: usize) -> String {
    let mut n = n;
    let mut out = String::new();
    for (value, digits) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= value {
            out.push_str(digits);
            n -= value;
        }
    }
    out
}

fn notif_box(ctx: &Context, id: &str, pos: egui::Pos2, pivot: Align2, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut closed = false;
    let np = anim::open_progress(ctx, &format!("notif-{id}"), 0.16);
    Area::new(Id::new(("notif", id))).order(Order::Foreground).fade_in(false).pivot(pivot).fixed_pos(pos + vec2(0.0, 10.0 * (1.0 - np))).show(ctx, |ui| {
        ui.set_opacity(np);
        let (layer, shadow_from) = (ui.layer_id(), ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0));
        Frame::new()
            .fill(Theme::current(ctx).notif_fill)
            .stroke(Stroke::new(1.0_f32, Theme::current(ctx).notif_stroke))
            .corner_radius(6.0)
            .inner_margin(Margin::same(10))
            .shadow(Shadow { offset: [2, 2], blur: 5, spread: 0, color: Color32::from_black_alpha(64) })
            .show(ui, |ui| {
                ui.set_width(width);
                let th = Theme::current(ctx);
                ui.style_mut().visuals.override_text_color = Some(th.notif_text);
                // close "x" in the top-right corner of the box
                let top = ui.cursor().min;
                let xr = egui::Rect::from_min_size(pos2(top.x + width - 12.0, top.y - 6.0), vec2(18.0, 22.0));
                let xresp = ui.interact(xr, Id::new(("notif_x", id)), Sense::click());
                ui.painter().text(
                    xr.center(),
                    Align2::CENTER_CENTER,
                    "\u{00d7}",
                    FontId::proportional(20.0),
                    if xresp.hovered() { th.notif_accent } else { th.notif_accent.gamma_multiply(0.85) },
                );
                closed = xresp.clicked();
                if !title.is_empty() {
                    ui.label(RichText::new(title).font(bold(16.0)));
                    let r = ui.available_rect_before_wrap();
                    let y = ui.cursor().min.y;
                    ui.painter().line_segment([pos2(r.min.x, y), pos2(r.max.x, y)], Stroke::new(1.0_f32, th.notif_accent));
                    ui.add_space(8.0);
                }
                add(ui);
            });
        let th = Theme::current(ctx);
        add_text_shadows(ctx, layer, shadow_from, &[th.notif_text], th.notif_shadow);
    });
    closed
}

impl App {
    pub fn paint_overlays(&mut self, ctx: &Context) {
        let screen = ctx.screen_rect();
        let (w, h) = (screen.width(), screen.height());

        // ---------- log panel (F12) ----------
        if self.show_log {
            let lines = crate::log::snapshot();
            let mut close = false;
            let mut copy = false;
            Area::new(Id::new("logpanel")).order(Order::Foreground).fixed_pos(pos2(8.0, 60.0)).show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(0, 0, 0, 225))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x55, 0x55, 0x55)))
                    .corner_radius(4.0)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width((w * 0.7).max(400.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Client log ({} lines)  verbose={}", lines.len(), crate::log::verbose())).size(12.0).color(WHITE));
                            if ui.small_button("Copy all").clicked() {
                                copy = true;
                            }
                            if ui.small_button("Close (F12)").clicked() {
                                close = true;
                            }
                        });
                        egui::ScrollArea::vertical().max_height((h * 0.45).max(150.0)).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                            for l in &lines {
                                let c = match l.level {
                                    crate::log::Level::Debug => Color32::from_rgb(0x88, 0x88, 0x99),
                                    crate::log::Level::Info => Color32::from_rgb(0xcc, 0xcc, 0xcc),
                                    crate::log::Level::Warn => Color32::from_rgb(0xff, 0xcc, 0x44),
                                    crate::log::Level::Error => Color32::from_rgb(0xff, 0x66, 0x66),
                                };
                                ui.label(RichText::new(crate::log::format_line(l)).monospace().size(11.0).color(c));
                            }
                        });
                    });
            });
            if copy {
                ctx.copy_text(lines.iter().map(crate::log::format_line).collect::<Vec<_>>().join("\n"));
            }
            if close {
                self.show_log = false;
            }
        }

        // ---------- server notifications ----------
        let mut y = h * 0.2;
        let mut remove: Option<String> = None;
        let notifs: Vec<(String, String, String)> = self.notifs.iter().map(|n| (n.id.clone(), n.title.clone(), n.text.clone())).collect();
        for (id, title, text) in notifs {
            let pos = pos2(w / 2.0 - 210.0, y);
            let before = ctx.used_rect();
            let _ = before;
            if notif_box(ctx, &id, pos, Align2::LEFT_TOP, &title, 380.0, |ui| {
                ui.label(RichText::new(&text).size(12.0));
            }) {
                remove = Some(id.clone());
            }
            y += 20.0 + 60.0 + (text.len() as f32 / 55.0).floor() * 14.0;
        }
        if let Some(id) = remove {
            self.notifs.retain(|n| n.id != id);
        }

        // ---------- anchored popups (sound select / midi) ----------
        let by = h - 63.0;
        let th = Theme::current(ctx);
        match self.popup {
            Popup::Sound => {
                let pos = self.btn_rects.get("sound").map(|r| pos2(r.min.x, r.min.y - 8.0)).unwrap_or(pos2(420.0, by - 8.0));
                let mut pick: Option<String> = None;
                let mut pick_sf2: Option<String> = None;
                let mut pick_voice: Option<(String, std::sync::Arc<rustysynth::SoundFont>, i32, i32)> = None;
                let sf2_status = self.audio.sf2.lock().map(|g| g.clone()).unwrap_or(crate::audio::Sf2Status::Idle);
                let (sel_bank, sel_patch) = (self.cfg.sf2_bank, self.cfg.sf2_patch);
                let soundfonts = self.soundfonts.clone();
                let sel_sf2 = self.cfg.sf2_file.clone();
                let packs = self.packs.clone();
                let sel = self.cfg.sound_pack.clone();
                let closed = notif_box(ctx, "sound", pos, Align2::LEFT_BOTTOM, "Sound Selector", 300.0, |ui| {
                    egui::ScrollArea::vertical().id_salt("sound_packs").max_height(320.0).show(ui, |ui| {
                        for pk in &packs {
                            let enabled = *pk == sel;
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                            if enabled {
                                ui.painter().rect_filled(r, 4.0, th.pack_on);
                            }
                            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0_f32, th.pack_edge), StrokeKind::Inside);
                            ui.painter().text(r.min + vec2(6.0, 12.0), Align2::LEFT_CENTER, pk, FontId::monospace(12.0), th.pack_text);
                            if enabled {
                                ui.painter().text(r.max - vec2(6.0, 12.0), Align2::RIGHT_CENTER, "Selected", FontId::proportional(10.0), th.pack_selected_text);
                            }
                            if resp.clicked() && !enabled {
                                pick = Some(pk.clone());
                            }
                        }
                        if packs.is_empty() {
                            ui.label("No packs found. Put sound folders in the \"sounds\" directory.");
                        }
                        // SF2 section: only shown when sf2/ has at least one soundfont
                        if !soundfonts.is_empty() {
                            ui.add_space(10.0);
                            ui.label(RichText::new("SoundFonts (SF2)").font(bold(14.0)).underline());
                            ui.add_space(6.0);
                            for sf in &soundfonts {
                                let enabled = sel_sf2.as_deref() == Some(sf.as_str());
                                let browsing = matches!(&sf2_status, crate::audio::Sf2Status::Ready { file, .. } if file == sf)
                                    || matches!(&sf2_status, crate::audio::Sf2Status::Loading(file) if file == sf);
                                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                                if enabled {
                                    ui.painter().rect_filled(r, 4.0, th.pack_on);
                                }
                                let edge = if browsing { th.pack_browse_edge } else { th.pack_edge };
                                ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
                                ui.painter().text(r.min + vec2(6.0, 12.0), Align2::LEFT_CENTER, sf, FontId::monospace(12.0), th.pack_text);
                                if enabled {
                                    ui.painter().text(r.max - vec2(6.0, 12.0), Align2::RIGHT_CENTER, "Selected", FontId::proportional(10.0), th.pack_selected_text);
                                }
                                if resp.clicked() && !browsing {
                                    pick_sf2 = Some(sf.clone());
                                }
                            }
                            match &sf2_status {
                                crate::audio::Sf2Status::Loading(f) => {
                                    ui.add_space(6.0);
                                    ui.label(format!("Loading {f}..."));
                                }
                                crate::audio::Sf2Status::Failed(e) => {
                                    ui.add_space(6.0);
                                    ui.colored_label(Color32::from_rgb(0xff, 0x66, 0x66), format!("Could not load soundfont: {e}"));
                                }
                                crate::audio::Sf2Status::Ready { file, font, presets } => {
                                    ui.add_space(8.0);
                                    ui.label(RichText::new("Voice").font(bold(14.0)).underline());
                                    ui.add_space(6.0);
                                    egui::ScrollArea::vertical().id_salt("sf2_presets").max_height(150.0).show(ui, |ui| {
                                        for p in presets.iter() {
                                            let on = sel_sf2.as_deref() == Some(file.as_str()) && sel_bank == p.bank && sel_patch == p.patch;
                                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                                            if on {
                                                ui.painter().rect_filled(r, 4.0, th.pack_on);
                                            }
                                            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0_f32, th.pack_edge), StrokeKind::Inside);
                                            ui.painter().text(r.min + vec2(6.0, 11.0), Align2::LEFT_CENTER, format!("{:03}:{:03}  {}", p.bank, p.patch, p.name), FontId::monospace(11.0), th.pack_text);
                                            if resp.clicked() && !on {
                                                pick_voice = Some((file.clone(), font.clone(), p.bank, p.patch));
                                            }
                                        }
                                    });
                                }
                                crate::audio::Sf2Status::Idle => {}
                            }
                        }
                    });
                });
                if let Some(sf) = pick_sf2 {
                    self.open_sf2(&sf);
                } else if let Some((file, font, bank, patch)) = pick_voice {
                    self.apply_sf2(&file, font, bank, patch);
                    self.popup = Popup::None;
                } else if let Some(pk) = pick {
                    self.load_pack(&pk);
                    self.popup = Popup::None;
                } else if closed {
                    self.popup = Popup::None;
                }
            }
            Popup::Midi => {
                // #Notification-MIDI-Connections: 400px box, pointer down to the button
                let btn = self.btn_rects.get("midi").copied().unwrap_or_else(|| Rect::from_min_size(pos2(389.0, by + 4.0), vec2(88.0, 24.0)));
                let pos = pos2((btn.min.x - 211.0 + btn.width() / 4.0).max(4.0), btn.min.y - 10.0);
                let lists = [
                    (self.tr("Inputs"), self.midi_ports.clone(), self.cfg.midi_input.clone()),
                    (self.tr("Outputs"), self.midi_out_ports.clone(), self.cfg.midi_output.clone()),
                ];
                let mut toggle: Option<(usize, String)> = None;
                let closed = notif_box(ctx, "midi", pos, Align2::LEFT_BOTTOM, &self.tr("MIDI Connections"), 400.0, |ui| {
                    for (list, (heading, ports, current)) in lists.iter().enumerate() {
                        ui.label(RichText::new(heading).font(bold(14.0)).underline());
                        ui.add_space(8.0);
                        if ports.is_empty() {
                            ui.label("(none)");
                        }
                        for (n, port) in ports.iter().enumerate() {
                            let on = current.as_deref() == Some(port.as_str());
                            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                            let r = Rect::from_min_max(pos2(row.min.x + 48.0, row.min.y), pos2(row.max.x - 8.0, row.max.y));
                            let resp = ui.interact(r, Id::new(("midi_port", list, n)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            let painter = ui.painter();
                            painter.rect_filled(r, 0.0, if on { Color32::from_rgb(0xdd, 0xff, 0xdd) } else { Color32::from_rgb(0xff, 0xee, 0xdd) });
                            painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(0xff, 0x88, 0x44)), StrokeKind::Inside);
                            painter.text(pos2(r.min.x - 9.0, r.center().y), Align2::RIGHT_CENTER, format!("{}.", roman(n + 1)), FontId::monospace(12.0), th.conn_text);
                            let font = FontId::monospace(12.0);
                            let shadow = Color32::from_rgb(0x44, 0x44, 0x44);
                            let at = pos2(r.min.x + 9.0, r.center().y);
                            painter.text(at + vec2(1.0, 1.0), Align2::LEFT_CENTER, port, font.clone(), shadow);
                            painter.text(at, Align2::LEFT_CENTER, port, font, th.conn_text);
                            let state = if on { "ON" } else { "OFF" };
                            let color = if on { Color32::from_rgb(0x44, 0xaa, 0x44) } else { Color32::from_rgb(0xaa, 0x44, 0x44) };
                            let at = pos2(r.max.x - 9.0, r.center().y);
                            painter.text(at + vec2(1.0, 1.0), Align2::RIGHT_CENTER, state, FontId::proportional(10.0), shadow);
                            painter.text(at, Align2::RIGHT_CENTER, state, FontId::proportional(10.0), color);
                            if resp.clicked() {
                                toggle = Some((list, port.clone()));
                            }
                            ui.add_space(8.0);
                        }
                        ui.add_space(8.0);
                    }
                });
                let cx = pos.x + 211.0;
                ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("midi_pointer"))).add(egui::Shape::convex_polygon(
                    vec![pos2(cx - 6.0, pos.y - 1.0), pos2(cx + 6.0, pos.y - 1.0), pos2(cx, pos.y + 9.0)],
                    th.pointer,
                    Stroke::NONE,
                ));
                if let Some((list, port)) = toggle {
                    if list == 0 {
                        self.midi_conn = None;
                        if self.cfg.midi_input.as_deref() == Some(port.as_str()) {
                            self.cfg.midi_input = None;
                        } else {
                            self.midi_conn = crate::midi::connect(&port, self.midi_tx.clone(), ctx.clone());
                            self.cfg.midi_input = Some(port);
                        }
                    } else {
                        let off = self.cfg.midi_output.as_deref() == Some(port.as_str());
                        self.cfg.midi_output = if off { None } else { Some(port) };
                        let _ = self.midi_out.send(crate::midi::OutCmd::Select(self.cfg.midi_output.clone()));
                    }
                    self.save_local_storage();
                }
                if closed {
                    self.popup = Popup::None;
                }
            }
            Popup::None => {}
        }

        // ---------- participant menu ----------
        if let Some((pid, pos)) = self.menu.clone() {
            if let Some(pt) = self.find(&pid).cloned() {
                let mut action: Option<&str> = None;
                let mut inside = false;
                // keyboard.ts participantMenu(): item list depends on the current mute/DM/cursor state
                let can_crown = self.is_owner() || self.perm("chownAnywhere");
                let lobby = self.channel.as_ref().and_then(|c| c.settings.get("lobby")).and_then(|l| l.as_bool()).unwrap_or(false);
                let (pn, pc) = (self.muted_notes.contains(&pt.uid), self.muted_chat.contains(&pt.uid));
                let dm_active = self.dm_target.as_ref().map_or(false, |(u, _)| *u == pt.uid);
                let mut items: Vec<(&str, String)> = vec![
                    (if pn { "unmute_notes" } else { "mute_notes" }, self.tr(if pn { "Unmute Notes" } else { "Mute Notes" })),
                    (if pc { "unmute_chat" } else { "mute_chat" }, self.tr(if pc { "Unmute Chat" } else { "Mute Chat" })),
                ];
                if !(pn && pc) {
                    items.push(("mute_all", self.tr("Mute Completely")));
                }
                if pn || pc {
                    items.push(("unmute_all", self.tr("Unmute Completely")));
                }
                items.push((if dm_active { "end_dm" } else { "dm" }, self.tr(if dm_active { "End Direct Message" } else { "Direct Message" })));
                let hidden = self.hidden_cursors.contains(&pt.uid);
                items.push((if hidden { "show_cursor" } else { "hide_cursor" }, self.tr(if hidden { "Show Cursor" } else { "Hide Cursor" })));
                items.push(("mention", self.tr("Mention")));
                if can_crown {
                    if !lobby {
                        items.push(("crown", self.tr("Give Crown")));
                    }
                    items.push(("kickban", self.tr("Kickban")));
                }
                let resp = Area::new(Id::new("pmenu")).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
                    Frame::new().fill(pt.color).corner_radius(2.0).show(ui, |ui| {
                        ui.set_width(150.0);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let (ir, iresp) = ui.allocate_exact_size(vec2(150.0, 40.0), Sense::hover());
                        // `.info`: the user's _id, invisible until hovered, click copies it
                        if iresp.hovered() {
                            ui.painter().text(ir.center(), Align2::CENTER_CENTER, &pt.uid, FontId::proportional(9.0), Color32::from_white_alpha(230));
                            if iresp.clicked() {
                                ui.ctx().copy_text(pt.uid.clone());
                            }
                        }
                        for (key, label) in &items {
                            let (r, resp) = ui.allocate_exact_size(vec2(150.0, 45.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 0.0, Color32::from_white_alpha(100));
                            }
                            ui.painter().line_segment([r.min, pos2(r.max.x, r.min.y)], Stroke::new(1.0_f32, Color32::from_white_alpha(76)));
                            ui.painter().text(
                                r.min + vec2(5.0, 22.0),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::proportional(12.0),
                                WHITE,
                            );
                            if resp.clicked() {
                                action = Some(*key);
                            }
                        }
                    });
                });
                inside |= resp.response.rect.contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or(pos2(-1.0, -1.0)));
                let toggle = |s: &mut std::collections::HashSet<String>, id: &str| {
                    if !s.remove(id) {
                        s.insert(id.to_string());
                    }
                };
                if let Some(a) = action {
                    match a {
                        "hide_cursor" | "show_cursor" => toggle(&mut self.hidden_cursors, &pt.uid),
                        "mute_notes" | "unmute_notes" => toggle(&mut self.muted_notes, &pt.uid),
                        "mute_chat" | "unmute_chat" => toggle(&mut self.muted_chat, &pt.uid),
                        "mute_all" => {
                            self.muted_notes.insert(pt.uid.clone());
                            self.muted_chat.insert(pt.uid.clone());
                        }
                        "unmute_all" => {
                            self.muted_notes.remove(&pt.uid);
                            self.muted_chat.remove(&pt.uid);
                        }
                        "dm" => {
                            self.dm_target = Some((pt.uid.clone(), pt.name.clone()));
                            self.focus_chat = true;
                        }
                        "end_dm" => self.dm_target = None,
                        "mention" => {
                            self.chat_input.push_str(&format!("@{} ", pid));
                            self.focus_chat = true;
                        }
                        "crown" => self.net.send(json!({"m":"chown","id":pid})),
                        "kickban" => self.net.send(json!({"m":"kickban","_id":pt.uid,"ms":1800000})),
                        _ => {}
                    }
                    self.save_local_storage();
                    self.menu = None;
                } else if ctx.input(|i| i.pointer.any_pressed()) && !inside {
                    self.menu = None;
                }
            } else {
                self.menu = None;
            }
        }

        // ---------- dialogs ----------
        let Some(mut dlg) = self.dialog.take() else { return };
        let mut keep = true;
        match &mut dlg {
            Dialog::Motd(t) => {
                if modal(ctx, "motd", 380.0, |ui| {
                    label20(ui, t);
                    ui.add_space(30.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, &self.i18n.t("PLAY")) {
                            keep = false;
                        }
                    });
                }) {
                    keep = false;
                }
            }
            Dialog::NewRoom { name, visible } => {
                let mut go = false;
                let ph = self.i18n.t("room name");
                let vis_l = self.i18n.t("Visible (open to everyone)");
                let go_l = self.i18n.t("go");
                if modal(ctx, "newroom", 380.0, |ui| {
                    let r = ui.add(web_edit(name).hint_text(hint(ph)).desired_width(285.0).char_limit(512));
                    r.request_focus();
                    ui.add_space(8.0);
                    web_checkbox(ui, visible, vis_l, 20.0);
                    ui.add_space(20.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, &go_l) || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                            go = true;
                        }
                    });
                }) {
                    keep = false;
                }
                if go && !name.trim().is_empty() {
                    let (n, v) = (name.trim().to_string(), *visible);
                    self.set_channel(&n, Some(json!({"visible": v})));
                    keep = false;
                }
            }
            Dialog::Rename { name, color } => {
                let mut go = false;
                let ph = self.i18n.t("My Fancy New Name");
                let ok = self.i18n.t("USER SET");
                if modal(ctx, "rename", 380.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(web_edit(name).hint_text(hint(ph)).desired_width(280.0).char_limit(40));
                        ui.color_edit_button_srgb(color);
                    });
                    ui.add_space(20.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, &ok) {
                            go = true;
                        }
                    });
                }) {
                    keep = false;
                }
                if go {
                    let c = Color32::from_rgb(color[0], color[1], color[2]);
                    self.net.send(json!({"m":"userset","set":{"name":name.clone(),"color":color_hex(c)}}));
                    keep = false;
                }
            }
            Dialog::RoomSettings { visible, chat, crownsolo, nocussing, noindex, allow_bots, color, color2, limit } => {
                let mut apply = false;
                let mut drop = false;
                let t = |k: &str| self.i18n.t(k);
                let labels = (t("Drop crown"), t("Visible (open to everyone)"), t("Enable Chat"), t("Only Owner can Play"), t("No Cussing"), t("Ask bots not to index this room"), t("Inner color:"), t("Outer color:"), t("Player limit:"), t("APPLY"));
                if modal(ctx, "roomset", 380.0, |ui| {
                    if ui.button(RichText::new(&labels.0).size(14.0)).clicked() {
                        drop = true;
                    }
                    ui.add_space(6.0);
                    web_checkbox(ui, visible, &labels.1, 20.0);
                    web_checkbox(ui, chat, &labels.2, 20.0);
                    web_checkbox(ui, crownsolo, &labels.3, 20.0);
                    web_checkbox(ui, nocussing, &labels.4, 20.0);
                    web_checkbox(ui, noindex, &labels.5, 20.0);
                    web_checkbox(ui, allow_bots, "Allow bots to join", 20.0);
                    ui.horizontal(|ui| {
                        label20(ui, &labels.6);
                        ui.color_edit_button_srgb(color);
                    });
                    ui.horizontal(|ui| {
                        label20(ui, &labels.7);
                        ui.color_edit_button_srgb(color2);
                    });
                    ui.horizontal(|ui| {
                        label20(ui, &labels.8);
                        ui.add(web_edit(limit).desired_width(40.0).char_limit(2));
                    });
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, &labels.9) {
                            apply = true;
                        }
                    });
                }) {
                    keep = false;
                }
                if drop {
                    self.net.send(json!({"m":"chown"}));
                    keep = false;
                }
                if apply {
                    let hex = |c: &[u8; 3]| color_hex(Color32::from_rgb(c[0], c[1], c[2]));
                    let lim: i64 = limit.parse().unwrap_or(50);
                    self.net.send(json!({"m":"chset","set":{
                        "visible":*visible,"chat":*chat,"crownsolo":*crownsolo,"no cussing":*nocussing,
                        "noindex":*noindex,"allowBots":*allow_bots,"color":hex(color),"color2":hex(color2),"limit":lim
                    }}));
                    keep = false;
                }
            }
            Dialog::ClientSettings => {
                let th = Theme::current(ctx);
                let before = serde_json::to_string(&self.cfg).unwrap_or_default();
                let (force_dark, theme_key) = (self.cfg.force_dark_bg, self.cfg.theme.clone());
                let ok_text = self.i18n.t("Ok");
                let action = {
                    let i18n = &self.i18n;
                    let tr = |k: &str| i18n.t(k);
                    settings_modal(ctx, &th, &mut self.cfg, &tr, &ok_text)
                };
                if force_dark != self.cfg.force_dark_bg || theme_key != self.cfg.theme {
                    let bg = match &self.channel {
                        Some(c) => self.channel_bg(&c.settings),
                        None => self.theme().default_bg,
                    };
                    self.bg_target = bg;
                }
                // "Changes apply right away": every change is saved as it is made
                if serde_json::to_string(&self.cfg).unwrap_or_default() != before {
                    self.save_local_storage();
                }
                match action {
                    SettingsAction::None => {}
                    SettingsAction::Close => {
                        keep = false;
                        ctx.data_mut(|d| d.remove::<usize>(Id::new("settings_tab")));
                    }
                    SettingsAction::Button(id) => {
                        keep = false;
                        ctx.data_mut(|d| d.remove::<usize>(Id::new("settings_tab")));
                        self.on_button(id);
                    }
                }
            }
            Dialog::RoomList => {
                let th = Theme::current(ctx);
                let icons = (self.assets.nochat.id(), self.assets.crownsolo.id());
                let mut sort = self.cfg.room_sort.clone();
                let action = room_list_modal(ctx, &th, &self.channels, icons, &mut sort);
                if sort != self.cfg.room_sort {
                    self.cfg.room_sort = sort;
                    self.cfg.save();
                }
                match action {
                    RoomAction::None => {}
                    RoomAction::Close => keep = false,
                    RoomAction::Join(id) => {
                        self.set_channel(&id, None);
                        keep = false;
                    }
                    RoomAction::New => {
                        keep = false;
                        self.dialog = Some(Dialog::NewRoom { name: String::new(), visible: true });
                    }
                }
                if !keep {
                    // the web client sends `-ls` whenever the room-list modal closes
                    self.net.send(json!({"m": "-ls"}));
                }
            }
            Dialog::Language(sel) => {
                let mut apply = false;
                let apply_l = self.i18n.t("APPLY");
                if modal(ctx, "lang", 320.0, |ui| {
                    let names: Vec<&str> = LANGS.iter().map(|(_, n)| *n).collect();
                    if let Some(i) = dropdown(ui, "lang_combo", 300.0, 16.0, LANGS[*sel].1, &names) {
                        *sel = i;
                    }
                    ui.add_space(20.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, &apply_l) {
                            apply = true;
                        }
                    });
                }) {
                    keep = false;
                }
                if apply {
                    self.cfg.language = LANGS[*sel].0.to_string();
                    self.i18n = crate::i18n::I18n::new(&self.cfg.language);
                    self.save_local_storage();
                    keep = false;
                }
            }
            Dialog::TokenPrompt { token, remember } => {
                let mut go = false;
                modal(ctx, "tokenprompt", 420.0, |ui| {
                    label20(ui, "Connect to Multiplayer Piano");
                    ui.add_space(8.0);
                    ui.label(RichText::new("Token to join with (leave empty to join without one):").size(12.0));
                    let r = ui.add(
                        web_edit(token)
                            .password(true)
                            .hint_text(hint("token"))
                            .desired_width(360.0),
                    );
                    if !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    ui.add_space(6.0);
                    web_checkbox(ui, remember, "Remember token on this computer", 14.0);
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, "CONNECT") || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                            go = true;
                        }
                    });
                });
                if go {
                    let t = if token.trim().is_empty() { None } else { Some(token.trim().to_string()) };
                    self.cfg.remember_token = *remember;
                    self.cfg.token = if *remember { t.clone() } else { None };
                    self.save_local_storage();
                    crate::logi!("start dialog: connecting (token {})", if t.is_some() { "set" } else { "none" });
                    let _ = self.net.tx.send(crate::net::Out::SetToken(t));
                    let _ = self.net.tx.send(crate::net::Out::Start);
                    keep = false;
                }
            }
            Dialog::LocalStorageEditor { entries, error } => {
                let mut add_row = false;
                let mut remove_row = None;
                let mut save = false;
                let mut restart = false;
                let mut replace_invalid = false;
                let malformed_file = self.local_storage.malformed;
                let current_error = error.clone();
                if modal(ctx, "localstorage", 420.0, |ui| {
                    ui.horizontal(|ui| {
                        label20(ui, "Local storage");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{} keys", entries.len())).size(11.0).color(Color32::from_rgb(0xb8, 0xc8, 0xc8)));
                        });
                    });
                    ui.label(RichText::new("Edit saved key/value settings. Values are plain text or JSON.").size(11.0).color(Color32::from_rgb(0xc8, 0xc8, 0xc8)));
                    if malformed_file {
                        ui.add_space(5.0);
                        ui.colored_label(Color32::from_rgb(0xff, 0xb3, 0x66), "localStorage.json is malformed and protected from automatic overwrite.");
                        ui.label(RichText::new("Review or add entries, then choose REPLACE INVALID FILE to repair it explicitly.").size(10.0).color(Color32::from_rgb(0xd0, 0xd0, 0xd0)));
                    }
                    ui.add_space(8.0);
                    ScrollArea::vertical().max_height(320.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 12.0);
                        for (i, (key, value)) in entries.iter_mut().enumerate() {
                            Frame::new()
                                .fill(Color32::from_rgb(0x31, 0x36, 0x38))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x4c, 0x55, 0x57)))
                                .corner_radius(3.0)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("KEY").size(10.0).color(Color32::from_rgb(0xb8, 0xd2, 0xd0)));
                                        if ui.small_button("REMOVE").clicked() { remove_row = Some(i); }
                                    });
                                    ui.add(egui::TextEdit::singleline(key).text_color(Color32::BLACK).desired_width(f32::INFINITY).font(FontId::monospace(12.0)));
                                    ui.add_space(3.0);
                                    ui.label(RichText::new("VALUE / JSON").size(10.0).color(Color32::from_rgb(0xb8, 0xd2, 0xd0)));
                                    ui.add_sized(
                                        [ui.available_width(), 48.0],
                                        egui::TextEdit::multiline(value).text_color(Color32::BLACK).desired_rows(2).font(FontId::monospace(11.0)),
                                    );
                                });
                            ui.add_space(5.0);
                        }
                    });
                    if let Some(message) = &current_error {
                        ui.colored_label(Color32::from_rgb(255, 120, 120), message);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("+ Add key").clicked() { add_row = true; }
                        if malformed_file {
                            if ui.button("REPLACE INVALID FILE").clicked() { save = true; replace_invalid = true; }
                            if ui.button("REPLACE & RESTART").clicked() { save = true; restart = true; replace_invalid = true; }
                        } else {
                            if ui.button("SAVE").clicked() { save = true; }
                            if yellow_button(ui, "SAVE & RESTART") { save = true; restart = true; }
                        }
                    });
                }) {
                    keep = false;
                }
                if let Some(i) = remove_row { entries.remove(i); }
                if add_row { entries.push((String::new(), "\"\"".into())); }
                if save {
                    let mut values = std::collections::BTreeMap::new();
                    for (key, raw) in entries.iter() {
                        let key = key.trim();
                        if key.is_empty() { continue; }
                        let value = serde_json::from_str::<serde_json::Value>(raw)
                            .unwrap_or_else(|_| serde_json::Value::String(raw.clone()));
                        let value = match value {
                            serde_json::Value::String(s) => s,
                            serde_json::Value::Null => "null".to_owned(),
                            other => other.to_string(),
                        };
                        values.insert(key.to_owned(), value);
                    }
                    let old_pack = self.cfg.sound_pack.clone();
                    self.local_storage.values = values;
                    self.local_storage.present = true;
                    if replace_invalid { self.local_storage.malformed = false; }
                    self.local_storage.apply(&mut self.cfg, true);
                    self.muted_notes = self.cfg.piano_mutes.iter().cloned().collect();
                    self.muted_chat = self.cfg.chat_mutes.iter().cloned().collect();
                    self.hidden_cursors = self.cfg.cursor_hides.iter().cloned().collect();
                    self.audio.set_volume(self.cfg.volume);
                    if self.cfg.sound_pack != old_pack {
                        let pack = self.cfg.sound_pack.clone();
                        self.load_pack(&pack);
                    } else {
                        self.save_local_storage();
                    }
                    keep = false;
                    if restart {
                        if let Ok(exe) = std::env::current_exe() {
                            if std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn().is_ok() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    }
                }
            }
            Dialog::Account { token } => {
                let mut save = false;
                let info = self.account_info.clone();
                let logged = self.i18n.t("Logged in as");
                if modal(ctx, "account", 420.0, |ui| {
                    if let Some(a) = &info {
                        label20(ui, &format!("{} {}", logged, a.get("username").and_then(|u| u.as_str()).unwrap_or("?")));
                    } else {
                        label20(ui, "Not logged in (Discord login is only available in the browser).");
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("Token (e.g. from a logged-in browser session, kept in your local config):").size(12.0));
                    ui.add(web_edit(token).password(true).desired_width(360.0));
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if yellow_button(ui, "SAVE & RECONNECT") {
                            save = true;
                        }
                    });
                }) {
                    keep = false;
                }
                if save {
                    let t = if token.trim().is_empty() { None } else { Some(token.trim().to_string()) };
                    self.cfg.token = if self.cfg.remember_token { t.clone() } else { None };
                    self.save_local_storage();
                    let _ = self.net.tx.send(crate::net::Out::SetToken(t));
                    let _ = self.net.tx.send(crate::net::Out::Reconnect);
                    keep = false;
                }
            }

        }
        if keep {
            self.dialog = Some(dlg);
        }
        let _ = (text_w, shadow_text);
    }
}
