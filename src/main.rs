#![windows_subsystem = "windows"]
mod services;

use gpui_kit::base::{Disableable, Scrollbar, ScrollbarHandle as _, ScrollbarMode};
use gpui_kit::component::{
    Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    label::Label,
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use services::ServiceItem;
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use std::os::windows::process::CommandExt;

trait HiddenCommand: CommandExt {
    fn hidden(&mut self) -> &mut Self {
        self.creation_flags(0x08000000);
        self
    }
}

impl HiddenCommand for std::process::Command {}

#[derive(Clone, Copy, PartialEq)]
enum Filter { All, Running, Stopped, Disabled }

#[derive(Clone, Copy, PartialEq)]
enum SortBy { Name, Status, Startup, Pid }

struct RustServ {
    services: Vec<ServiceItem>,
    filtered: Vec<usize>,
    query: String,
    filter: Filter,
    sort_by: SortBy,
    sort_desc: bool,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    search: Entity<InputState>,
    focus: FocusHandle,
    message: String,
    message_at: Option<Instant>,
    menu: Option<(usize, Point<Pixels>)>,
    is_admin: bool,
    admin_warning: bool,
    last_scroll: Option<Instant>,
    refreshed_at: Option<Instant>,
    info_path: String,
    info_desc: String,
    info_logon: String,
    info_deps: Vec<String>,
    info_dependents: Vec<String>,
    rec_actions: [String; 3],
    rec_reset: String,
    rec_command: String,
    pending_check: Option<(String, String)>,
    modal: Option<String>,
    prop_tab: String,
    help_topic: String,
    error_title: String,
    error_msg: String,
    menu_open: Option<String>,
    ignore_click_until: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

fn clean_display(service: &ServiceItem) -> String {
    if service.display_name.is_ascii() { service.display_name.clone() } else { service.name.clone() }
}

fn check_admin() -> bool {
    Command::new("net").args(["session"]).hidden().output().map(|o| o.status.success()).unwrap_or(false)
}

fn sc_error(out: &Output) -> String {
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    for line in text.lines() {
        let line = line.trim();
        if line.contains("FAILED") || line.contains("ERROR") {
            return line.chars().take(120).collect();
        }
    }
    for line in text.lines() {
        let line = line.trim();
        if !line.is_empty() && line.is_ascii() { return line.chars().take(120).collect(); }
    }
    "failed".to_string()
}

fn state_colors(state: &str) -> (Rgba, Rgba) {
    match state {
        "Running" => (rgb(0xdcfce7), rgb(0x00a152)),
        "Stopped" => (rgb(0xfee2e2), rgb(0xdc2626)),
        "Paused" => (rgb(0xfef3c7), rgb(0xb45309)),
        _ if state.contains("Pending") => (rgb(0xfef3c7), rgb(0xb45309)),
        _ => (rgb(0xf3f4f6), rgb(0x6b7280)),
    }
}

fn parse_failure(line: &str) -> String {
    if line.contains("RESTART") { "restart".to_string() }
    else if line.contains("RUN PROCESS") { "run".to_string() }
    else if line.contains("REBOOT") { "reboot".to_string() }
    else { "none".to_string() }
}

fn service_info(name: &str) -> (String, String, String, Vec<String>, Vec<String>, [String; 3], String, String) {
    let mut path = "-".to_string();
    let mut logon = "-".to_string();
    let mut deps: Vec<String> = Vec::new();
    if let Ok(out) = Command::new("sc").args(["qc", name]).hidden().output() {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut in_deps = false;
        for line in text.lines() {
            if line.contains("BINARY_PATH_NAME") {
                if let Some((_, r)) = line.split_once(':') { path = r.trim().to_string(); }
                in_deps = false;
            } else if line.contains("SERVICE_START_NAME") {
                if let Some((_, r)) = line.split_once(':') { logon = r.trim().to_string(); }
                in_deps = false;
            } else if line.contains("DEPENDENCIES") {
                in_deps = true;
                if let Some((_, r)) = line.split_once(':') {
                    let r = r.trim();
                    if !r.is_empty() { deps.push(r.to_string()); }
                }
            } else if in_deps {
                let t = line.trim();
                if t.is_empty() || t.contains(':') { in_deps = false; }
                else { deps.push(t.to_string()); }
            }
        }
    }
    let mut desc = "-".to_string();
    if let Ok(out) = Command::new("sc").args(["qdescription", name]).hidden().output() {
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.contains("DESCRIPTION:") {
                let inline = line.split_once(':').map(|(_, r)| r.trim()).unwrap_or("");
                if !inline.is_empty() { desc = inline.to_string(); }
                else if let Some(next) = lines.get(i + 1) {
                    let next = next.trim();
                    if !next.is_empty() { desc = next.to_string(); }
                }
            }
        }
    }
    if !desc.is_ascii() { desc = "-".to_string(); }
    let mut dependents: Vec<String> = Vec::new();
    if let Ok(out) = Command::new("sc").args(["enumdepend", name]).hidden().output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("SERVICE_NAME:") {
                if let Some((_, r)) = line.split_once(':') {
                    let r = r.trim();
                    if !r.is_empty() && r != name { dependents.push(r.to_string()); }
                }
            }
        }
    }
    let mut rec = ["none".to_string(), "none".to_string(), "none".to_string()];
    let mut rec_reset = "-".to_string();
    let mut rec_command = String::new();
    if let Ok(out) = Command::new("sc").args(["qfailure", name]).hidden().output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("RESET_PERIOD") {
                if let Some((_, r)) = line.split_once(':') { rec_reset = r.trim().to_string(); }
            } else if line.contains("FIRST_FAILURE") {
                rec[0] = parse_failure(line);
            } else if line.contains("SECOND_FAILURE") {
                rec[1] = parse_failure(line);
            } else if line.contains("SUBSEQUENT_FAILURES") {
                rec[2] = parse_failure(line);
            } else if line.contains("COMMAND_LINE") {
                if let Some((_, r)) = line.split_once(':') { rec_command = r.trim().to_string(); }
            }
        }
    }
    (path, desc, logon, deps, dependents, rec, rec_reset, rec_command)
}

impl RustServ {
    fn new(mut services: Vec<ServiceItem>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        services.sort_by_key(|s| s.name.to_lowercase());
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search services...").clean_on_escape());
        let subscription = cx.subscribe_in(&search, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = state.read(cx).value().to_string();
                this.apply_filter(true);
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let alive = this.update(cx, |this, cx| {
                    let expired = this.message_at
                        .map(|t| t.elapsed() > Duration::from_secs(3)).unwrap_or(false);
                    if expired && this.message != "Ready" {
                        this.message = "Ready".to_string();
                        this.message_at = None;
                        cx.notify();
                    }
                });
                if alive.is_err() { break; }
            }
        }).detach();
        let mut this = Self {
            services, filtered: Vec::new(), query: String::new(), filter: Filter::All,
            sort_by: SortBy::Name, sort_desc: false, selected: None,
            scroll: UniformListScrollHandle::new(), search, focus,
            message: "Select a service".to_string(), message_at: None, menu: None,
            is_admin: check_admin(), admin_warning: false,
            last_scroll: None, refreshed_at: None,
            info_path: "-".to_string(), info_desc: "-".to_string(), info_logon: "-".to_string(),
            info_deps: Vec::new(), info_dependents: Vec::new(),
            rec_actions: ["none".to_string(), "none".to_string(), "none".to_string()],
            rec_reset: "-".to_string(), rec_command: String::new(),
            pending_check: None, modal: None, prop_tab: "General".to_string(),
            help_topic: "Start and stop".to_string(),
            error_title: String::new(), error_msg: String::new(), menu_open: None,
            ignore_click_until: None,
            _subscriptions: vec![subscription],
        };
        this.apply_filter(false);
        this
    }

    fn set_message(&mut self, message: String) {
        self.message = message;
        self.message_at = Some(Instant::now());
    }

    fn ignore_clicks(&mut self) {
        self.ignore_click_until = Some(Instant::now() + Duration::from_millis(400));
    }

    fn clicks_ignored(&self) -> bool {
        self.ignore_click_until.map(|t| Instant::now() < t).unwrap_or(false)
    }

    fn close_modal(&mut self) {
        self.modal = None;
        self.ignore_clicks();
    }

    fn open_help(&mut self) {
        self.help_topic = "Start and stop".to_string();
        self.modal = Some("help".to_string());
        self.ignore_clicks();
    }

    fn schedule_redraw(&self, cx: &mut Context<Self>, millis: u64) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(millis)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }).detach();
    }

    fn show_error(&mut self, title: String, msg: String) {
        self.error_title = title;
        self.error_msg = msg;
        self.modal = Some("error".to_string());
    }

    fn check_pending(&mut self, round: usize) {
        let Some((name, action)) = self.pending_check.clone() else { return; };
        let Some(service) = self.services.iter().find(|s| s.name == name) else {
            self.pending_check = None; return;
        };
        let state = service.state.clone();
        if action == "stop" {
            if state == "Stopped" { self.pending_check = None; }
            else if round >= 2 && state == "Running" {
                self.set_message(format!("{}: started again by itself", name));
                self.show_error("Started again".to_string(),
                    format!("{} was stopped, but it started again by itself.\nAnother service may need it.", name));
                self.pending_check = None;
            }
        } else if action == "start" || action == "restart" {
            if state == "Running" { self.pending_check = None; }
            else if round >= 2 && state == "Stopped" {
                self.set_message(format!("{}: stopped again by itself", name));
                let stopped_deps: Vec<String> = self.info_deps.iter().filter(|d| {
                    self.services.iter().find(|s| &s.name == *d)
                        .map(|s| s.state != "Running").unwrap_or(false)
                }).cloned().collect();
                let msg = if !self.is_admin {
                    format!("{} started, then stopped by itself.\nRustServ is not running as Administrator.\nUse Run as Administrator at the top, then try again.", name)
                } else if !stopped_deps.is_empty() {
                    format!("{} started, then stopped by itself.\nIt needs these services first, and they are not running:\n{}", name, stopped_deps.join(", "))
                } else if self.info_deps.is_empty() {
                    format!("{} started, then stopped by itself.\nIt has no dependencies.\nSome services stop when there is no work to do. This is normal for them.", name)
                } else {
                    format!("{} started, then stopped by itself.\nIts dependencies are running: {}\nSome services stop when there is no work to do. This is normal for them.", name, self.info_deps.join(", "))
                };
                self.show_error("Service stopped again".to_string(), msg);
                self.pending_check = None;
            }
        } else {
            self.pending_check = None;
        }
    }

    fn schedule_poll(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for round in 0..5 {
                cx.background_executor().timer(Duration::from_millis(1000)).await;
                let _ = this.update(cx, |this, cx| {
                    this.refresh();
                    this.check_pending(round);
                    cx.notify();
                });
            }
        }).detach();
    }

    fn apply_filter(&mut self, scroll_top: bool) {
        let query = self.query.to_lowercase();
        self.filtered = self.services.iter().enumerate().filter(|(_, s)| {
            let mf = match self.filter {
                Filter::All => true,
                Filter::Running => s.state == "Running",
                Filter::Stopped => s.state == "Stopped",
                Filter::Disabled => s.start_type == "Disabled",
            };
            let mq = query.is_empty() || s.name.to_lowercase().contains(&query)
                || s.display_name.to_lowercase().contains(&query);
            mf && mq
        }).map(|(ix, _)| ix).collect();
        let services = &self.services;
        match self.sort_by {
            SortBy::Name => self.filtered.sort_by_key(|&ix| services[ix].name.to_lowercase()),
            SortBy::Status => self.filtered.sort_by(|&a, &b| services[b].state.cmp(&services[a].state)
                .then(services[a].name.to_lowercase().cmp(&services[b].name.to_lowercase()))),
            SortBy::Startup => self.filtered.sort_by(|&a, &b| services[a].start_type.cmp(&services[b].start_type)
                .then(services[a].name.to_lowercase().cmp(&services[b].name.to_lowercase()))),
            SortBy::Pid => self.filtered.sort_by_key(|&ix| services[ix].pid),
        }
        if self.sort_desc { self.filtered.reverse(); }
        if scroll_top && !self.filtered.is_empty() {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
    }

    fn set_sort(&mut self, sort_by: SortBy) {
        if self.sort_by == sort_by { self.sort_desc = !self.sort_desc; }
        else { self.sort_by = sort_by; self.sort_desc = false; }
        self.apply_filter(true);
    }

    fn refresh(&mut self) {
        let selected_name = self.selected.map(|ix| self.services[ix].name.clone());
        self.services = services::list_services();
        self.services.sort_by_key(|s| s.name.to_lowercase());
        self.selected = selected_name.and_then(|n| self.services.iter().position(|s| s.name == n));
        self.apply_filter(false);
    }

    fn load_info(&mut self, ix: usize) {
        let (path, desc, logon, deps, dependents, rec, rec_reset, rec_command) =
            service_info(&self.services[ix].name);
        self.info_path = path; self.info_desc = desc; self.info_logon = logon;
        self.info_deps = deps; self.info_dependents = dependents;
        self.rec_actions = rec; self.rec_reset = rec_reset; self.rec_command = rec_command;
    }

    fn select(&mut self, ix: usize) {
        if self.selected != Some(ix) {
            self.message = "Ready".to_string();
            self.message_at = None;
            self.admin_warning = false;
            self.load_info(ix);
        }
        self.selected = Some(ix);
    }

    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() { return; }
        let current = self.selected.and_then(|ix| self.filtered.iter().position(|&f| f == ix)).unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, self.filtered.len() as isize - 1) as usize;
        let ix = self.filtered[next];
        self.select(ix);
        self.scroll.scroll_to_item(next, ScrollStrategy::Center);
    }

    fn jump_to_letter(&mut self, letter: char) {
        if let Some(position) = self.filtered.iter().position(|&ix| {
            self.services[ix].name.chars().next().map(|c| c.to_ascii_uppercase() == letter).unwrap_or(false)
        }) {
            let ix = self.filtered[position];
            self.select(ix);
            self.scroll.scroll_to_item(position, ScrollStrategy::Top);
        }
    }

    fn percent(&self) -> i32 {
        let offset = -self.scroll.offset().y;
        let max = self.scroll.content_size().height - self.scroll.viewport_bounds().size.height;
        if max <= px(0.0) { return 0; }
        ((offset / max) * 100.0).clamp(0.0, 100.0) as i32
    }

    fn current_letter(&self) -> Option<char> {
        if self.filtered.is_empty() { return None; }
        let position = ((-self.scroll.offset().y) / px(28.0)) as usize;
        let position = position.min(self.filtered.len() - 1);
        self.services[self.filtered[position]].name.chars().next().map(|c| c.to_ascii_uppercase())
    }

    fn action_error(&mut self, action: &str, name: &str, err: String) {
        self.set_message(format!("{}: {}", name, err));
        self.admin_warning = !self.is_admin;
        if !self.is_admin {
            self.show_error("Administrator required".to_string(),
                format!("RustServ is not running as Administrator,\nso Windows will not let it {} {}.\nUse Run as Administrator at the top, then try again.", action, name));
        } else {
            self.show_error(format!("Could not {} service", action),
                format!("Windows could not {} {}.\n{}", action, name, err));
        }
    }

    fn run_action(&mut self, action: &str, ix: usize, cx: &mut Context<Self>) {
        let name = self.services[ix].name.clone();
        let output = if action == "restart" {
            let _ = Command::new("sc").args(["stop", &name]).hidden().output();
            std::thread::sleep(Duration::from_millis(800));
            Command::new("sc").args(["start", &name]).hidden().output()
        } else if action == "resume" {
            Command::new("sc").args(["continue", &name]).hidden().output()
        } else {
            Command::new("sc").args([action, &name]).hidden().output()
        };
        match output {
            Ok(out) if out.status.success() => {
                self.set_message(format!("✓ {}: {} sent", name, action));
                self.admin_warning = false;
                self.pending_check = Some((name, action.to_string()));
            }
            Ok(out) => {
                let err = sc_error(&out);
                self.action_error(action, &name, err);
            }
            Err(err) => {
                self.action_error(action, &name, err.to_string());
            }
        }
        self.menu = None;
        self.menu_open = None;
        self.ignore_clicks();
        self.refresh();
        self.schedule_poll(cx);
    }

    fn set_startup(&mut self, value: &str, label: &str, ix: usize) {
        let name = self.services[ix].name.clone();
        let output = Command::new("sc").args(["config", &name, "start=", value]).hidden().output();
        match output {
            Ok(out) if out.status.success() => {
                self.set_message(format!("✓ {}: startup set to {}", name, label));
                self.admin_warning = false;
            }
            Ok(out) => {
                let err = sc_error(&out);
                self.action_error("change", &name, err);
            }
            Err(err) => {
                self.action_error("change", &name, err.to_string());
            }
        }
        self.refresh();
    }

    fn set_logon(&mut self, account: &str, label: &str, ix: usize) {
        let name = self.services[ix].name.clone();
        let output = Command::new("sc").args(["config", &name, "obj=", account]).hidden().output();
        match output {
            Ok(out) if out.status.success() => {
                self.set_message(format!("✓ {}: log on as {}", name, label));
                self.admin_warning = false;
                self.load_info(ix);
            }
            Ok(out) => {
                let err = sc_error(&out);
                self.action_error("change", &name, err);
            }
            Err(err) => {
                self.action_error("change", &name, err.to_string());
            }
        }
    }

    fn apply_recovery(&mut self, ix: usize) {
        let name = self.services[ix].name.clone();
        if self.rec_actions.iter().any(|a| a == "run") && self.rec_command.is_empty() {
            self.show_error("No program set".to_string(),
                "Run a Program needs a program path.\nThis service has none, so pick another action.".to_string());
            return;
        }
        let actions = self.rec_actions.iter()
            .map(|a| format!("{}/60000", a)).collect::<Vec<_>>().join("/");
        let mut args = vec!["failure".to_string(), name.clone(),
            "reset=".to_string(), "86400".to_string(),
            "actions=".to_string(), actions];
        if self.rec_actions.iter().any(|a| a == "run") {
            args.push("command=".to_string());
            args.push(self.rec_command.clone());
        }
        if self.rec_actions.iter().any(|a| a == "reboot") {
            args.push("reboot=".to_string());
            args.push("Service failed, restarting PC".to_string());
        }
        match Command::new("sc").args(&args).hidden().output() {
            Ok(out) if out.status.success() => {
                self.set_message(format!("✓ {}: recovery saved", name));
                self.admin_warning = false;
                self.load_info(ix);
            }
            Ok(out) => {
                let err = sc_error(&out);
                self.action_error("change", &name, err);
            }
            Err(err) => {
                self.action_error("change", &name, err.to_string());
            }
        }
    }

    fn export_list(&mut self) {
        let mut text = String::from("Name\tStatus\tStartup\tPID\tDisplay Name\r\n");
        for s in &self.services {
            text.push_str(&format!("{}\t{}\t{}\t{}\t{}\r\n", s.name, s.state, s.start_type, s.pid, clean_display(s)));
        }
        let path = std::env::current_dir().unwrap_or_default().join("rustserv-services.txt");
        match std::fs::write(&path, text) {
            Ok(_) => {
                self.set_message(format!("✓ Exported: {}", path.display()));
                let _ = Command::new("explorer")
                    .arg(format!("/select,{}", path.display())).spawn();
            }
            Err(e) => self.show_error("Export failed".to_string(), e.to_string()),
        }
        self.menu_open = None;
        self.ignore_clicks();
    }

    fn restart_as_admin(&mut self, cx: &mut Context<Self>) {
        if self.is_admin || self.menu_open.is_some() || self.clicks_ignored() { return; }
        if let Ok(exe) = std::env::current_exe() {
            let path = exe.to_string_lossy().replace('\'', "''");
            let _ = Command::new("powershell")
                .hidden()
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &format!("Start-Process -FilePath '{}' -Verb RunAs", path)]).spawn();
            cx.quit();
        }
    }
}

impl Render for RustServ {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.services.len();
        let running = self.services.iter().filter(|s| s.state == "Running").count();
        let stopped = total - running;
        let disabled = self.services.iter().filter(|s| s.start_type == "Disabled").count();
        let shown = self.filtered.len();
        let percent = self.percent();
        let current_letter = self.current_letter();
        let letter_h = ((window.bounds().size.height - px(300.0)) / 26.0).max(px(11.0));
        let viewport_h = self.scroll.viewport_bounds().size.height;
        let percent_top = (viewport_h * (percent as f32 / 100.0))
            .min((viewport_h - px(28.0)).max(px(0.0))).max(px(0.0));
        let show_percent = self.last_scroll.map(|t| t.elapsed() < Duration::from_millis(900)).unwrap_or(false);
        let just_refreshed = self.refreshed_at.map(|t| t.elapsed() < Duration::from_millis(1500)).unwrap_or(false);
        let has_letter: Vec<bool> = ('A'..='Z').map(|letter| {
            self.filtered.iter().any(|&ix| self.services[ix].name.chars().next()
                .map(|c| c.to_ascii_uppercase() == letter).unwrap_or(false))
        }).collect();

        let selected = self.selected.map(|ix| &self.services[ix]);
        let detail_name = selected.map(|s| s.name.clone()).unwrap_or_else(|| "No service selected".to_string());
        let detail_display = selected.map(|s| clean_display(s)).unwrap_or_else(|| "-".to_string());
        let detail_state = selected.map(|s| s.state.clone()).unwrap_or_else(|| "-".to_string());
        let detail_start = selected.map(|s| s.start_type.clone()).unwrap_or_else(|| "-".to_string());
        let detail_pid = selected.map(|s| if s.pid == 0 { "-".to_string() } else { s.pid.to_string() })
            .unwrap_or_else(|| "-".to_string());
        let is_running = selected.map(|s| s.state == "Running").unwrap_or(false);
        let is_paused = selected.map(|s| s.state == "Paused").unwrap_or(false);
        let has_selected = self.selected.is_some();
        let selected_ix = self.selected.unwrap_or(0);
        let info_path = self.info_path.clone();
        let info_path_copy = info_path.clone();
        let info_desc = self.info_desc.clone();
        let info_logon = self.info_logon.clone();
        let rec_actions = self.rec_actions.clone();
        let rec_reset = self.rec_reset.clone();
        let rec_command = self.rec_command.clone();
        let is_admin = self.is_admin;
        let modal = self.modal.clone();
        let prop_tab = self.prop_tab.clone();
        let help_topic = self.help_topic.clone();
        let error_title = self.error_title.clone();
        let error_msg = self.error_msg.clone();
        let menu_open = self.menu_open.clone();
        let (detail_pill_bg, detail_pill_fg) = state_colors(&detail_state);
        let message = self.message.clone();
        let message_ok = message.starts_with('✓');
        let message_bad = message.contains("FAILED") || message.contains("stopped again")
            || message.contains("started again");

        let dep_rows: Vec<(String, String)> = self.info_deps.iter().map(|d| {
            let st = self.services.iter().find(|s| &s.name == d)
                .map(|s| s.state.clone()).unwrap_or_else(|| "Unknown".to_string());
            (d.clone(), st)
        }).collect();
        let dependent_rows: Vec<(String, String)> = self.info_dependents.iter().map(|d| {
            let st = self.services.iter().find(|s| &s.name == d)
                .map(|s| s.state.clone()).unwrap_or_else(|| "Unknown".to_string());
            (d.clone(), st)
        }).collect();

        let stat_card = |label: &'static str, value: usize, color: Rgba| {
            div().flex_1().min_w_0().px_3().py_1().rounded_md()
                .bg(rgb(0xffffff).alpha(0.7)).border_1().border_color(rgb(0xe5e7eb))
                .child(div().text_xs().text_color(rgb(0x6b7280)).child(label))
                .child(div().text_lg().text_color(color).child(value.to_string()))
        };

        let chip = |id: &'static str, label: String, filter: Filter, active: bool,
                    active_bg: Rgba, hover_bg: Rgba| {
            div().id(id).px_3().py_1().rounded_md().cursor_pointer().border_1().text_sm()
                .when(active, |t| t.bg(active_bg).border_color(active_bg).text_color(rgb(0xffffff)))
                .when(!active, |t| t.bg(rgb(0xffffff).alpha(0.7)).border_color(rgb(0xd1d5db)).text_color(rgb(0x1f2937)))
                .hover(move |s| s.bg(hover_bg).text_color(rgb(0x111827)))
                .active(|s| s.bg(rgb(0xd1d5db)).text_color(rgb(0x111827)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filter = filter; this.apply_filter(true); cx.notify();
                })).child(label)
        };

        let detail_row = |label: &'static str, value: String| {
            div().flex().flex_col().gap_1().min_w_0().flex_shrink_0()
                .child(div().text_xs().text_color(rgb(0x6b7280)).child(label))
                .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(value))
        };

        let startup_button = |id: &'static str, label: &'static str, value: &'static str,
                              full_label: &'static str, active: bool, color: Rgba, hover_bg: Rgba| {
            div().id(id).flex_1().py_1().flex().items_center().justify_center()
                .rounded_md().border_1().text_xs()
                .when(active, |t| t.bg(color).border_color(color).text_color(rgb(0xffffff)))
                .when(!active, |t| t.bg(rgb(0xffffff).alpha(0.6)).border_color(color).text_color(color).cursor_pointer())
                .when(has_selected && !active, |t| {
                    t.hover(move |s| s.bg(hover_bg).text_color(color))
                        .active(|s| s.bg(rgb(0xe5e7eb)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_startup(value, full_label, selected_ix); cx.notify();
                        }))
                }).child(label)
        };

        let sort_mark = |sort_by: SortBy| {
            if self.sort_by == sort_by { if self.sort_desc { " ↓" } else { " ↑" } } else { "" }
        };

        let menu_label = |id: &'static str, label: &'static str, open: bool| {
            div().id(id).px_3().py_1().rounded_sm().cursor_pointer().text_sm()
                .text_color(rgb(0xffffff))
                .when(open, |t| t.bg(rgb(0x00c853)).text_color(rgb(0x052e16)))
                .hover(|s| s.bg(rgb(0x1f2937)).text_color(rgb(0x00ff88)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.menu_open.as_deref() == Some(label) { this.menu_open = None; }
                    else { this.menu_open = Some(label.to_string()); }
                    cx.notify();
                })).child(label)
        };

        div().relative().flex().flex_col().size_full().p_4().gap_3()
            .bg(rgb(0xf4f6f8).alpha(0.82)).text_color(rgb(0x1f2937))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                match key {
                    "escape" => { this.menu = None; this.menu_open = None; this.close_modal(); cx.notify(); return; }
                    "down" => { this.move_selection(1); cx.notify(); return; }
                    "up" => { this.move_selection(-1); cx.notify(); return; }
                    "pagedown" => { this.move_selection(20); cx.notify(); return; }
                    "pageup" => { this.move_selection(-20); cx.notify(); return; }
                    _ => {}
                }
                if event.keystroke.modifiers.control && key == "f" {
                    let handle = this.search.read(cx).focus_handle(cx);
                    window.focus(&handle, cx); return;
                }
                if !event.keystroke.modifiers.modified() && key.len() == 1 {
                    if let Some(letter) = key.chars().next() {
                        if letter.is_ascii_alphabetic() {
                            this.jump_to_letter(letter.to_ascii_uppercase()); cx.notify();
                        }
                    }
                }
            }))
            .child(div().flex().items_center().gap_1().px_2().py_1().rounded_md()
                .bg(rgb(0x111827).alpha(0.94)).border_1().border_color(rgb(0x00c853).alpha(0.45))
                .child(div().px_2().text_sm().text_color(rgb(0x00ff88)).child("●"))
                .child(menu_label("m-file", "File", menu_open.as_deref() == Some("File")))
                .child(menu_label("m-action", "Action", menu_open.as_deref() == Some("Action")))
                .child(menu_label("m-view", "View", menu_open.as_deref() == Some("View")))
                .child(menu_label("m-help", "Help", menu_open.as_deref() == Some("Help"))))
            .child(div().flex().items_center().gap_3()
                .child(div().w(px(270.0)).flex_shrink_0()
                    .child(Label::new("RustServ").text_xl())
                    .child(div().flex().items_center().gap_2()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child("Windows services"))
                        .child(div().id("admin-badge").px_2().rounded_full().text_xs()
                            .bg(if is_admin { rgb(0xdcfce7) } else { rgb(0xfef3c7) })
                            .text_color(if is_admin { rgb(0x00a152) } else { rgb(0xb45309) })
                            .when(!is_admin, |t| t.cursor_pointer()
                                .hover(|s| s.bg(rgb(0xfde68a)).text_color(rgb(0xb45309)))
                                .active(|s| s.bg(rgb(0xfcd34d)))
                                .on_click(cx.listener(|this, _, _, cx| { this.restart_as_admin(cx); })))
                            .child(if is_admin { "Administrator" } else { "Run as Administrator" }))))
                .child(stat_card("TOTAL", total, rgb(0x111827)))
                .child(stat_card("RUNNING", running, rgb(0x00a152)))
                .child(stat_card("STOPPED", stopped, rgb(0xdc2626))))
            .child(div().flex().gap_2().items_center()
                .child(chip("all", format!("All ({})", total), Filter::All, self.filter == Filter::All, rgb(0x111827), rgb(0xe5e7eb)))
                .child(chip("running", format!("Running ({})", running), Filter::Running, self.filter == Filter::Running, rgb(0x00c853), rgb(0xdcfce7)))
                .child(chip("stopped", format!("Stopped ({})", stopped), Filter::Stopped, self.filter == Filter::Stopped, rgb(0xdc2626), rgb(0xfee2e2)))
                .child(chip("disabled", format!("Disabled ({})", disabled), Filter::Disabled, self.filter == Filter::Disabled, rgb(0x991b1b), rgb(0xfee2e2)))
                .child(div().id("refresh").px_3().py_1().rounded_md().cursor_pointer().border_1().text_sm()
                    .when(just_refreshed, |t| t.bg(rgb(0x00c853)).border_color(rgb(0x00c853)).text_color(rgb(0xffffff)))
                    .when(!just_refreshed, |t| t.bg(rgb(0xffffff).alpha(0.7)).border_color(rgb(0xd1d5db))
                        .text_color(rgb(0x1f2937)).hover(|s| s.bg(rgb(0xdcfce7)).text_color(rgb(0x111827))))
                    .active(|s| s.bg(rgb(0xa7f3d0)).text_color(rgb(0x111827)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh(); this.refreshed_at = Some(Instant::now());
                        this.set_message(format!("✓ Refreshed: {} services", this.services.len()));
                        this.schedule_redraw(cx, 1600); cx.notify();
                    }))
                    .child(if just_refreshed { "✓ Refreshed" } else { "Refresh" }))
                .child(div().flex_1().min_w_0().child(
                    Input::new(&self.search).cleanable(true)
                        .prefix(Icon::new(IconName::Search).small()))))
            .child(div().flex().flex_row().flex_1().min_h_0().gap_3()
                .child(div().flex().flex_col().flex_1().min_w_0().min_h_0().gap_2()
                    .child(div().flex().gap_4().px_3().py_2().rounded_md()
                        .bg(rgb(0xe5e7eb).alpha(0.9)).text_color(rgb(0x374151))
                        .child(div().id("sort-name").w(px(230.0)).flex_shrink_0().cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| { this.set_sort(SortBy::Name); cx.notify(); }))
                            .child(format!("Name{}", sort_mark(SortBy::Name))))
                        .child(div().id("sort-status").w(px(105.0)).flex_shrink_0().cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| { this.set_sort(SortBy::Status); cx.notify(); }))
                            .child(format!("Status{}", sort_mark(SortBy::Status))))
                        .child(div().id("sort-startup").w(px(105.0)).flex_shrink_0().cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| { this.set_sort(SortBy::Startup); cx.notify(); }))
                            .child(format!("Startup{}", sort_mark(SortBy::Startup))))
                        .child(div().id("sort-pid").w(px(70.0)).flex_shrink_0().cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| { this.set_sort(SortBy::Pid); cx.notify(); }))
                            .child(format!("PID{}", sort_mark(SortBy::Pid))))
                        .child(div().flex_1().min_w_0().pr(px(56.0)).child("Display Name")))
                    .child(div().flex().flex_1().min_h_0().gap_2()
                        .child(div().relative().flex_1().min_w_0().rounded_md()
                            .bg(rgb(0xffffff).alpha(0.55))
                            .on_scroll(cx.listener(|this, _, _, cx| {
                                this.last_scroll = Some(Instant::now());
                                this.schedule_redraw(cx, 950); cx.notify();
                            }))
                            .when(shown == 0, |t| t.child(div().size_full().flex().items_center()
                                .justify_center().child(Label::new("No services found"))))
                            .when(shown > 0, |t| t
                                .child(uniform_list("services", shown,
                                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                        range.map(|position| {
                                            let ix = this.filtered[position];
                                            let service = &this.services[ix];
                                            let running = service.state == "Running";
                                            let pending = service.state.contains("Pending");
                                            let paused = service.state == "Paused";
                                            let dot = if running { rgb(0x00c853) }
                                                else if pending || paused { rgb(0xf59e0b) }
                                                else if service.start_type == "Disabled" { rgb(0x991b1b) }
                                                else { rgb(0xef4444) };
                                            let (pill_bg, pill_fg) = state_colors(&service.state);
                                            let selected = this.selected == Some(ix);
                                            let zebra = position % 2 == 1;
                                            let display = clean_display(service);
                                            let display_tip = display.clone();
                                            div().id(position).flex().items_center().gap_4().w_full()
                                                .h(px(28.0)).px_3().cursor_pointer().border_b_1()
                                                .border_color(rgb(0xcbd5e1))
                                                .bg(if zebra { rgb(0xdde3ea) } else { rgb(0xffffff) })
                                                .when(selected, |t| t.bg(rgb(0xa7f3d0)))
                                                .hover(|s| s.bg(rgb(0xbbf7d0)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if this.clicks_ignored() || this.modal.is_some() { return; }
                                                    this.select(ix); this.menu = None; cx.notify();
                                                }))
                                                .on_mouse_down(MouseButton::Left, cx.listener(
                                                    move |this, event: &MouseDownEvent, _, cx| {
                                                        if this.clicks_ignored() || this.modal.is_some() { return; }
                                                        if event.click_count >= 2 {
                                                            this.select(ix);
                                                            if running { this.run_action("stop", ix, cx); }
                                                            else { this.run_action("start", ix, cx); }
                                                            cx.notify();
                                                        }
                                                    }))
                                                .on_mouse_down(MouseButton::Right, cx.listener(
                                                    move |this, event: &MouseDownEvent, _, cx| {
                                                        if this.modal.is_some() { return; }
                                                        this.select(ix);
                                                        this.menu = Some((ix, event.position));
                                                        cx.notify();
                                                    }))
                                                .child(div().flex().items_center().gap_2().w(px(230.0)).flex_shrink_0()
                                                    .child(div().w(px(8.0)).h(px(8.0)).rounded_full().flex_shrink_0().bg(dot))
                                                    .child(div().flex_1().min_w_0().overflow_hidden()
                                                        .whitespace_nowrap().text_ellipsis().child(service.name.clone())))
                                                .child(div().w(px(105.0)).flex_shrink_0()
                                                    .child(div().w(px(96.0)).h(px(20.0)).flex().items_center()
                                                        .justify_center().rounded_full().bg(pill_bg).text_xs()
                                                        .text_color(pill_fg).child(service.state.clone())))
                                                .child(div().w(px(105.0)).flex_shrink_0()
                                                    .text_color(if service.start_type == "Disabled" { rgb(0x991b1b) }
                                                        else if service.start_type == "Automatic" { rgb(0x00a152) }
                                                        else { rgb(0x2563eb) })
                                                    .child(service.start_type.clone()))
                                                .child(div().w(px(70.0)).flex_shrink_0()
                                                    .child(if service.pid == 0 { "-".to_string() } else { service.pid.to_string() }))
                                                .child(div().id(("display", position)).flex_1().min_w_0().pr(px(56.0))
                                                    .overflow_hidden().whitespace_nowrap().text_ellipsis()
                                                    .text_color(rgb(0x4b5563))
                                                    .tooltip(move |_, cx| cx.new(|_| Tooltip::new(display_tip.clone())).into())
                                                    .child(display))
                                        }).collect::<Vec<_>>()
                                    })).track_scroll(&self.scroll).size_full())
                                .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always)
                                    .styles(|styles| styles
                                        .track(|s| s.width(px(16.0)).bg(rgb(0x000000).alpha(0.0).into()))
                                        .track_hover(|s| s.bg(rgb(0x000000).alpha(0.0).into()))
                                        .thumb(|s| s.width(px(6.0)).inset(px(5.0)).radius(px(3.0))
                                            .min_length(px(44.0)).bg(rgb(0x00c853).alpha(0.55)))
                                        .thumb_hover(|s| s.width(px(10.0)).bg(rgb(0x00ff88)))
                                        .thumb_active(|s| s.width(px(10.0)).bg(rgb(0x00ff88)))))
                                .when(show_percent, |t| t.child(div().absolute().right(px(20.0))
                                    .top(percent_top).px_1().rounded_sm().bg(rgb(0x111827).alpha(0.85))
                                    .text_xs().text_color(rgb(0x00ff88)).child(format!("{}%", percent))))))
                        .child(div().flex().flex_col().items_center()
                            .children(('A'..='Z').enumerate().map(|(index, letter)| {
                                let active = current_letter == Some(letter);
                                let exists = has_letter[index];
                                div().id(letter.to_string()).w(px(24.0)).h(letter_h).flex()
                                    .items_center().justify_center().rounded_sm().cursor_pointer().text_xs()
                                    .text_color(if active { rgb(0x00a152) }
                                        else if exists { rgb(0x6b7280) } else { rgb(0xd1d5db) })
                                    .when(active, |t| t.bg(rgb(0xdcfce7)))
                                    .hover(|s| s.bg(rgb(0xdcfce7)).text_color(rgb(0x00a152)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.jump_to_letter(letter); cx.notify();
                                    })).child(letter.to_string())
                            })))))
                .child(div().id("details").flex().flex_col().gap_3().w(px(240.0)).flex_shrink_0()
                    .min_h_0().overflow_y_scroll().p_4().rounded_md()
                    .bg(rgb(0xffffff).alpha(0.7)).border_1().border_color(rgb(0xe5e7eb))
                    .child(div().flex_shrink_0().text_xs().text_color(rgb(0x00a152)).child("DETAILS"))
                    .child(div().flex_shrink_0().py_1().text_lg().overflow_hidden()
                        .whitespace_nowrap().text_ellipsis().child(detail_name.clone()))
                    .child(detail_row("Display name", detail_display.clone()))
                    .child(div().flex().flex_col().gap_1().flex_shrink_0()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child("Status"))
                        .child(div().w(px(96.0)).h(px(20.0)).flex().items_center().justify_center()
                            .rounded_full().bg(detail_pill_bg).text_xs()
                            .text_color(detail_pill_fg).child(detail_state.clone())))
                    .child(detail_row("Startup", detail_start.clone()))
                    .child(detail_row("PID", detail_pid.clone()))
                    .child(detail_row("Log on as", info_logon.clone()))
                    .child(div().flex().flex_col().gap_1().flex_shrink_0()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child("Set startup"))
                        .child(div().flex().gap_1()
                            .child(startup_button("set-auto", "Auto", "auto", "Automatic",
                                detail_start == "Automatic", rgb(0x00c853), rgb(0xdcfce7)))
                            .child(startup_button("set-manual", "Manual", "demand", "Manual",
                                detail_start == "Manual", rgb(0x2563eb), rgb(0xdbeafe)))
                            .child(startup_button("set-disabled", "Disabled", "disabled", "Disabled",
                                detail_start == "Disabled", rgb(0xdc2626), rgb(0xfee2e2)))))
                    .child(div().flex().gap_2().flex_shrink_0()
                        .child(Button::new("start").label("Start").success()
                            .disabled(!has_selected || is_running || is_paused)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_action("start", selected_ix, cx); cx.notify();
                            })))
                        .child(Button::new("stop").label("Stop").danger()
                            .disabled(!has_selected || (!is_running && !is_paused))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_action("stop", selected_ix, cx); cx.notify();
                            })))
                        .child(Button::new("restart").label("Restart").warning()
                            .disabled(!has_selected || !is_running)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_action("restart", selected_ix, cx); cx.notify();
                            }))))
                    .child(div().flex().gap_2().flex_shrink_0()
                        .child(Button::new("pause").label("Pause")
                            .disabled(!has_selected || !is_running)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_action("pause", selected_ix, cx); cx.notify();
                            })))
                        .child(Button::new("resume").label("Resume")
                            .disabled(!has_selected || !is_paused)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_action("resume", selected_ix, cx); cx.notify();
                            })))
                        .child(Button::new("properties").label("Properties")
                            .disabled(!has_selected)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.prop_tab = "General".to_string();
                                this.modal = Some("properties".to_string());
                                this.ignore_clicks();
                                cx.notify();
                            }))))
                    .when(self.admin_warning, |t| t.child(div().flex().flex_col().gap_2().flex_shrink_0()
                        .p_3().rounded_md().bg(rgb(0xfef3c7)).border_1().border_color(rgb(0xf59e0b))
                        .child(div().text_color(rgb(0xb45309)).child("⚠ Admin required"))
                        .child(div().flex().child(Button::new("run-admin").label("Run as Administrator")
                            .primary().flex_1()
                            .on_click(cx.listener(|this, _, _, cx| { this.restart_as_admin(cx); }))))))
                    .child(div().flex_shrink_0().p_2().rounded_md().border_1().text_sm()
                        .bg(if message_ok { rgb(0xdcfce7) } else if message_bad { rgb(0xfee2e2) } else { rgb(0xf3f4f6) })
                        .border_color(if message_ok { rgb(0x00c853) } else if message_bad { rgb(0xdc2626) } else { rgb(0xe5e7eb) })
                        .text_color(if message_ok { rgb(0x00a152) } else if message_bad { rgb(0xdc2626) } else { rgb(0x6b7280) })
                        .child(message.clone()))
                    .child(div().flex().flex_col().gap_1().flex_shrink_0()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child("Depends on"))
                        .when(dep_rows.is_empty(), |t| t.child(div().text_xs().text_color(rgb(0x9ca3af)).child("Nothing")))
                        .children(dep_rows.iter().map(|(n, st)| {
                            let (_, fg) = state_colors(st);
                            div().flex().items_center().gap_2()
                                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().flex_shrink_0()
                                    .bg(if st == "Running" { rgb(0x00c853) } else { rgb(0xef4444) }))
                                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap()
                                    .text_ellipsis().text_xs().child(n.clone()))
                                .child(div().text_xs().text_color(fg).child(st.clone()))
                        })))
                    .child(div().flex().flex_col().gap_1().flex_shrink_0()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child("Needed by"))
                        .when(dependent_rows.is_empty(), |t| t.child(div().text_xs().text_color(rgb(0x9ca3af)).child("Nothing")))
                        .children(dependent_rows.iter().take(8).map(|(n, st)| {
                            let (_, fg) = state_colors(st);
                            div().flex().items_center().gap_2()
                                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().flex_shrink_0()
                                    .bg(if st == "Running" { rgb(0x00c853) } else { rgb(0xef4444) }))
                                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap()
                                    .text_ellipsis().text_xs().child(n.clone()))
                                .child(div().text_xs().text_color(fg).child(st.clone()))
                        })))
                    .child(div().flex().flex_col().gap_1().flex_shrink_0()
                        .child(div().flex().items_center().justify_between()
                            .child(div().text_xs().text_color(rgb(0x6b7280)).child("Binary path"))
                            .child(div().id("copy-path").px_2().rounded_sm().cursor_pointer().text_xs()
                                .text_color(rgb(0x2563eb))
                                .hover(|s| s.bg(rgb(0xdbeafe)).text_color(rgb(0x2563eb)))
                                .active(|s| s.bg(rgb(0xbfdbfe)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(info_path_copy.clone()));
                                    this.set_message("✓ Path copied".to_string()); cx.notify();
                                })).child("Copy")))
                        .child(div().text_xs().child(info_path.clone())))
                    .child(div().flex().flex_col().gap_1().flex_shrink_0()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child("Description"))
                        .child(div().text_xs().child(info_desc.clone())))
                    .child(div().flex_shrink_0().text_xs().text_color(rgb(0x9ca3af))
                        .child(format!("Shown: {}", shown)))))
            .when_some(menu_open.clone(), |t, open| {
                let left = match open.as_str() {
                    "File" => px(48.0), "Action" => px(100.0),
                    "View" => px(170.0), _ => px(224.0),
                };
                let item = |id: &'static str, label: &'static str, fg: Rgba, hover_bg: Rgba| {
                    div().id(id).px_3().py_1().rounded_sm().cursor_pointer().text_sm()
                        .text_color(fg)
                        .hover(move |s| s.bg(hover_bg).text_color(fg))
                        .child(label)
                };
                t.child(div().occlude().absolute().left(left).top(px(52.0)).w(px(200.0)).p_1()
                    .flex().flex_col().rounded_md().bg(rgb(0xffffff))
                    .border_1().border_color(rgb(0xe5e7eb)).shadow_lg()
                    .when(open == "File", |t| t
                        .child(item("f-export", "Export list", rgb(0x1f2937), rgb(0xdcfce7))
                            .on_click(cx.listener(|this, _, _, cx| { this.export_list(); cx.notify(); })))
                        .child(item("f-exit", "Exit", rgb(0xdc2626), rgb(0xfee2e2))
                            .on_click(cx.listener(|_, _, _, cx| { cx.quit(); }))))
                    .when(open == "Action", |t| t
                        .child(item("a-start", "Start", rgb(0x00a152), rgb(0xdcfce7))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected.is_some() { this.run_action("start", selected_ix, cx); }
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("a-stop", "Stop", rgb(0xdc2626), rgb(0xfee2e2))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected.is_some() { this.run_action("stop", selected_ix, cx); }
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("a-pause", "Pause", rgb(0xb45309), rgb(0xfef3c7))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected.is_some() { this.run_action("pause", selected_ix, cx); }
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("a-resume", "Resume", rgb(0x00a152), rgb(0xdcfce7))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected.is_some() { this.run_action("resume", selected_ix, cx); }
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("a-refresh", "Refresh", rgb(0x2563eb), rgb(0xdbeafe))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh(); this.menu_open = None; this.ignore_clicks(); cx.notify();
                            }))))
                    .when(open == "View", |t| t
                        .child(item("v-all", "All", rgb(0x111827), rgb(0xe5e7eb))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter = Filter::All; this.apply_filter(true);
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("v-running", "Running", rgb(0x00a152), rgb(0xdcfce7))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter = Filter::Running; this.apply_filter(true);
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("v-stopped", "Stopped", rgb(0xdc2626), rgb(0xfee2e2))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter = Filter::Stopped; this.apply_filter(true);
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            })))
                        .child(item("v-disabled", "Disabled", rgb(0x991b1b), rgb(0xfee2e2))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter = Filter::Disabled; this.apply_filter(true);
                                this.menu_open = None; this.ignore_clicks(); cx.notify();
                            }))))
                    .when(open == "Help", |t| t
                        .child(item("h-help", "Help", rgb(0x1f2937), rgb(0xdcfce7))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu_open = None; this.open_help(); cx.notify();
                            })))
                        .child(item("h-about", "About RustServ", rgb(0x1f2937), rgb(0xdcfce7))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu_open = None; this.modal = Some("about".to_string());
                                this.ignore_clicks(); cx.notify();
                            })))))
            })
            .when_some(self.menu, |t, (ix, position)| {
                let name = self.services[ix].name.clone();
                let item = |id: &'static str, label: &'static str, fg: Rgba, hover_bg: Rgba| {
                    div().id(id).px_3().py_1().rounded_sm().cursor_pointer()
                        .text_color(fg)
                        .hover(move |s| s.bg(hover_bg).text_color(fg)).child(label)
                };
                t.child(div().occlude().absolute().left(position.x).top(position.y).w(px(190.0)).p_1()
                    .flex().flex_col().rounded_md().bg(rgb(0xffffff))
                    .border_1().border_color(rgb(0xe5e7eb)).shadow_lg()
                    .child(item("menu-start", "Start", rgb(0x00a152), rgb(0xdcfce7))
                        .on_click(cx.listener(move |this, _, _, cx| { this.run_action("start", ix, cx); cx.notify(); })))
                    .child(item("menu-stop", "Stop", rgb(0xdc2626), rgb(0xfee2e2))
                        .on_click(cx.listener(move |this, _, _, cx| { this.run_action("stop", ix, cx); cx.notify(); })))
                    .child(item("menu-restart", "Restart", rgb(0xb45309), rgb(0xfef3c7))
                        .on_click(cx.listener(move |this, _, _, cx| { this.run_action("restart", ix, cx); cx.notify(); })))
                    .child(item("menu-pause", "Pause", rgb(0xb45309), rgb(0xfef3c7))
                        .on_click(cx.listener(move |this, _, _, cx| { this.run_action("pause", ix, cx); cx.notify(); })))
                    .child(item("menu-resume", "Resume", rgb(0x00a152), rgb(0xdcfce7))
                        .on_click(cx.listener(move |this, _, _, cx| { this.run_action("resume", ix, cx); cx.notify(); })))
                    .child(item("menu-props", "Properties", rgb(0x2563eb), rgb(0xdbeafe))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None; this.prop_tab = "General".to_string();
                            this.modal = Some("properties".to_string());
                            this.ignore_clicks(); cx.notify();
                        })))
                    .child(item("menu-copy", "Copy name", rgb(0x2563eb), rgb(0xdbeafe))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                            this.set_message(format!("✓ Copied: {}", name));
                            this.menu = None; this.ignore_clicks(); cx.notify();
                        })))
                    .child(item("menu-help", "Help", rgb(0x111827), rgb(0xf3f4f6))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None; this.open_help(); cx.notify();
                        }))))
            })
            .when_some(modal.clone(), |t, kind| {
                let tab = |id: &'static str, label: &'static str, active: bool| {
                    div().id(id).px_3().py_1().rounded_md().cursor_pointer().text_sm().border_1()
                        .when(active, |t| t.bg(rgb(0x111827)).border_color(rgb(0x111827)).text_color(rgb(0xffffff)))
                        .when(!active, |t| t.bg(rgb(0xffffff)).border_color(rgb(0xd1d5db)).text_color(rgb(0x1f2937)))
                        .hover(|s| s.bg(rgb(0xdcfce7)).text_color(rgb(0x111827)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prop_tab = label.to_string(); this.ignore_clicks(); cx.notify();
                        })).child(label)
                };
                let topics: Vec<&'static str> = vec![
                    "Start and stop", "Startup types", "Dependencies",
                    "Recovery", "Administrator", "Shortcuts", "Colors",
                ];
                let help_text = match help_topic.as_str() {
                    "Startup types" => "Automatic: starts with Windows.\nManual: starts when a program needs it.\nDisabled: cannot start at all.\n\nChange it with the Auto, Manual and Disabled buttons in the panel.",
                    "Dependencies" => "Some services need other services first.\nDepends on shows what this service needs.\nNeeded by shows who needs this service.\n\nA red dot means that service is stopped.",
                    "Recovery" => "Recovery is what Windows does when a service fails.\nOpen Properties, then the Recovery tab.\nPick an action for the first, second and later failures, then Apply.\n\nRestart waits 1 minute before starting again.",
                    "Administrator" => "Start, stop and startup changes need Administrator.\nIf the badge at the top is yellow, click Run as Administrator.\n\nWithout it, Windows refuses every change.",
                    "Shortcuts" => "Ctrl + F   Search\nUp / Down   Move in the list\nPage Up / Page Down   Jump 20 services\nA - Z   Jump to a letter\nDouble click   Start or stop\nRight click   All actions\nEsc   Close menus and windows",
                    "Colors" => "Green   Running, Start, Resume\nRed   Stopped, Stop\nDark red   Disabled\nYellow   Pending, Paused, Restart\nBlue   Manual, Properties, Copy",
                    _ => "Select a service, then use Start, Stop or Restart in the panel.\nDouble click a row to start or stop it.\nRight click for all actions.\n\nSome services stop by themselves when there is no work to do. That is normal.",
                };
                let logon_button = |id: &'static str, label: &'static str,
                                    account: &'static str, active: bool| {
                    div().id(id).flex_1().py_1().flex().items_center().justify_center()
                        .rounded_md().border_1().text_xs()
                        .when(active, |t| t.bg(rgb(0x00c853)).border_color(rgb(0x00c853)).text_color(rgb(0xffffff)))
                        .when(!active, |t| t.bg(rgb(0xffffff)).border_color(rgb(0x00c853))
                            .text_color(rgb(0x00a152)).cursor_pointer()
                            .hover(|s| s.bg(rgb(0xdcfce7)).text_color(rgb(0x00a152)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_logon(account, label, selected_ix);
                                this.ignore_clicks(); cx.notify();
                            }))).child(label)
                };
                let rec_row = |row: usize, label: &'static str, current: String| {
                    let options: Vec<(&'static str, &'static str)> = vec![
                        ("none", "No Action"), ("restart", "Restart Service"),
                        ("run", "Run Program"), ("reboot", "Restart PC"),
                    ];
                    div().flex().flex_col().gap_1()
                        .child(div().text_xs().text_color(rgb(0x6b7280)).child(label))
                        .child(div().flex().gap_1().children(options.into_iter().enumerate().map(|(idx, (value, text))| {
                            let active = current == value;
                            div().id((label, idx)).flex_1().py_1().flex().items_center()
                                .justify_center().rounded_md().border_1().text_xs()
                                .when(active, |t| t.bg(rgb(0x111827)).border_color(rgb(0x111827))
                                    .text_color(rgb(0xffffff)))
                                .when(!active, |t| t.bg(rgb(0xffffff)).border_color(rgb(0xd1d5db))
                                    .text_color(rgb(0x1f2937)).cursor_pointer()
                                    .hover(|s| s.bg(rgb(0xdcfce7)).text_color(rgb(0x111827)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.rec_actions[row] = value.to_string();
                                        this.ignore_clicks(); cx.notify();
                                    }))).child(text)
                        })))
                };
                t.child(div().occlude().absolute().inset_0().flex().items_center().justify_center()
                    .bg(rgb(0x000000).alpha(0.35))
                    .child(div().occlude().id("modal-card").w(px(620.0)).max_h(px(620.0)).overflow_y_scroll().p_5()
                        .flex().flex_col().gap_3().rounded_lg().bg(rgb(0xffffff))
                        .border_1().border_color(rgb(0xe5e7eb)).shadow_lg()
                        .when(kind == "error", |t| t
                            .child(div().flex().items_center().gap_3()
                                .child(div().w(px(40.0)).h(px(40.0)).rounded_full().flex()
                                    .items_center().justify_center().bg(rgb(0xfef3c7))
                                    .text_xl().text_color(rgb(0xb45309)).child("⚠"))
                                .child(div().text_lg().child(error_title.clone())))
                            .child(div().p_3().rounded_md().bg(rgb(0xfffbeb))
                                .border_1().border_color(rgb(0xf59e0b)).child(error_msg.clone()))
                            .child(div().flex().justify_end().child(
                                Button::new("error-ok").label("OK").primary()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_modal(); cx.notify();
                                    })))))
                        .when(kind == "help", |t| t
                            .child(div().text_lg().child("Help"))
                            .child(div().flex().gap_3()
                                .child(div().flex().flex_col().gap_1().w(px(170.0)).flex_shrink_0()
                                    .children(topics.iter().map(|topic| {
                                        let topic = *topic;
                                        let active = help_topic == topic;
                                        div().id(topic).px_3().py_1().rounded_md().cursor_pointer().text_sm()
                                            .when(active, |t| t.bg(rgb(0xdcfce7)).text_color(rgb(0x00a152)))
                                            .when(!active, |t| t.text_color(rgb(0x1f2937)))
                                            .hover(|s| s.bg(rgb(0xf0fdf4)).text_color(rgb(0x00a152)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.help_topic = topic.to_string();
                                                this.ignore_clicks(); cx.notify();
                                            })).child(topic)
                                    })))
                                .child(div().flex_1().min_w_0().p_3().rounded_md()
                                    .bg(rgb(0xf9fafb)).border_1().border_color(rgb(0xe5e7eb))
                                    .child(div().text_color(rgb(0x00a152)).child(help_topic.clone()))
                                    .child(div().pt_2().child(help_text))))
                            .child(div().flex().justify_end().child(
                                Button::new("help-close").label("Close").primary()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_modal(); cx.notify();
                                    })))))
                        .when(kind == "about", |t| t
                            .child(div().flex().items_center().gap_3()
                                .child(div().w(px(48.0)).h(px(48.0)).rounded_lg().flex()
                                    .items_center().justify_center().bg(rgb(0x111827))
                                    .text_xl().text_color(rgb(0x00ff88)).child("●"))
                                .child(div().flex().flex_col()
                                    .child(div().text_lg().child("RustServ"))
                                    .child(div().text_xs().text_color(rgb(0x6b7280))
                                        .child("Version 1.1"))))
                            .child(div().child("A fast, modern replacement for Windows services.msc."))
                            .child(div().child("Search, start, stop and manage every Windows service in one clean window. Startup types, dependencies, recovery and log on, without the old dialogs."))
                            .child(div().text_xs().text_color(rgb(0x6b7280))
                                .child("Built with Rust and GPUI."))
                            .child(div().p_3().rounded_md().bg(rgb(0xf0fdf4))
                                .border_1().border_color(rgb(0x00c853))
                                .child(div().child("Made by FAST3R021"))
                                .child(div().id("about-github").cursor_pointer()
                                    .text_color(rgb(0x2563eb))
                                    .hover(|s| s.text_color(rgb(0x00a152)))
                                    .on_click(cx.listener(|_, _, _, _| {
                                        let _ = Command::new("cmd")
                                            .hidden()
                                            .args(["/C", "start", "https://github.com/FAST3R021"])
                                            .spawn();
                                    }))
                                    .child("github.com/FAST3R021")))
                            .child(div().flex().justify_end().child(
                                Button::new("about-close").label("Close").primary()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_modal(); cx.notify();
                                    })))))
                        .when(kind == "properties", |t| t
                            .child(div().text_lg().child(format!("{} Properties", detail_name)))
                            .child(div().flex().gap_2()
                                .child(tab("tab-general", "General", prop_tab == "General"))
                                .child(tab("tab-logon", "Log On", prop_tab == "Log On"))
                                .child(tab("tab-recovery", "Recovery", prop_tab == "Recovery"))
                                .child(tab("tab-deps", "Dependencies", prop_tab == "Dependencies")))
                            .when(prop_tab == "General", |t| t
                                .child(detail_row("Service name", detail_name.clone()))
                                .child(detail_row("Display name", detail_display.clone()))
                                .child(div().flex().flex_col().gap_1()
                                    .child(div().text_xs().text_color(rgb(0x6b7280)).child("Status"))
                                    .child(div().w(px(96.0)).h(px(20.0)).flex().items_center()
                                        .justify_center().rounded_full().bg(detail_pill_bg)
                                        .text_xs().text_color(detail_pill_fg)
                                        .child(detail_state.clone())))
                                .child(detail_row("Startup type", detail_start.clone()))
                                .child(detail_row("PID", detail_pid.clone()))
                                .child(div().flex().flex_col().gap_1()
                                    .child(div().text_xs().text_color(rgb(0x6b7280)).child("Binary path"))
                                    .child(div().text_xs().child(info_path.clone())))
                                .child(div().flex().flex_col().gap_1()
                                    .child(div().text_xs().text_color(rgb(0x6b7280)).child("Description"))
                                    .child(div().text_xs().child(info_desc.clone()))))
                            .when(prop_tab == "Log On", |t| t
                                .child(detail_row("Log on as", info_logon.clone()))
                                .child(div().text_xs().text_color(rgb(0x6b7280))
                                    .child("The account this service runs with. Pick one to change it. Needs Administrator."))
                                .child(div().flex().gap_1()
                                    .child(logon_button("logon-system", "Local System", "LocalSystem",
                                        info_logon == "LocalSystem"))
                                    .child(logon_button("logon-local", "Local Service", "NT AUTHORITY\\LocalService",
                                        info_logon.contains("LocalService")))
                                    .child(logon_button("logon-network", "Network Service", "NT AUTHORITY\\NetworkService",
                                        info_logon.contains("NetworkService"))))
                                .child(div().p_3().rounded_md().bg(rgb(0xfffbeb))
                                    .border_1().border_color(rgb(0xf59e0b)).text_xs()
                                    .child("Careful: the wrong account can stop the service from starting. The change applies next time it starts.")))
                            .when(prop_tab == "Recovery", |t| t
                                .child(div().child("What Windows does if this service fails."))
                                .child(rec_row(0, "First failure", rec_actions[0].clone()))
                                .child(rec_row(1, "Second failure", rec_actions[1].clone()))
                                .child(rec_row(2, "Subsequent failures", rec_actions[2].clone()))
                                .child(detail_row("Reset fail count after", rec_reset.clone()))
                                .when(!rec_command.is_empty(), |t| t
                                    .child(detail_row("Program", rec_command.clone())))
                                .child(div().text_xs().text_color(rgb(0x6b7280))
                                    .child("Restart waits 1 minute. Fail count resets after 1 day."))
                                .child(div().flex().child(
                                    Button::new("recovery-apply").label("Apply").success().flex_1()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.apply_recovery(selected_ix);
                                            this.ignore_clicks(); cx.notify();
                                        })))))
                            .when(prop_tab == "Dependencies", |t| t
                                .child(div().text_xs().text_color(rgb(0x6b7280)).child("This service depends on"))
                                .when(dep_rows.is_empty(), |t| t.child(div().child("Nothing")))
                                .children(dep_rows.iter().map(|(n, st)| {
                                    let (_, fg) = state_colors(st);
                                    div().flex().items_center().gap_2()
                                        .child(div().w(px(8.0)).h(px(8.0)).rounded_full()
                                            .bg(if st == "Running" { rgb(0x00c853) } else { rgb(0xef4444) }))
                                        .child(div().flex_1().child(n.clone()))
                                        .child(div().text_xs().text_color(fg).child(st.clone()))
                                }))
                                .child(div().text_xs().text_color(rgb(0x6b7280)).child("These services depend on it"))
                                .when(dependent_rows.is_empty(), |t| t.child(div().child("Nothing")))
                                .children(dependent_rows.iter().map(|(n, st)| {
                                    let (_, fg) = state_colors(st);
                                    div().flex().items_center().gap_2()
                                        .child(div().w(px(8.0)).h(px(8.0)).rounded_full()
                                            .bg(if st == "Running" { rgb(0x00c853) } else { rgb(0xef4444) }))
                                        .child(div().flex_1().child(n.clone()))
                                        .child(div().text_xs().text_color(fg).child(st.clone()))
                                })))
                            .child(div().flex().justify_end().child(
                                Button::new("props-close").label("Close").primary()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_modal(); cx.notify();
                                    })))))))
            })
    }
}

fn main() {
    let services = services::list_services();
    application().with_assets(assets::Assets).run(move |cx| {
        init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(60.0), px(30.0)),
                size: size(px(1280.0), px(800.0)),
            })),
            window_min_size: Some(size(px(1150.0), px(780.0))),
            window_background: WindowBackgroundAppearance::Blurred,
            titlebar: Some(TitlebarOptions {
                title: Some("RustServ 1.1".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        open_window(options, cx, move |window, cx| {
            cx.new(|cx| RustServ::new(services, window, cx))
        }).detach_and_log_err(cx);
    });
}