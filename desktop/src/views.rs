use super::{Desktop, ForwardForm, Job, Page, PortForm};
use crate::{
    backend::{Ports, Rule, Status},
    theme::{self, ChipTone, Icon, StyledButton},
};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Key,
    Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};
use serde_json::{Value, json};

const SEARCH_ID: &str = "forward-it-search";

impl ForwardForm {
    pub(super) fn edit(rules: &[Rule]) -> Self {
        let first = &rules[0];
        Self {
            original: Some(first.application_id().into()),
            name: first.application_name().into(),
            ports: rules
                .iter()
                .map(|rule| PortForm {
                    protocol: rule.protocol.clone(),
                    target_ip: rule.ip.clone(),
                    target_port: rule.local_port.to_string(),
                    public_port: rule.public_port.to_string(),
                    enabled: rule.enabled,
                })
                .collect(),
            dirty: false,
        }
    }

    fn spec(&self, ports: &Ports) -> Result<Value, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Enter a name for this application.".into());
        }
        let mut mappings = Vec::new();
        for (index, row) in self.ports.iter().enumerate() {
            let local = row
                .target_port
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|p| *p > 0);
            let public = row
                .public_port
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|p| (ports.start..=ports.end).contains(p));
            let (Some(local), Some(public)) = (local, public) else {
                return Err(format!(
                    "Mapping {} needs a target port and a public port in {}–{}.",
                    index + 1,
                    ports.start,
                    ports.end
                ));
            };
            let protocols: &[&str] = if row.protocol == "both" {
                &["tcp", "udp"]
            } else {
                &[row.protocol.as_str()]
            };
            for protocol in protocols {
                mappings.push(json!({
                    "type": protocol,
                    "localIP": row.target_ip.trim(),
                    "localPort": local,
                    "remotePort": public,
                    "enabled": row.enabled
                }));
            }
        }
        Ok(json!({
            "id": self.original.clone().unwrap_or_default(),
            "name": name,
            "ports": mappings
        }))
    }

    fn preset(&mut self, name: &str, udp: bool, targets: &[u16], status: &Status) {
        self.name = name.into();
        self.ports.clear();
        let protocol = if udp { "udp" } else { "tcp" };
        for target in targets {
            let available = |port: u16| {
                !status
                    .rules
                    .iter()
                    .any(|r| r.protocol == protocol && r.public_port == port)
                    && !self.ports.iter().any(|r| r.public_port == port.to_string())
            };
            let allowed = status.ports.start..=status.ports.end;
            let suggested = if allowed.contains(target) && available(*target) {
                Some(*target)
            } else {
                allowed.into_iter().find(|port| available(*port))
            };
            self.ports.push(PortForm {
                protocol: protocol.into(),
                target_port: target.to_string(),
                public_port: suggested.map(|p| p.to_string()).unwrap_or_default(),
                ..Default::default()
            });
        }
        self.dirty = true;
    }
}

pub(super) fn group_rules(rules: &[Rule]) -> Vec<Vec<Rule>> {
    let mut groups: Vec<Vec<Rule>> = Vec::new();
    for rule in rules {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group[0].application_id() == rule.application_id())
        {
            group.push(rule.clone());
        } else {
            groups.push(vec![rule.clone()]);
        }
    }
    groups
}

fn aggregate_status(rules: &[Rule]) -> (&'static str, ChipTone) {
    if rules.iter().any(|r| r.error.is_some()) {
        return ("Relay error", ChipTone::Error);
    }
    if rules.iter().all(|r| r.enabled == Some(false) || r.status == "paused") {
        return ("Paused", ChipTone::Paused);
    }
    if rules.iter().any(|r| r.status == "applying") {
        return ("Applying", ChipTone::Accent);
    }
    if rules.iter().any(|r| r.status == "engine starting") {
        return ("Engine starting", ChipTone::Waiting);
    }
    let active: Vec<&Rule> = rules
        .iter()
        .filter(|r| r.enabled != Some(false) && r.status != "paused")
        .collect();
    if !active.is_empty() && active.iter().all(|r| r.status == "running") {
        return ("Listening", ChipTone::Listening);
    }
    if active.iter().any(|r| r.status == "running") {
        return ("Partial", ChipTone::Waiting);
    }
    theme::rule_status_display(
        active.first().map(|r| r.status.as_str()).unwrap_or("waiting"),
        false,
    )
}

fn route_summary(rules: &[Rule]) -> String {
    if rules.len() == 1 {
        let r = &rules[0];
        return format!(
            "{} → {} · {}",
            r.local_port,
            r.public_port,
            r.protocol.to_uppercase()
        );
    }
    let has_tcp = rules.iter().any(|r| r.protocol.eq_ignore_ascii_case("tcp"));
    let has_udp = rules.iter().any(|r| r.protocol.eq_ignore_ascii_case("udp"));
    let proto = match (has_tcp, has_udp) {
        (true, true) => "TCP/UDP",
        (false, true) => "UDP",
        _ => "TCP",
    };
    let mut locals: Vec<u16> = rules.iter().map(|r| r.local_port).collect();
    locals.sort_unstable();
    locals.dedup();
    if locals.len() == 1 {
        format!("{} ports · {} · {}", rules.len(), locals[0], proto)
    } else {
        format!(
            "{} ports · {}–{} · {}",
            rules.len(),
            locals[0],
            locals[locals.len() - 1],
            proto
        )
    }
}

fn relay_host_part(relay: &str) -> &str {
    if let Some(rest) = relay.strip_prefix('[')
        && let Some((host, _)) = rest.split_once(']')
    {
        return host;
    }
    relay
        .rsplit_once(':')
        .map(|(host, _)| host)
        .unwrap_or(relay)
}

fn format_endpoint(relay: &str, public_port: u16) -> String {
    let host = relay_host_part(relay);
    if host.contains(':') {
        format!("[{host}]:{public_port}")
    } else {
        format!("{host}:{public_port}")
    }
}

fn matches_filter(rules: &[Rule], search: &str) -> bool {
    if search.is_empty() {
        return true;
    }
    rules.iter().any(|rule| {
        [
            rule.application_name(),
            rule.protocol.as_str(),
            rule.endpoint.as_str(),
            rule.ip.as_str(),
        ]
        .iter()
        .any(|value| value.to_lowercase().contains(search))
            || rule.local_port.to_string().contains(search)
            || rule.public_port.to_string().contains(search)
    })
}

impl Desktop {
    pub(super) fn sync_editor_with_status(&mut self) {
        let Some(status) = self.status.as_ref() else {
            return;
        };
        let groups = group_rules(&status.rules);
        if let Some(target_name) = self.pending_select_name.take()
            && let Some(found) = groups
                .iter()
                .rev()
                .find(|g| g[0].application_name() == target_name)
        {
            self.editor = Some(ForwardForm::edit(found));
            return;
        }
        if let Some(form) = self.editor.as_ref() {
            if let Some(orig_id) = form.original.as_deref() {
                if let Some(group) = groups.iter().find(|g| g[0].application_id() == orig_id) {
                    if !form.dirty {
                        self.editor = Some(ForwardForm::edit(group));
                    }
                } else {
                    self.editor = groups.first().map(|g| ForwardForm::edit(g));
                }
            }
        } else if !groups.is_empty() {
            self.editor = Some(ForwardForm::edit(&groups[0]));
        }
    }

    pub(super) fn workspace(&mut self, ctx: &egui::Context) {
        // Keyboard shortcut `/` focuses search on Applications page when not typing
        if self.page == Page::Forwards
            && self.status.is_some()
            && !ctx.wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(Key::Slash))
        {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(SEARCH_ID)));
        }

        self.topbar(ctx);
        self.sidebar(ctx);

        let is_split = self.page == Page::Forwards && self.status.is_some();
        let central_margin = if is_split {
            Margin::same(0)
        } else {
            Margin::symmetric(28, 24)
        };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(central_margin))
            .show(ctx, |ui| {
                if is_split {
                    self.forwards_split(ui);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(self.page as usize)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let cap = match self.page {
                                Page::Overview => 760.0,
                                Page::Relay => 740.0,
                                Page::Help => 780.0,
                                Page::Forwards => 760.0,
                            };
                            let w = ui.available_width().min(cap);
                            ui.set_max_width(w);
                            match self.page {
                                Page::Overview => self.overview(ui),
                                Page::Forwards => self.forwards_disconnected(ui),
                                Page::Relay => {
                                    theme::page_heading(
                                        ui,
                                        "Relay setup",
                                        "Install over SSH on a dual-stack Linux VPS, or export files for manual setup.",
                                    );
                                    self.relay(ui);
                                }
                                Page::Help => self.help(ui),
                            }
                            ui.add_space(32.0);
                        });
                }
            });

        self.remove_modal(ctx);
        self.toast_overlay(ctx);
    }

    fn topbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("topbar")
            .exact_height(46.0)
            .frame(
                Frame::new()
                    .fill(theme::TOPBAR)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                // Bottom 1px hairline
                let bar_rect = ui.max_rect();
                ui.painter().line_segment(
                    [bar_rect.left_bottom(), bar_rect.right_bottom()],
                    Stroke::new(1.0, theme::LINE),
                );

                ui.horizontal_centered(|ui| {
                    // Left: Website brand mark + breadcrumb (`Forward It / Page`)
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (mark_rect, mark_resp) =
                        ui.allocate_exact_size(vec2(17.0, 17.0), Sense::click());
                    theme::paint_brand_mark(ui.painter(), mark_rect, theme::ACCENT);
                    if mark_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if mark_resp.clicked() {
                        self.page = Page::Overview;
                    }

                    ui.label(RichText::new("Forward It").size(13.5).color(theme::MUTED));
                    ui.label(RichText::new("/").size(13.5).color(theme::SOFT));
                    ui.label(theme::text_medium(self.page.title(), 13.5, theme::STRONG));

                    // Right side controls
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;

                        if self.page == Page::Forwards && self.status.is_some() {
                            if ui
                                .add_enabled(
                                    self.busy.is_none(),
                                    StyledButton::primary("New application")
                                        .small()
                                        .icon(Icon::Plus),
                                )
                                .clicked()
                            {
                                self.editor = Some(ForwardForm::default());
                                self.editor_error = None;
                            }
                            self.search_box(ui);
                        } else {
                            let (label, tone) = match (&self.agent, &self.status) {
                                (None, _) => ("Not paired", ChipTone::Muted),
                                (Some(_), Some(s)) if s.engine_ready => {
                                    ("Service running", ChipTone::Listening)
                                }
                                (Some(_), Some(_)) => ("Engine starting", ChipTone::Waiting),
                                (Some(_), None) if self.status_error.is_empty() => {
                                    ("Checking service", ChipTone::Muted)
                                }
                                (Some(_), None) => ("Service stopped", ChipTone::Error),
                            };
                            theme::status_chip(ui, label, tone);
                        }

                        if let Some(busy) = self.busy {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.add(egui::Spinner::new().size(13.0).color(theme::ACCENT));
                                ui.label(RichText::new(busy).size(12.5).color(theme::ACCENT_TEXT));
                            });
                        } else if let Some(status) = self.update_applying.as_deref() {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.add(egui::Spinner::new().size(13.0).color(theme::ACCENT));
                                ui.label(
                                    RichText::new(status)
                                        .size(12.5)
                                        .color(theme::ACCENT_TEXT),
                                );
                            });
                        } else if let Some(info) = self.update_info.as_ref().filter(|i| i.update_available) {
                            let label = format!("Update v{}", info.latest_version);
                            if ui
                                .add(StyledButton::secondary(&label).small())
                                .clicked()
                            {
                                self.page = Page::Overview;
                            }
                        }
                    });
                });
            });
    }

    fn search_box(&mut self, ui: &mut Ui) {
        let box_w = 216.0;
        let box_h = 28.0;
        let frame = Frame::new()
            .fill(theme::BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(Margin::symmetric(8, 0));

        frame.show(ui, |ui| {
            ui.set_min_size(vec2(box_w - 16.0, box_h));
            ui.set_max_size(vec2(box_w - 16.0, box_h));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (icon_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                theme::paint_icon(ui.painter(), icon_rect, Icon::Search, theme::MUTED);

                let input_w = box_w - 66.0;
                let resp = ui.add(
                    TextEdit::singleline(&mut self.filter)
                        .id(egui::Id::new(SEARCH_ID))
                        .frame(false)
                        .font(FontId::new(12.5, FontFamily::Proportional))
                        .text_color(theme::STRONG)
                        .hint_text(RichText::new("Search").size(12.5).color(theme::SOFT))
                        .desired_width(input_w),
                );
                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.filter.clear();
                    resp.surrender_focus();
                }

                if self.filter.is_empty() {
                    // Website `.ui-kbd` keycap `/`
                    let (kbd_rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(kbd_rect, CornerRadius::same(4), theme::TOPBAR);
                    p.rect_stroke(
                        kbd_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0, theme::BORDER),
                        StrokeKind::Inside,
                    );
                    p.text(
                        kbd_rect.center(),
                        Align2::CENTER_CENTER,
                        "/",
                        FontId::new(11.0, theme::font_mono_medium()),
                        theme::SOFT,
                    );
                } else {
                    let (clr_rect, clr_resp) =
                        ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    if clr_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    theme::paint_icon(
                        ui.painter(),
                        clr_rect.shrink(3.0),
                        Icon::Close,
                        if clr_resp.hovered() {
                            theme::STRONG
                        } else {
                            theme::MUTED
                        },
                    );
                    if clr_resp.clicked() {
                        self.filter.clear();
                    }
                }
            });
        });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let app_count = self
            .status
            .as_ref()
            .map(|s| group_rules(&s.rules).len())
            .unwrap_or(0);

        egui::SidePanel::left("navigation")
            .exact_width(184.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                // Right 1px hairline
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [rect.right_top(), rect.right_bottom()],
                    Stroke::new(1.0, theme::LINE),
                );

                ui.spacing_mut().item_spacing.y = 3.0;
                for page in [Page::Overview, Page::Forwards, Page::Relay, Page::Help] {
                    let badge = (page == Page::Forwards && app_count > 0).then_some(app_count);
                    if self.nav_item(ui, page, badge) {
                        self.page = page;
                    }
                }

                // Bottom-anchored relay connection status card + version
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(concat!("Forward It v", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(theme::SOFT),
                        );
                    });

                    let (dot_color, primary_line, sub_line) = match (&self.agent, &self.status) {
                        (None, _) => (theme::SOFT, "No relay paired".to_owned(), "Set up a VPS"),
                        (Some(_), Some(s)) if s.engine_ready => {
                            (theme::SAGE, s.relay.clone(), "Dual-stack · TLS 1.3")
                        }
                        (Some(_), Some(s)) => {
                            (theme::WARN, s.relay.clone(), "Starting tunnel engine")
                        }
                        (Some(_), None) => (theme::ROSE, "Service offline".to_owned(), "Open Overview"),
                    };

                    let footer_w = ui.available_width();
                    let (f_rect, f_resp) =
                        ui.allocate_exact_size(vec2(footer_w, 46.0), Sense::click());
                    if f_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if ui.is_rect_visible(f_rect) {
                        let p = ui.painter();
                        let bg = if f_resp.hovered() {
                            theme::SURFACE
                        } else {
                            theme::TOPBAR
                        };
                        p.rect_filled(f_rect, CornerRadius::same(theme::RADIUS_MD), bg);
                        p.rect_stroke(
                            f_rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            Stroke::new(1.0, theme::LINE),
                            StrokeKind::Inside,
                        );
                        p.circle_filled(pos2(f_rect.left() + 12.0, f_rect.top() + 15.0), 3.2, dot_color);

                        let max_text_w = (f_rect.width() - 32.0).max(40.0);
                        let trimmed = truncate_text(
                            p,
                            &primary_line,
                            FontId::new(11.5, FontFamily::Monospace),
                            max_text_w,
                        );
                        p.text(
                            pos2(f_rect.left() + 22.0, f_rect.top() + 15.0),
                            Align2::LEFT_CENTER,
                            trimmed,
                            FontId::new(11.5, FontFamily::Monospace),
                            theme::INK,
                        );
                        p.text(
                            pos2(f_rect.left() + 22.0, f_rect.top() + 32.0),
                            Align2::LEFT_CENTER,
                            sub_line,
                            FontId::new(11.0, FontFamily::Proportional),
                            theme::SOFT,
                        );
                    }
                    if f_resp.clicked() {
                        self.page = if self.agent.is_none() {
                            Page::Relay
                        } else {
                            Page::Overview
                        };
                    }
                    theme::hairline(ui);
                });
            });
    }

    fn nav_item(&self, ui: &mut Ui, page: Page, badge: Option<usize>) -> bool {
        let selected = self.page == page;
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 33.0), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if selected {
                p.rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), theme::RAISED);
            } else if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), theme::SURFACE);
            }
            let icon_color = if selected {
                theme::ACCENT
            } else if resp.hovered() {
                theme::INK
            } else {
                theme::MUTED
            };
            let text_color = if selected {
                theme::STRONG
            } else if resp.hovered() {
                theme::INK
            } else {
                theme::MUTED
            };

            let icon_rect = Rect::from_center_size(
                pos2(rect.left() + 17.0, rect.center().y),
                vec2(14.0, 14.0),
            );
            theme::paint_icon(p, icon_rect, page.icon(), icon_color);

            let font = if selected {
                FontId::new(13.0, theme::font_medium())
            } else {
                FontId::new(13.0, FontFamily::Proportional)
            };
            p.text(
                pos2(rect.left() + 33.0, rect.center().y),
                Align2::LEFT_CENTER,
                page.title(),
                font,
                text_color,
            );

            if let Some(count) = badge {
                p.text(
                    pos2(rect.right() - 10.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    count.to_string(),
                    FontId::new(12.0, FontFamily::Monospace),
                    if selected { theme::MUTED } else { theme::SOFT },
                );
            }
        }
        resp.clicked()
    }

    // -----------------------------------------------------------------------
    // Overview Page
    // -----------------------------------------------------------------------

    fn overview(&mut self, ui: &mut Ui) {
        theme::page_heading(
            ui,
            "Overview",
            "The agent starts at sign-in and keeps forwarding when you close the app.",
        );

        if self.agent.is_none() {
            self.overview_unpaired(ui);
            ui.add_space(16.0);
            self.updates_card(ui);
            return;
        }

        let status = self.status.clone();
        let running = status.is_some();

        // Website Step-2 "Background service" panel
        Frame::new()
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_LG))
            .inner_margin(Margin::same(0))
            .show(ui, |ui| {
                // Header strip (.ui-head)
                Frame::new()
                    .inner_margin(Margin::symmetric(18, 12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(theme::text_medium("Background service", 15.0, theme::STRONG));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let btn = if running {
                                    StyledButton::ink("Stop service").small()
                                } else {
                                    StyledButton::primary("Start service").small()
                                };
                                if ui.add_enabled(self.busy.is_none(), btn).clicked() {
                                    if running {
                                        self.submit(Job::Stop, "Stopping the service…");
                                    } else {
                                        self.submit(Job::Start, "Starting the service…");
                                    }
                                }
                            });
                        });
                    });

                theme::hairline(ui);

                // Card body (.fi-over)
                Frame::new()
                    .inner_margin(Margin::symmetric(18, 16))
                    .show(ui, |ui| {
                        match &status {
                            Some(status) => {
                                let (dot, text_col, summary) = if status.engine_ready {
                                    (
                                        theme::SAGE,
                                        theme::ACCENT_TEXT,
                                        "Service running · tunnel engine ready",
                                    )
                                } else {
                                    (
                                        theme::WARN,
                                        theme::WARN,
                                        "Service running · starting tunnel engine",
                                    )
                                };
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let (d_rect, _) =
                                        ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                                    ui.painter().circle_filled(d_rect.center(), 3.5, dot);
                                    ui.label(theme::text_medium(summary, 14.0, text_col));
                                });
                                ui.add_space(2.0);
                                ui.label(theme::text_mono(&status.relay, 13.0, theme::MUTED));

                                let listening = status
                                    .rules
                                    .iter()
                                    .filter(|rule| rule.status == "running")
                                    .count();
                                let paused = status
                                    .rules
                                    .iter()
                                    .filter(|rule| rule.enabled == Some(false))
                                    .count();

                                ui.add_space(14.0);
                                ui.columns(3, |cols| {
                                    metric_tile(&mut cols[0], &listening.to_string(), "Listening");
                                    metric_tile(&mut cols[1], &paused.to_string(), "Paused");
                                    metric_tile(
                                        &mut cols[2],
                                        &uptime(status.uptime_seconds),
                                        "Uptime",
                                    );
                                });
                                ui.add_space(12.0);
                                let mut job = egui::text::LayoutJob::default();
                                let body_fmt = egui::TextFormat {
                                    font_id: FontId::new(12.5, FontFamily::Proportional),
                                    color: theme::MUTED,
                                    ..Default::default()
                                };
                                let mono_fmt = egui::TextFormat {
                                    font_id: FontId::new(12.5, FontFamily::Monospace),
                                    color: theme::INK,
                                    ..Default::default()
                                };
                                job.append("Public forwards can use ports ", 0.0, body_fmt.clone());
                                job.append(
                                    &format!("{} to {}", status.ports.start, status.ports.end),
                                    0.0,
                                    mono_fmt,
                                );
                                job.append(" on this relay (IPv4 + IPv6).", 0.0, body_fmt);
                                ui.add(egui::Label::new(job).wrap());
                            }
                            None if self.status_error.is_empty() => {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT));
                                    ui.label(
                                        RichText::new("Checking the background service…")
                                            .color(theme::MUTED),
                                    );
                                });
                            }
                            None => {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let (d_rect, _) =
                                        ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                                    ui.painter().circle_filled(d_rect.center(), 3.5, theme::ROSE);
                                    ui.label(theme::text_medium(
                                        &self.status_error,
                                        13.5,
                                        theme::ROSE,
                                    ));
                                });
                            }
                        }

                        ui.add_space(14.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if running
                                && ui
                                    .add(StyledButton::primary("Manage applications"))
                                    .clicked()
                            {
                                self.page = Page::Forwards;
                            }
                            if ui
                                .add_enabled(
                                    self.busy.is_none(),
                                    StyledButton::secondary("Update relay pairing…"),
                                )
                                .clicked()
                                && let Some(file) = rfd::FileDialog::new()
                                    .add_filter("Relay pairing file", &["json"])
                                    .pick_file()
                            {
                                self.submit(Job::Pair(file), "Updating relay pairing…");
                            }
                        });
                    });
            });

        // Quick glance applications preview below Overview card
        if let Some(status) = status {
            ui.add_space(16.0);
            let groups = group_rules(&status.rules);
            Frame::new()
                .fill(theme::SURFACE)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                .inner_margin(Margin::same(0))
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(18, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(theme::text_medium("Applications", 15.0, theme::STRONG));
                                ui.label(
                                    theme::text_mono(
                                        groups.len().to_string(),
                                        12.0,
                                        theme::SOFT,
                                    ),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            StyledButton::secondary("New application")
                                                .small()
                                                .icon(Icon::Plus),
                                        )
                                        .clicked()
                                    {
                                        self.editor = Some(ForwardForm::default());
                                        self.editor_error = None;
                                        self.page = Page::Forwards;
                                    }
                                });
                            });
                        });
                    theme::hairline(ui);
                    if groups.is_empty() {
                        Frame::new()
                            .inner_margin(Margin::symmetric(18, 18))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("No applications configured yet.")
                                        .size(13.5)
                                        .color(theme::INK),
                                );
                                ui.label(
                                    RichText::new(
                                        "Add a game server, SSH endpoint, or development server to forward TCP and UDP ports through your relay.",
                                    )
                                    .size(12.5)
                                    .color(theme::MUTED),
                                );
                            });
                    } else {
                        for (idx, group) in groups.iter().take(5).enumerate() {
                            if idx > 0 {
                                theme::hairline(ui);
                            }
                            let name = group[0].application_name();
                            let route = route_summary(group);
                            let (st_label, st_tone) = aggregate_status(group);
                            let is_udp =
                                group.iter().all(|r| r.protocol.eq_ignore_ascii_case("udp"));
                            let first_endpoint = group[0].endpoint.clone();

                            Frame::new()
                                .inner_margin(Margin::symmetric(18, 10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (av_rect, _) = ui.allocate_exact_size(
                                            vec2(26.0, 26.0),
                                            Sense::hover(),
                                        );
                                        theme::paint_avatar(
                                            ui.painter(),
                                            av_rect.center(),
                                            12.5,
                                            name,
                                            is_udp,
                                        );
                                        ui.add_space(4.0);
                                        let resp = ui
                                            .vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.label(theme::text_medium(
                                                    name,
                                                    13.5,
                                                    theme::STRONG,
                                                ));
                                                ui.label(theme::text_mono(
                                                    &route,
                                                    11.5,
                                                    theme::MUTED,
                                                ));
                                            })
                                            .response
                                            .interact(Sense::click());
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            self.editor = Some(ForwardForm::edit(group));
                                            self.editor_error = None;
                                            self.page = Page::Forwards;
                                        }

                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui
                                                .add(StyledButton::quiet("Copy").small())
                                                .on_hover_text(&first_endpoint)
                                                .clicked()
                                            {
                                                ui.ctx().copy_text(first_endpoint.clone());
                                                self.set_notice(
                                                    "Public address copied",
                                                    first_endpoint,
                                                );
                                            }
                                            theme::status_chip(ui, st_label, st_tone);
                                        });
                                    });
                                });
                        }
                        if groups.len() > 5 {
                            theme::hairline(ui);
                            Frame::new()
                                .inner_margin(Margin::symmetric(18, 10))
                                .show(ui, |ui| {
                                    if ui
                                        .add(
                                            StyledButton::quiet(&format!(
                                                "View all {} applications →",
                                                groups.len()
                                            ))
                                            .small(),
                                        )
                                        .clicked()
                                    {
                                        self.page = Page::Forwards;
                                    }
                                });
                        }
                    }
                });
        }

        ui.add_space(16.0);
        self.updates_card(ui);
    }

    fn updates_card(&mut self, ui: &mut Ui) {
        let info = self.update_info.clone();
        let staged = self.staged_update.as_ref().filter(|download| {
            info.as_ref().is_some_and(|check| {
                check.latest_version == download.check.latest_version
            })
        }).cloned();
        let checking = self.update_checking;
        let applying = self.update_applying.clone();
        let busy = self.busy.is_some() || checking || applying.is_some();

        Frame::new()
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_LG))
            .inner_margin(Margin::same(0))
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(18, 12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(theme::text_medium("Software updates", 15.0, theme::STRONG));
                            ui.label(theme::text_mono(
                                concat!("v", env!("CARGO_PKG_VERSION")),
                                12.0,
                                theme::SOFT,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(!busy, StyledButton::secondary("Check for updates").small())
                                    .clicked()
                                {
                                    self.start_update_check(false);
                                }
                            });
                        });
                    });

                theme::hairline(ui);

                Frame::new()
                    .inner_margin(Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;

                        if let Some(status) = applying.as_deref() {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT));
                                ui.label(theme::text_medium(status, 13.5, theme::ACCENT_TEXT));
                            });
                        } else if let Some(info) = info.as_ref().filter(|i| i.update_available) {
                            theme::share_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 8.0;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(theme::text_medium(
                                        format!(
                                            "Version {} is available",
                                            info.latest_version
                                        ),
                                        14.0,
                                        theme::STRONG,
                                    ));
                                    ui.label(theme::text_mono(
                                        format!(
                                            "({} → {})",
                                            info.current_version, info.latest_version
                                        ),
                                        12.0,
                                        theme::ACCENT_TEXT,
                                    ));
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "Desktop asset {} will be verified with SHA256SUMS from GitHub Releases.",
                                        info.asset
                                    ))
                                    .size(12.5)
                                    .color(theme::MUTED),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if info.can_auto_apply {
                                        if ui
                                            .add_enabled(
                                                !busy,
                                                StyledButton::primary(&format!(
                                                    "Download and install v{}",
                                                    info.latest_version
                                                )),
                                            )
                                            .clicked()
                                        {
                                            self.start_update_download(info.latest_version.clone());
                                        }
                                    } else if let Some(dl) = staged.as_ref() {
                                        if ui
                                            .add_enabled(
                                                !busy,
                                                StyledButton::primary("Install .deb update"),
                                            )
                                            .clicked()
                                        {
                                            self.submit(
                                                Job::InstallDebUpdate(dl.artifact_path.clone().into()),
                                                "Installing .deb package…",
                                            );
                                        }
                                        let cmd = format!("sudo apt install {}", dl.artifact_path);
                                        if ui
                                            .add(StyledButton::ink("Copy apt command").small())
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(cmd.clone());
                                            self.set_notice("Command copied", cmd);
                                        }
                                    } else if ui
                                        .add_enabled(
                                            !busy,
                                            StyledButton::primary(&format!(
                                                "Download & verify v{}",
                                                info.latest_version
                                            )),
                                        )
                                        .clicked()
                                    {
                                        self.start_update_download(info.latest_version.clone());
                                    }
                                    if !info.release_url.is_empty() {
                                        ui.hyperlink_to(
                                            theme::text_medium(
                                                "Release notes ↗",
                                                12.5,
                                                theme::ACCENT,
                                            ),
                                            &info.release_url,
                                        );
                                    }
                                });
                                if let Some(dl) = staged.as_ref().filter(|d| !d.check.can_auto_apply) {
                                    ui.label(theme::text_mono(
                                        format!("Verified SHA-256: {}…", &dl.sha256[..16.min(dl.sha256.len())]),
                                        11.5,
                                        theme::SAGE,
                                    ));
                                }
                            });
                        } else if checking {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(13.0).color(theme::ACCENT));
                                ui.label(
                                    RichText::new("Checking GitHub Releases for a newer version…")
                                        .size(13.0)
                                        .color(theme::MUTED),
                                );
                            });
                        } else if let Some(info) = info.as_ref() {
                            ui.horizontal(|ui| {
                                theme::status_chip(ui, "Up to date", ChipTone::Listening);
                                ui.label(
                                    RichText::new(format!(
                                        "Running latest release v{} ({}).",
                                        info.current_version, info.install_mode
                                    ))
                                    .size(12.5)
                                    .color(theme::MUTED),
                                );
                            });
                        } else {
                            ui.label(
                                RichText::new(
                                    "Forward It checks GitHub Releases automatically and verifies downloads against SHA256SUMS.",
                                )
                                .size(12.5)
                                .color(theme::MUTED),
                            );
                        }

                        if let Some(err) = self.update_error.as_deref() {
                            ui.label(RichText::new(err).size(12.0).color(theme::MUTED));
                        }

                        #[cfg(target_os = "linux")]
                        if dirs::config_dir().is_some_and(|dir| {
                            dir.join("systemd/user/forward-it-desktop-update.timer").is_file()
                        }) {
                            let before = self.update_prefs.auto_update;
                            ui.checkbox(
                                &mut self.update_prefs.auto_update,
                                "Allow the Linux update timer to install desktop updates",
                            );
                            if self.update_prefs.auto_update != before {
                                if let Err(err) = crate::backend::save_update_prefs(&self.dir, &self.update_prefs) {
                                    self.update_prefs.auto_update = before;
                                    self.set_error(format!("Could not save update settings: {err}"));
                                }
                            }
                        }
                    });
            });
    }

    fn overview_unpaired(&mut self, ui: &mut Ui) {
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.set_min_height(148.0);
                    ui.label(theme::text_medium(
                        "Set up a relay over SSH",
                        16.0,
                        theme::STRONG,
                    ));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Discover hosts from your SSH config, install the relay on a dual-stack Linux VPS, and pair this machine automatically.",
                        )
                        .size(13.0)
                        .color(theme::MUTED),
                    );
                    ui.add_space(16.0);
                    if ui
                        .add_enabled(
                            self.busy.is_none(),
                            StyledButton::primary("Set up a relay over SSH"),
                        )
                        .clicked()
                    {
                        self.page = Page::Relay;
                    }
                });
            });

            cols[1].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.set_min_height(148.0);
                    ui.label(theme::text_medium(
                        "Import pairing file",
                        16.0,
                        theme::STRONG,
                    ));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Already installed a Forward It relay on your VPS? Select its private pairing.json to connect this desktop.",
                        )
                        .size(13.0)
                        .color(theme::MUTED),
                    );
                    ui.add_space(16.0);
                    if ui
                        .add_enabled(
                            self.busy.is_none(),
                            StyledButton::ink("Import pairing file…"),
                        )
                        .clicked()
                        && let Some(file) = rfd::FileDialog::new()
                            .add_filter("Relay pairing file", &["json"])
                            .pick_file()
                    {
                        self.submit(Job::Pair(file), "Pairing this machine…");
                    }
                });
            });
        });

        ui.add_space(22.0);
        // Website .router__facts hairline-topped 3-column summary
        ui.columns(3, |cols| {
            fact_column(
                &mut cols[0],
                "Ports opened on your router",
                "0",
                "One outbound TLS 1.3 tunnel",
            );
            fact_column(
                &mut cols[1],
                "Protocols & IP families",
                "TCP + UDP",
                "Dual-stack IPv4 and IPv6",
            );
            fact_column(
                &mut cols[2],
                "Background service",
                "At sign-in",
                "Stays running when closed",
            );
        });

        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Need a walkthrough for your VPS firewall and relay?")
                    .size(13.0)
                    .color(theme::MUTED),
            );
            ui.hyperlink_to(
                theme::text_medium("VPS installation guide ↗", 13.0, theme::ACCENT),
                "https://forward-it.hackthe.world/setup/",
            );
        });
    }

    // -----------------------------------------------------------------------
    // Applications Page (website master-detail split layout)
    // -----------------------------------------------------------------------

    fn forwards_disconnected(&mut self, ui: &mut Ui) {
        theme::page_heading(
            ui,
            "Applications",
            "Manage applications with one or more TCP and UDP port mappings.",
        );
        theme::card_frame().show(ui, |ui| {
            ui.label(theme::text_medium(
                "Background service is not running",
                15.5,
                theme::STRONG,
            ));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Start the paired background service to manage applications and port forwards.")
                    .size(13.0)
                    .color(theme::MUTED),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(StyledButton::primary("Open Overview")).clicked() {
                    self.page = Page::Overview;
                }
                if self.agent.is_none()
                    && ui.add(StyledButton::secondary("Relay setup")).clicked()
                {
                    self.page = Page::Relay;
                }
            });
        });
    }

    fn forwards_split(&mut self, ui: &mut Ui) {
        let Some(status) = self.status.clone() else {
            return;
        };

        // Optional pending-reload strip across top of split view
        if status.pending {
            Frame::new()
                .fill(theme::WARN_BG)
                .inner_margin(Margin::symmetric(16, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (d_rect, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                        ui.painter().circle_filled(d_rect.center(), 3.0, theme::WARN);
                        ui.label(
                            RichText::new("Saved changes are waiting for the tunnel engine.")
                                .size(12.5)
                                .color(theme::WARN),
                        );
                    });
                });
            theme::hairline(ui);
        }

        let groups = group_rules(&status.rules);
        if self.editor.is_none() && !groups.is_empty() {
            self.editor = Some(ForwardForm::edit(&groups[0]));
        }

        let total = ui.available_rect_before_wrap();
        let left_w = (total.width() * 0.39).clamp(248.0, 356.0);
        let left_rect = Rect::from_min_max(total.min, pos2(total.left() + left_w, total.bottom()));
        let right_rect = Rect::from_min_max(
            pos2(total.left() + left_w + 1.0, total.top()),
            total.max,
        );

        // Allocate the whole split canvas
        ui.advance_cursor_after_rect(total);

        // Vertical 1px hairline between list and editor
        ui.painter().line_segment(
            [
                pos2(total.left() + left_w + 0.5, total.top()),
                pos2(total.left() + left_w + 0.5, total.bottom()),
            ],
            Stroke::new(1.0, theme::LINE),
        );

        // Left pane: Applications list
        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        self.forwards_list_pane(&mut left_ui, &groups);

        // Right pane: Inspector / Editor
        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        self.forwards_editor_pane(&mut right_ui, &status, &groups);
    }

    fn forwards_list_pane(&mut self, ui: &mut Ui, groups: &[Vec<Rule>]) {
        // Column header strip (.ui-win__cols) aligned with editor header (40px)
        let header_h = 40.0;
        let (h_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), header_h), Sense::hover());
        if ui.is_rect_visible(h_rect) {
            let p = ui.painter();
            p.rect_filled(h_rect, CornerRadius::ZERO, theme::BG);
            p.line_segment(
                [h_rect.left_bottom(), h_rect.right_bottom()],
                Stroke::new(1.0, theme::LINE),
            );
            p.text(
                pos2(h_rect.left() + 16.0, h_rect.center().y),
                Align2::LEFT_CENTER,
                "Application",
                FontId::new(12.0, FontFamily::Proportional),
                theme::SOFT,
            );
            p.text(
                pos2(h_rect.right() - 16.0, h_rect.center().y),
                Align2::RIGHT_CENTER,
                "Status",
                FontId::new(12.0, FontFamily::Proportional),
                theme::SOFT,
            );
        }

        let search = self.filter.trim().to_lowercase();
        let selected_id = self
            .editor
            .as_ref()
            .and_then(|f| f.original.as_deref())
            .map(str::to_owned);

        egui::ScrollArea::vertical()
            .id_salt("apps-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                let mut matched = 0usize;
                for rules in groups {
                    if !matches_filter(rules, &search) {
                        continue;
                    }
                    matched += 1;
                    let id = rules[0].application_id();
                    let name = rules[0].application_name();
                    let route = route_summary(rules);
                    let (st_label, st_tone) = aggregate_status(rules);
                    let is_udp = rules.iter().all(|r| r.protocol.eq_ignore_ascii_case("udp"));
                    let selected = selected_id.as_deref() == Some(id);

                    let row_h = 58.0;
                    let (row_rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if ui.is_rect_visible(row_rect) {
                        let p = ui.painter();
                        if selected {
                            p.rect_filled(row_rect, CornerRadius::ZERO, theme::ACCENT_DIM);
                            p.rect_filled(
                                Rect::from_min_max(
                                    row_rect.left_top(),
                                    pos2(row_rect.left() + 2.5, row_rect.bottom()),
                                ),
                                CornerRadius::ZERO,
                                theme::ACCENT,
                            );
                        } else if resp.hovered() {
                            p.rect_filled(row_rect, CornerRadius::ZERO, theme::SURFACE);
                        }
                        p.line_segment(
                            [row_rect.left_bottom(), row_rect.right_bottom()],
                            Stroke::new(1.0, theme::LINE),
                        );

                        // Avatar circle
                        let av_center = pos2(row_rect.left() + 27.0, row_rect.center().y);
                        theme::paint_avatar(p, av_center, 12.5, name, is_udp);

                        // Right-aligned status pill
                        let st_galley = p.layout_no_wrap(
                            st_label.to_owned(),
                            FontId::new(11.5, theme::font_medium()),
                            theme::INK,
                        );
                        let chip_w = st_galley.size().x + 24.0;
                        let chip_rect = Rect::from_min_size(
                            pos2(row_rect.right() - 14.0 - chip_w, row_rect.center().y - 11.0),
                            vec2(chip_w, 22.0),
                        );
                        paint_inline_chip(p, chip_rect, st_label, st_tone);

                        // Name & route text (truncated cleanly so it never touches chip)
                        let text_x = row_rect.left() + 49.0;
                        let max_text_w = (chip_rect.left() - text_x - 10.0).max(40.0);
                        let name_str = truncate_text(
                            p,
                            name,
                            FontId::new(13.5, theme::font_medium()),
                            max_text_w,
                        );
                        let route_str = truncate_text(
                            p,
                            &route,
                            FontId::new(11.5, FontFamily::Monospace),
                            max_text_w,
                        );
                        p.text(
                            pos2(text_x, row_rect.top() + 20.0),
                            Align2::LEFT_CENTER,
                            name_str,
                            FontId::new(13.5, theme::font_medium()),
                            theme::STRONG,
                        );
                        p.text(
                            pos2(text_x, row_rect.top() + 39.0),
                            Align2::LEFT_CENTER,
                            route_str,
                            FontId::new(11.5, FontFamily::Monospace),
                            if selected { theme::INK } else { theme::MUTED },
                        );
                    }

                    if resp.clicked() {
                        self.editor = Some(ForwardForm::edit(rules));
                        self.editor_error = None;
                    }
                }

                if matched == 0 {
                    Frame::new()
                        .inner_margin(Margin::symmetric(18, 28))
                        .show(ui, |ui| {
                            if groups.is_empty() {
                                ui.label(theme::text_medium(
                                    "No applications yet",
                                    14.5,
                                    theme::STRONG,
                                ));
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(
                                        "Create an application to forward TCP and UDP ports through your relay.",
                                    )
                                    .size(12.5)
                                    .color(theme::MUTED),
                                );
                                ui.add_space(12.0);
                                if ui
                                    .add(
                                        StyledButton::primary("New application")
                                            .small()
                                            .icon(Icon::Plus),
                                    )
                                    .clicked()
                                {
                                    self.editor = Some(ForwardForm::default());
                                    self.editor_error = None;
                                }
                            } else {
                                ui.label(theme::text_medium(
                                    "No matching applications",
                                    14.0,
                                    theme::STRONG,
                                ));
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Nothing matches \"{}\".",
                                        self.filter.trim()
                                    ))
                                    .size(12.5)
                                    .color(theme::MUTED),
                                );
                                ui.add_space(10.0);
                                if ui
                                    .add(StyledButton::secondary("Clear search").small())
                                    .clicked()
                                {
                                    self.filter.clear();
                                }
                            }
                        });
                }
            });
    }

    fn forwards_editor_pane(&mut self, ui: &mut Ui, status: &Status, groups: &[Vec<Rule>]) {
        if self.editor.is_none() {
            // Empty right-pane welcome when no apps exist yet
            Frame::new()
                .inner_margin(Margin::symmetric(28, 36))
                .show(ui, |ui| {
                    ui.label(theme::text_medium(
                        "Add your first application",
                        18.0,
                        theme::STRONG,
                    ));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Start from a common preset or configure custom TCP and UDP mappings. Every public port accepts both IPv4 and IPv6.",
                        )
                        .size(13.0)
                        .color(theme::MUTED),
                    );
                    ui.add_space(16.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        for (label, name, udp, ports) in PRESETS {
                            if ui.add(StyledButton::secondary(label).small()).clicked() {
                                let mut form = ForwardForm::default();
                                form.preset(name, udp, ports, status);
                                self.editor = Some(form);
                                self.editor_error = None;
                            }
                        }
                    });
                    ui.add_space(14.0);
                    if ui
                        .add(StyledButton::primary("Create custom application").icon(Icon::Plus))
                        .clicked()
                    {
                        self.editor = Some(ForwardForm::default());
                        self.editor_error = None;
                    }
                });
            return;
        }

        let live_rules: Option<Vec<Rule>> = self
            .editor
            .as_ref()
            .and_then(|f| f.original.as_deref())
            .and_then(|id| groups.iter().find(|g| g[0].application_id() == id))
            .cloned();

        let is_editing = self
            .editor
            .as_ref()
            .is_some_and(|f| f.original.is_some());
        let busy = self.busy.is_some();

        // Right pane header (.ui-head), aligned with left list header (40px)
        let header_h = 40.0;
        let pane_w = ui.available_width();
        let header_rect = Rect::from_min_size(ui.cursor().min, vec2(pane_w, header_h));
        ui.scope_builder(egui::UiBuilder::new().max_rect(header_rect), |ui| {
            ui.painter().line_segment(
                [header_rect.left_bottom(), header_rect.right_bottom()],
                Stroke::new(1.0, theme::LINE),
            );
            Frame::new()
                .inner_margin(Margin::symmetric(20, 0))
                .show(ui, |ui| {
                    ui.set_min_size(vec2((pane_w - 40.0).max(120.0), header_h));
                    ui.horizontal_centered(|ui| {
                        ui.label(theme::text_medium(
                            if is_editing {
                                "Edit application"
                            } else {
                                "New application"
                            },
                            14.0,
                            theme::STRONG,
                        ));
                        if self.editor.as_ref().is_some_and(|f| f.dirty) {
                            ui.label(
                                RichText::new("· Unsaved changes")
                                    .size(12.0)
                                    .color(theme::WARN),
                            );
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(rules) = live_rules.as_deref() {
                                let (label, tone) = aggregate_status(rules);
                                let tone = if tone == ChipTone::Listening {
                                    ChipTone::Accent
                                } else {
                                    tone
                                };
                                theme::status_chip(ui, label, tone);
                            } else if let Some(form) = self.editor.as_mut() {
                                ui.menu_button(
                                    theme::text_medium("Use a preset", 12.5, theme::ACCENT),
                                    |ui| {
                                        ui.set_min_width(230.0);
                                        for (label, name, udp, ports) in PRESETS {
                                            if ui.button(label).clicked() {
                                                form.preset(name, udp, ports, status);
                                                ui.close();
                                            }
                                        }
                                    },
                                );
                            }
                        });
                    });
                });
        });

        // Scrollable editor form body (.fi-edit__body)
        let mut save_action: Option<(Option<String>, Result<Value, String>)> = None;
        let mut toggle_action: Option<(String, bool)> = None;
        let mut remove_action: Option<String> = None;
        let mut copy_action: Option<String> = None;
        let mut discard_action = false;

        egui::ScrollArea::vertical()
            .id_salt("app-editor-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let inner_w = (pane_w - 40.0).clamp(200.0, 620.0);
                Frame::new()
                    .inner_margin(Margin::symmetric(20, 18))
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        let Some(form) = self.editor.as_mut() else {
                            return;
                        };

                        ui.add_enabled_ui(!busy, |ui| {
                            ui.spacing_mut().item_spacing.y = 14.0;

                            if theme::mono_field(
                                ui,
                                "Name",
                                &mut form.name,
                                "minecraft-java",
                                None,
                            )
                            .changed()
                            {
                                form.dirty = true;
                            }

                            let allowed_hint = format!(
                                "Allowed on this relay: {} to {}",
                                status.ports.start, status.ports.end
                            );

                            if form.ports.len() == 1 {
                                // Ultra-clean flat single-mapping layout matching site-app.png
                                let mut add_port = false;
                                let row = &mut form.ports[0];
                                if theme::mono_field(
                                    ui,
                                    "Target IP",
                                    &mut row.target_ip,
                                    "127.0.0.1 or ::1",
                                    None,
                                )
                                .changed()
                                {
                                    form.dirty = true;
                                }

                                ui.columns(2, |cols| {
                                    cols[0].vertical(|ui| {
                                        if theme::mono_field(
                                            ui,
                                            "Target port",
                                            &mut row.target_port,
                                            "25565",
                                            None,
                                        )
                                        .changed()
                                        {
                                            form.dirty = true;
                                        }
                                    });
                                    cols[1].vertical(|ui| {
                                        if theme::mono_field(
                                            ui,
                                            "Public port",
                                            &mut row.public_port,
                                            &format!("{}-{}", status.ports.start, status.ports.end),
                                            Some(&allowed_hint),
                                        )
                                        .changed()
                                        {
                                            form.dirty = true;
                                        }
                                    });
                                });

                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                                    ui.label(theme::text_medium("Protocol", 12.0, theme::MUTED));
                                    if theme::segmented_control(
                                        ui,
                                        &mut row.protocol,
                                        &[("tcp", "TCP"), ("udp", "UDP"), ("both", "TCP + UDP")],
                                    ) {
                                        form.dirty = true;
                                    }
                                    if inner_w >= 460.0 {
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui
                                                .add(
                                                    StyledButton::quiet("Add port mapping")
                                                        .small()
                                                        .icon(Icon::Plus),
                                                )
                                                .clicked()
                                            {
                                                add_port = true;
                                            }
                                        });
                                    }
                                });
                                if inner_w < 460.0
                                    && ui
                                        .add(
                                            StyledButton::quiet("Add port mapping")
                                                .small()
                                                .icon(Icon::Plus),
                                        )
                                        .clicked()
                                {
                                    add_port = true;
                                }
                                if add_port {
                                    form.ports.push(PortForm::default());
                                    form.dirty = true;
                                }
                            } else {
                                // Multi-port application layout (e.g., Valheim or mixed TCP/UDP)
                                ui.horizontal(|ui| {
                                    ui.label(theme::text_medium(
                                        format!("Port mappings ({})", form.ports.len()),
                                        12.5,
                                        theme::MUTED,
                                    ));
                                    ui.label(
                                        RichText::new(format!("· {allowed_hint}"))
                                            .size(11.5)
                                            .color(theme::SOFT),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add_enabled(
                                                form.ports.len() < 64,
                                                StyledButton::secondary("Add port mapping")
                                                    .small()
                                                    .icon(Icon::Plus),
                                            )
                                            .clicked()
                                        {
                                            form.ports.push(PortForm::default());
                                            form.dirty = true;
                                        }
                                    });
                                });

                                let mut remove_idx = None;
                                let removable = form.ports.len() > 1;
                                for (index, row) in form.ports.iter_mut().enumerate() {
                                    ui.push_id(index, |ui| {
                                        theme::subcard_frame().show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.y = 8.0;
                                            ui.horizontal(|ui| {
                                                ui.label(theme::text_medium(
                                                    format!("Mapping {}", index + 1),
                                                    12.5,
                                                    theme::INK,
                                                ));
                                                if let Some(rules) = live_rules.as_deref()
                                                    && let Some(live) = rules.get(index)
                                                {
                                                    let (st, tone) = theme::rule_status_display(
                                                        &live.status,
                                                        live.error.is_some(),
                                                    );
                                                    theme::status_chip(ui, st, tone);
                                                }
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .add_enabled(
                                                                removable,
                                                                StyledButton::quiet("Remove")
                                                                    .small(),
                                                            )
                                                            .clicked()
                                                        {
                                                            remove_idx = Some(index);
                                                        }
                                                    },
                                                );
                                            });

                                            ui.columns(3, |cols| {
                                                cols[0].vertical(|ui| {
                                                    if theme::mono_field(
                                                        ui,
                                                        "Target IP",
                                                        &mut row.target_ip,
                                                        "127.0.0.1",
                                                        None,
                                                    )
                                                    .changed()
                                                    {
                                                        form.dirty = true;
                                                    }
                                                });
                                                cols[1].vertical(|ui| {
                                                    if theme::mono_field(
                                                        ui,
                                                        "Target port",
                                                        &mut row.target_port,
                                                        "2456",
                                                        None,
                                                    )
                                                    .changed()
                                                    {
                                                        form.dirty = true;
                                                    }
                                                });
                                                cols[2].vertical(|ui| {
                                                    if theme::mono_field(
                                                        ui,
                                                        "Public port",
                                                        &mut row.public_port,
                                                        &format!(
                                                            "{}-{}",
                                                            status.ports.start, status.ports.end
                                                        ),
                                                        None,
                                                    )
                                                    .changed()
                                                    {
                                                        form.dirty = true;
                                                    }
                                                });
                                            });

                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 12.0;
                                                ui.label(theme::text_medium(
                                                    "Protocol",
                                                    12.0,
                                                    theme::MUTED,
                                                ));
                                                if theme::segmented_control(
                                                    ui,
                                                    &mut row.protocol,
                                                    &[
                                                        ("tcp", "TCP"),
                                                        ("udp", "UDP"),
                                                        ("both", "TCP + UDP"),
                                                    ],
                                                ) {
                                                    form.dirty = true;
                                                }
                                            });
                                        });
                                    });
                                }
                                if let Some(idx) = remove_idx {
                                    form.ports.remove(idx);
                                    form.dirty = true;
                                }
                            }

                            // Live rule errors from daemon (if any)
                            if let Some(rules) = live_rules.as_deref() {
                                let errs: Vec<&str> = rules
                                    .iter()
                                    .filter_map(|r| r.error.as_deref())
                                    .collect();
                                if !errs.is_empty() {
                                    Frame::new()
                                        .fill(theme::ROSE_BG)
                                        .stroke(Stroke::new(1.0, theme::ROSE_BORDER))
                                        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                                        .inner_margin(Margin::symmetric(12, 10))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            for err in errs {
                                                ui.label(
                                                    RichText::new(err)
                                                        .size(12.5)
                                                        .color(theme::ROSE),
                                                );
                                            }
                                        });
                                }
                            }

                            // Website `.fi-share` steel-blue tinted "Address to share" callout
                            let endpoints: Vec<(String, String)> =
                                if let Some(rules) = live_rules.as_deref().filter(|_| !form.dirty) {
                                    rules
                                        .iter()
                                        .map(|r| (r.protocol.to_uppercase(), r.endpoint.clone()))
                                        .collect()
                                } else {
                                    let mut preview = Vec::new();
                                    for row in &form.ports {
                                        if let Ok(port) = row.public_port.trim().parse::<u16>()
                                            && (status.ports.start..=status.ports.end)
                                                .contains(&port)
                                        {
                                            let proto = if row.protocol == "both" {
                                                "TCP+UDP".to_owned()
                                            } else {
                                                row.protocol.to_uppercase()
                                            };
                                            preview.push((
                                                proto,
                                                format_endpoint(&status.relay, port),
                                            ));
                                        }
                                    }
                                    preview
                                };

                            if !endpoints.is_empty() {
                                theme::share_frame().show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    ui.label(theme::text_medium(
                                        if endpoints.len() == 1 {
                                            "Address to share"
                                        } else {
                                            "Addresses to share"
                                        },
                                        12.0,
                                        theme::MUTED,
                                    ));
                                    for (proto, endpoint) in &endpoints {
                                        ui.horizontal(|ui| {
                                            if endpoints.len() > 1 {
                                                ui.label(theme::text_mono(
                                                    proto,
                                                    11.5,
                                                    theme::MUTED,
                                                ));
                                            }
                                            ui.label(theme::text_mono_medium(
                                                endpoint,
                                                14.5,
                                                theme::ACCENT_TEXT,
                                            ));
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let btn_label = if endpoints.len() == 1 {
                                                        "Copy address"
                                                    } else {
                                                        "Copy"
                                                    };
                                                    if ui
                                                        .add(StyledButton::ink(btn_label).small())
                                                        .clicked()
                                                    {
                                                        copy_action = Some(endpoint.clone());
                                                    }
                                                },
                                            );
                                        });
                                    }
                                });
                            }

                            if let Some(err) = self.editor_error.as_deref() {
                                ui.label(RichText::new(err).size(12.5).color(theme::ROSE));
                            }

                            // Action bar (.fi-edit__actions)
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if ui
                                    .add(StyledButton::primary("Save application"))
                                    .clicked()
                                {
                                    save_action =
                                        Some((form.original.clone(), form.spec(&status.ports)));
                                }
                                if let Some(rules) = live_rules.as_deref() {
                                    let paused =
                                        rules.iter().all(|rule| rule.enabled == Some(false));
                                    let pause_label = match (rules.len() > 1, paused) {
                                        (false, false) => "Pause",
                                        (false, true) => "Resume",
                                        (true, false) => "Pause all",
                                        (true, true) => "Resume all",
                                    };
                                    if ui.add(StyledButton::ink(pause_label)).clicked() {
                                        toggle_action =
                                            Some((rules[0].application_id().into(), paused));
                                    }
                                    if ui.add(StyledButton::quiet("Remove")).clicked() {
                                        remove_action = Some(rules[0].application_id().into());
                                    }
                                }
                                if !is_editing || form.dirty {
                                    let label = if is_editing { "Reset" } else { "Cancel" };
                                    if ui.add(StyledButton::quiet(label)).clicked() {
                                        discard_action = true;
                                    }
                                }
                            });

                            ui.label(
                                RichText::new(
                                    "Every public mapping accepts IPv4 and IPv6. All mappings are saved together.",
                                )
                                .size(11.5)
                                .color(theme::SOFT),
                            );
                        });
                    });
            });

        if let Some(endpoint) = copy_action {
            ui.ctx().copy_text(endpoint.clone());
            self.set_notice("Public address copied", endpoint);
        }
        if discard_action {
            self.editor_error = None;
            if let Some(rules) = live_rules.as_deref() {
                self.editor = Some(ForwardForm::edit(rules));
            } else {
                self.editor = groups.first().map(|g| ForwardForm::edit(g));
            }
        }
        if let Some((original, spec)) = save_action {
            match spec {
                Ok(spec) => self.submit(Job::SaveForward(original, spec), "Saving application…"),
                Err(message) => {
                    self.editor_error = Some(message);
                }
            }
        }
        if let Some((app_id, enable)) = toggle_action {
            self.submit(Job::SetEnabled(app_id, enable), "Updating application…");
        }
        if let Some(app_id) = remove_action {
            self.remove = Some(app_id);
        }
    }

    // -----------------------------------------------------------------------
    // Modals & Floating Toast (.ui-notify)
    // -----------------------------------------------------------------------

    fn remove_modal(&mut self, ctx: &egui::Context) {
        let Some(name) = self.remove.clone() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("remove forward"))
            .frame(theme::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(400.0);
                let label = self
                    .status
                    .as_ref()
                    .and_then(|status| {
                        status
                            .rules
                            .iter()
                            .find(|rule| rule.application_id() == name)
                    })
                    .map(|rule| rule.application_name())
                    .unwrap_or("application");
                ui.label(theme::text_medium(
                    format!("Remove {label}?"),
                    17.0,
                    theme::STRONG,
                ));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "All of this application’s saved port mappings will be removed from this machine.",
                    )
                    .size(13.0)
                    .color(theme::MUTED),
                );
                ui.add_space(18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm = ui.add(StyledButton::danger("Remove application")).clicked();
                    cancel = ui.add(StyledButton::secondary("Cancel")).clicked();
                });
            });
        if cancel || confirm || response.should_close() {
            self.remove = None;
        }
        if confirm {
            self.submit(Job::Remove(name), "Removing application…");
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let Some(toast) = self.toast.as_ref() else {
            return;
        };
        let title = toast.title.clone();
        let detail = toast.detail.clone();
        let is_error = toast.error;
        let mut dismiss = false;

        egui::Area::new(egui::Id::new("forward-it-toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -18.0))
            .show(ctx, |ui| {
                let border = if is_error {
                    theme::ROSE_BORDER
                } else {
                    theme::BORDER
                };
                let (ico_bg, ico_col, icon) = if is_error {
                    (theme::ROSE_BG, theme::ROSE, Icon::Alert)
                } else {
                    (theme::RAISED, theme::ACCENT, Icon::Check)
                };

                Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                    .inner_margin(Margin::symmetric(14, 12))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(160),
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;

                            let (ico_rect, _) =
                                ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                            ui.painter().circle_filled(ico_rect.center(), 15.0, ico_bg);
                            ui.painter().circle_stroke(
                                ico_rect.center(),
                                15.0,
                                Stroke::new(1.0, border),
                            );
                            theme::paint_icon(ui.painter(), ico_rect.shrink(7.0), icon, ico_col);

                            ui.vertical(|ui| {
                                ui.set_max_width(268.0);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(theme::text_medium(
                                    &title,
                                    13.0,
                                    if is_error { theme::ROSE } else { theme::STRONG },
                                ));
                                if !detail.is_empty() {
                                    ui.label(
                                        RichText::new(&detail)
                                            .font(FontId::new(12.0, FontFamily::Monospace))
                                            .color(theme::MUTED),
                                    );
                                }
                            });

                            let (x_rect, x_resp) =
                                ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                            if x_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            theme::paint_icon(
                                ui.painter(),
                                x_rect.shrink(4.0),
                                Icon::Close,
                                if x_resp.hovered() {
                                    theme::STRONG
                                } else {
                                    theme::SOFT
                                },
                            );
                            if x_resp.clicked() {
                                dismiss = true;
                            }
                        });
                    });
            });

        if dismiss {
            self.toast = None;
        }
    }

    // -----------------------------------------------------------------------
    // Help Page (matching help-1440.png)
    // -----------------------------------------------------------------------

    fn help(&self, ui: &mut Ui) {
        theme::page_heading(
            ui,
            "Help and troubleshooting",
            "What each status means, technical details, and links to the setup guide.",
        );

        // Quick documentation links
        ui.columns(3, |cols| {
            link_card(
                &mut cols[0],
                "Setup guide",
                "VPS relay setup, firewalls, and headless installs.",
                "https://forward-it.hackthe.world/setup/",
            );
            link_card(
                &mut cols[1],
                "Desktop downloads",
                "Windows installer, Linux packages, and checksums.",
                "https://forward-it.hackthe.world/download/",
            );
            link_card(
                &mut cols[2],
                "Troubleshooting FAQ",
                "Full status reference and answers to common questions.",
                "https://forward-it.hackthe.world/help/",
            );
        });

        ui.add_space(20.0);

        // "What each status means" table matching help-1440.png
        theme::card_frame().show(ui, |ui| {
            ui.label(theme::text_medium(
                "What each status means",
                16.0,
                theme::STRONG,
            ));
            ui.add_space(10.0);

            let rows: [(&str, ChipTone, &str, Option<&str>); 5] = [
                (
                    "Listening",
                    ChipTone::Listening,
                    "The relay accepted the forward. If clients still time out, check the public port and protocol in both VPS firewalls and confirm the local service responds.",
                    None,
                ),
                (
                    "Waiting",
                    ChipTone::Waiting,
                    "This machine cannot reach the relay yet. Check that forward-it-relay is running on the VPS and that the tunnel TCP port (7000) is open in both firewalls.",
                    Some("nc -vz relay.example.com 7000"),
                ),
                (
                    "Relay error",
                    ChipTone::Error,
                    "The relay rejected the connection or port. Verify the public port is in range and unused, and inspect the relay log on your VPS:",
                    Some("sudo journalctl -u forward-it-relay -n 50 --no-pager"),
                ),
                (
                    "Applying",
                    ChipTone::Accent,
                    "The background service is reloading the tunnel with your changes. This clears in a few seconds; if it persists, stop and start the service from Overview.",
                    None,
                ),
                (
                    "Paused",
                    ChipTone::Paused,
                    "You paused this application, so the relay stopped accepting traffic for its ports. Select Resume to bring it back online.",
                    None,
                ),
            ];

            let row_w = ui.available_width();
            let desc_w = (row_w - 150.0).max(160.0);
            for (i, (label, tone, desc, cmd)) in rows.iter().enumerate() {
                if i > 0 {
                    theme::hairline(ui);
                }
                Frame::new()
                    .inner_margin(Margin::symmetric(0, 10))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.allocate_ui_with_layout(
                                vec2(136.0, 24.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    theme::status_chip(ui, label, *tone);
                                },
                            );
                            ui.vertical(|ui| {
                                ui.set_width(desc_w);
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(*desc).size(13.0).color(theme::INK),
                                    )
                                    .wrap(),
                                );
                                if let Some(command) = cmd {
                                    theme::code_frame().show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.add(
                                            egui::Label::new(theme::text_mono(
                                                *command,
                                                12.0,
                                                theme::ACCENT_TEXT,
                                            ))
                                            .wrap(),
                                        );
                                    });
                                }
                            });
                        });
                    });
            }
        });

        ui.add_space(16.0);

        // Technical details spec table matching help-1440.png (.d-spec)
        theme::card_frame().show(ui, |ui| {
            ui.label(theme::text_medium(
                "Technical details",
                16.0,
                theme::STRONG,
            ));
            ui.add_space(10.0);

            let specs = [
                (
                    "Tunnel",
                    "frp 0.72.0 · TLS 1.3 with X25519MLKEM768 hybrid post-quantum key exchange",
                    false,
                ),
                (
                    "Protocols",
                    "TCP and UDP · dual-stack IPv4 and IPv6 (::) always required on the relay",
                    false,
                ),
                (
                    "Agent",
                    "Runs under your user account at sign-in and stays running when closed",
                    false,
                ),
                (
                    "Control API",
                    "Loopback-only HTTPS with per-session token and pinned certificate",
                    false,
                ),
                (
                    "Credentials",
                    "pairing.json holds the relay address, certificate, and token (keep private)",
                    false,
                ),
            ];
            for (i, (k, v, mono)) in specs.iter().enumerate() {
                if i > 0 {
                    theme::hairline(ui);
                }
                Frame::new()
                    .inner_margin(Margin::symmetric(0, 8))
                    .show(ui, |ui| {
                        theme::spec_row(ui, k, v, *mono);
                    });
            }
        });
    }
}

const PRESETS: [(&str, &str, bool, &[u16]); 5] = [
    ("Minecraft Java · TCP 25565", "Minecraft Java", false, &[25565]),
    (
        "Minecraft Bedrock · UDP 19132",
        "Minecraft Bedrock",
        true,
        &[19132],
    ),
    ("Valheim · UDP 2456–2458", "Valheim", true, &[2456, 2457, 2458]),
    ("SSH · TCP 22", "SSH", false, &[22]),
    (
        "Development server · TCP 3000",
        "Development server",
        false,
        &[3000],
    ),
];

fn metric_tile(ui: &mut Ui, value: &str, label: &str) {
    theme::metric_frame().show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), 54.0));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(theme::text_medium(value, 22.0, theme::STRONG));
            ui.label(RichText::new(label).size(12.0).color(theme::MUTED));
        });
    });
}

fn fact_column(ui: &mut Ui, label: &str, value: &str, detail: &str) {
    ui.vertical(|ui| {
        theme::hairline(ui);
        ui.add_space(10.0);
        ui.label(RichText::new(label).size(12.0).color(theme::MUTED));
        ui.add_space(3.0);
        ui.label(theme::text_medium(value, 18.0, theme::STRONG));
        ui.label(RichText::new(detail).size(12.0).color(theme::SOFT));
    });
}

fn link_card(ui: &mut Ui, title: &str, desc: &str, url: &str) {
    let resp = Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_LG))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_size(vec2(ui.available_width(), 78.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(theme::text_medium(title, 14.0, theme::STRONG));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        theme::paint_icon(ui.painter(), r, Icon::External, theme::ACCENT);
                    });
                });
                ui.label(RichText::new(desc).size(12.0).color(theme::MUTED));
            });
        })
        .response
        .interact(Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(theme::RADIUS_LG),
            Stroke::new(1.0, theme::LINE_STRONG),
            StrokeKind::Inside,
        );
    }
    if resp.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

fn paint_inline_chip(painter: &egui::Painter, rect: Rect, label: &str, tone: ChipTone) {
    let (bg, border, fg, dot) = match tone {
        ChipTone::Listening => (theme::SAGE_BG, theme::SAGE_BORDER, theme::SAGE, theme::SAGE),
        ChipTone::Accent => (
            theme::ACCENT_DIM,
            theme::ACCENT_BORDER,
            theme::ACCENT_TEXT,
            theme::ACCENT,
        ),
        ChipTone::Paused => (theme::RAISED, theme::LINE_STRONG, theme::INK, theme::INK),
        ChipTone::Waiting => (theme::WARN_BG, theme::WARN_BORDER, theme::WARN, theme::WARN),
        ChipTone::Error => (theme::ROSE_BG, theme::ROSE_BORDER, theme::ROSE, theme::ROSE),
        ChipTone::Muted => (theme::TOPBAR, theme::LINE, theme::MUTED, theme::SOFT),
    };
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_MD),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.circle_filled(pos2(rect.left() + 9.0, rect.center().y), 2.8, dot);
    painter.text(
        pos2(rect.left() + 17.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(11.5, theme::font_medium()),
        fg,
    );
}

fn truncate_text(painter: &egui::Painter, text: &str, font: FontId, max_width: f32) -> String {
    if painter
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x
        <= max_width
    {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('…');
        if painter
            .layout_no_wrap(candidate, font.clone(), Color32::WHITE)
            .size()
            .x
            > max_width
        {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn uptime(seconds: u64) -> String {
    match seconds {
        0..60 => "<1 min".into(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86400 => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
        _ => format!("{}d {}h", seconds / 86400, seconds % 86400 / 3600),
    }
}

#[cfg(test)]
mod application_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn mixed_protocol_application_expands_both_and_preserves_identity() {
        let form = ForwardForm {
            original: Some("app-existing".into()),
            name: "Game server".into(),
            ports: vec![
                PortForm {
                    protocol: "both".into(),
                    target_ip: "::1".into(),
                    target_port: "7777".into(),
                    public_port: "20000".into(),
                    enabled: Some(false),
                },
                PortForm {
                    protocol: "udp".into(),
                    target_ip: "127.0.0.1".into(),
                    target_port: "7778".into(),
                    public_port: "20001".into(),
                    enabled: None,
                },
            ],
            dirty: true,
        };
        let spec = form
            .spec(&Ports {
                start: 20000,
                end: 20100,
            })
            .unwrap();
        assert_eq!(spec["id"], "app-existing");
        let ports = spec["ports"].as_array().unwrap();
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0]["type"], "tcp");
        assert_eq!(ports[1]["type"], "udp");
        assert_eq!(ports[0]["localIP"], "::1");
        assert_eq!(ports[0]["enabled"], false);
        assert_eq!(ports[2]["remotePort"], 20001);
    }

    #[test]
    fn route_summary_and_endpoint_formatting_handle_ipv4_ipv6_and_multiport() {
        assert_eq!(
            format_endpoint("203.0.113.24:7000", 20000),
            "203.0.113.24:20000"
        );
        assert_eq!(
            format_endpoint("[2001:db8::1]:7000", 20000),
            "[2001:db8::1]:20000"
        );
        assert_eq!(theme::initials_for("minecraft-java"), "MJ");
        assert_eq!(theme::initials_for("Valheim"), "VA");
        let mut annotations = BTreeMap::new();
        annotations.insert("forward-it/application-id".into(), "app-vh".into());
        annotations.insert("forward-it/application-name".into(), "Valheim".into());
        let rules = vec![
            Rule {
                annotations: annotations.clone(),
                name: "app-vh-1".into(),
                protocol: "udp".into(),
                ip: "127.0.0.1".into(),
                local_port: 2456,
                public_port: 20030,
                enabled: Some(true),
                endpoint: "203.0.113.24:20030".into(),
                status: "running".into(),
                error: None,
            },
            Rule {
                annotations,
                name: "app-vh-2".into(),
                protocol: "udp".into(),
                ip: "127.0.0.1".into(),
                local_port: 2458,
                public_port: 20032,
                enabled: Some(true),
                endpoint: "203.0.113.24:20032".into(),
                status: "running".into(),
                error: None,
            },
        ];
        assert_eq!(route_summary(&rules), "2 ports · 2456–2458 · UDP");
        assert_eq!(aggregate_status(&rules), ("Listening", ChipTone::Listening));
    }
}
