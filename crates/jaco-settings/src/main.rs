//! Jaco's settings window: one page, changes apply at once (written to config.toml, then the daemon
//! reloads). Plan: docs/plan-step-c.md.

mod daemon;
mod setup;
mod shortcut;
mod strings;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::component::button::*;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme, Disableable, Selectable, Sizable, Theme, ThemeMode, TitleBar, window_border, window_corner_radii,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use jaco_core::config::{self, Config, Setting};
use jaco_core::models::{self, Languages, ModelSpec};

use daemon::{DaemonState, Watcher};
use strings::Strings;

const ORANGE: u32 = 0xFF8A4C;
const BACKGROUND: u32 = 0x131211;
const SURFACE: u32 = 0x201E1C;
const TEXT: u32 = 0xECE7E2;
const MUTED: u32 = 0xBDB5AD;
const OUTLINE: u32 = 0x45403B;
const ERROR: u32 = 0xFFB4AB;

/// One option of a segmented choice: the selected one filled with the accent, the others outlined.
fn choice(id: &str, label: &str, selected: bool) -> Button {
    let b = Button::new(ElementId::Name(id.to_string().into())).label(label.to_string()).selected(selected);
    if selected { b.primary() } else { b.outline() }
}

/// An element id made of a prefix and a model id.
fn eid(prefix: &str, id: &str) -> ElementId {
    ElementId::Name(format!("{prefix}-{id}").into())
}

#[derive(Clone, PartialEq)]
enum GpuLibs {
    Idle,
    Running,
    Failed(String),
}

#[derive(Clone)]
enum Download {
    Running { done: u64, total: u64, cancel: Arc<AtomicBool> },
    Failed(String),
}

struct SettingsView {
    config_path: PathBuf,
    config: Config,
    models_dir: PathBuf,
    /// Everything needed to run on the GPU is here (card, CUDA build, NVIDIA's libraries).
    gpu_build: bool,
    /// NVIDIA's libraries being downloaded (scripts/fetch-gpu-libs.sh --nvidia-only).
    gpu_libs: Arc<Mutex<GpuLibs>>,
    /// The top bar extension is enabled in GNOME's settings.
    extension_enabled: bool,
    watcher: Watcher,
    downloads: Arc<Mutex<HashMap<&'static str, Download>>>,
    shortcut: Option<String>,
    capturing: bool,
    capture_hint: bool,
    focus: FocusHandle,
    notice: Option<(String, Instant)>,
    /// Set when a second launch asks this window to come forward.
    raise: &'static AtomicBool,
}

impl SettingsView {
    fn new(raise: &'static AtomicBool, cx: &mut Context<Self>) -> Self {
        let config_path = config::default_path();
        let config = Config::load_or_create(&config_path).unwrap_or_default();
        let gpu_build = jaco_core::gpu::gpu_ready();
        // Redraw a few times a second: the daemon's state and download progress change on their own.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            config_path,
            config,
            models_dir: jaco_core::default_models_dir(),
            gpu_build,
            gpu_libs: Arc::new(Mutex::new(GpuLibs::Idle)),
            extension_enabled: setup::extension_enabled(),
            watcher: Watcher::start(),
            downloads: Default::default(),
            shortcut: shortcut::current(),
            capturing: false,
            capture_hint: false,
            focus: cx.focus_handle(),
            notice: None,
            raise,
        }
    }

    fn t(&self) -> &'static Strings {
        strings::for_setting(&self.config.ui_language)
    }

    /// Writes one setting, reads the file back, and has the daemon start again with it.
    fn apply(&mut self, key: &str, value: Setting, reload: bool) {
        match config::set(&self.config_path, key, value) {
            Ok(()) => {
                if let Ok(c) = Config::load_or_create(&self.config_path) {
                    self.config = c;
                }
                if reload {
                    daemon::reload();
                    self.notice = Some((self.t().applied.to_string(), Instant::now()));
                }
            }
            Err(e) => self.notice = Some((format!("{e:#}"), Instant::now())),
        }
    }

    fn choose_model(&mut self, spec: &'static ModelSpec) {
        // A model that must be told the language: start with the window's language.
        if let Languages::Choose(_) = spec.languages
            && self.config.language == "auto"
        {
            let lang = if std::ptr::eq(self.t(), &strings::FR) { "fr" } else { "en" };
            let _ = config::set(&self.config_path, "language", Setting::Text(lang));
        }
        self.apply("model", Setting::Text(spec.id), true);
    }

    fn start_download(&mut self, spec: &'static ModelSpec) {
        let cancel = Arc::new(AtomicBool::new(false));
        let total = spec.source.as_ref().map(|s| s.size()).unwrap_or(0);
        let downloads = self.downloads.clone();
        downloads.lock().unwrap().insert(spec.id, Download::Running { done: 0, total, cancel: cancel.clone() });
        let dir = self.models_dir.clone();
        std::thread::spawn(move || {
            let progress_to = downloads.clone();
            let flag = cancel.clone();
            let result = jaco_core::download::fetch(spec, &dir, &cancel, &mut |done, total| {
                progress_to
                    .lock()
                    .unwrap()
                    .insert(spec.id, Download::Running { done, total, cancel: flag.clone() });
            });
            let mut d = downloads.lock().unwrap();
            match result {
                Ok(()) => {
                    d.remove(spec.id);
                }
                Err(_) if cancel.load(Ordering::Relaxed) => {
                    d.remove(spec.id);
                }
                Err(e) => {
                    d.insert(spec.id, Download::Failed(format!("{e:#}")));
                }
            }
        });
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.capturing {
            return;
        }
        let k = &ev.keystroke;
        if k.key == "escape" {
            self.capturing = false;
            cx.notify();
            return;
        }
        if ["shift", "control", "alt", "super", "platform", "function"].contains(&k.key.as_str()) {
            return; // a modifier alone: wait for the key
        }
        let m = &k.modifiers;
        if !(m.platform || m.control || m.alt) {
            self.capture_hint = true;
            cx.notify();
            return;
        }
        let mut accel = String::new();
        for (on, name) in [(m.platform, "<Super>"), (m.control, "<Primary>"), (m.alt, "<Alt>"), (m.shift, "<Shift>")] {
            if on {
                accel.push_str(name);
            }
        }
        let key = if k.key.len() > 1 && k.key.starts_with('f') && k.key[1..].chars().all(|c| c.is_ascii_digit()) {
            k.key.to_uppercase()
        } else {
            k.key.clone()
        };
        accel.push_str(&key);
        match shortcut::set(&accel) {
            Ok(()) => self.shortcut = Some(accel),
            Err(e) => self.notice = Some((format!("{e:#}"), Instant::now())),
        }
        self.capturing = false;
        self.capture_hint = false;
        cx.notify();
    }

    fn header(&self) -> impl IntoElement {
        let t = self.t();
        let (label, color) = match self.watcher.get() {
            DaemonState::NotRunning => (t.not_running.to_string(), MUTED),
            DaemonState::Running { state, message } => match state.as_str() {
                "loading" => (t.loading.to_string(), MUTED),
                "nomodel" => (t.no_model.to_string(), MUTED),
                "recording" => (t.listening.to_string(), ORANGE),
                "transcribing" => (t.transcribing.to_string(), ORANGE),
                "error" => (format!("{}: {message}", t.error), ERROR),
                _ => (t.ready.to_string(), TEXT),
            },
        };
        TitleBar::new().child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_1()
                .pr_4()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Jaco"))
                .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_color(rgb(color))
                    .child(div().size_2().rounded_full().bg(rgb(color)))
                    .child(label),
            ),
        )
    }

    fn model_row(&self, spec: &'static ModelSpec, cx: &mut Context<Self>) -> AnyElement {
        let t = self.t();
        let selected = self.config.model == spec.id;
        let on_disk = jaco_core::download::on_disk(spec, &self.models_dir);
        let m = spec.measured.expect("only measured models are listed");
        let download = self.downloads.lock().unwrap().get(spec.id).cloned();
        let right: AnyElement = match download {
            Some(Download::Running { done, total, cancel }) => div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().text_sm().text_color(rgb(MUTED)).child(format!("{} {} %", t.downloading, done * 100 / total.max(1))))
                .child(div().w_24().child(Progress::new(eid("p", spec.id)).value(done as f32 * 100.0 / total.max(1) as f32)))
                .child(
                    Button::new(eid("cancel", spec.id))
                        .label(t.cancel)
                        .ghost()
                        .small()
                        .on_click(move |_, _, _| cancel.store(true, Ordering::Relaxed)),
                )
                .into_any_element(),
            Some(Download::Failed(e)) => div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().text_color(rgb(ERROR)).text_sm().child(t.download_failed.to_string()).id(eid("f", spec.id)).tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(e.clone()).build(w, cx)))
                .child(
                    Button::new(eid("retry", spec.id))
                        .label(t.download)
                        .outline()
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.start_download(spec);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            None if on_disk => div().text_sm().text_color(rgb(MUTED)).child(t.on_disk).into_any_element(),
            None => {
                let gb = spec.source.as_ref().map(|s| s.size() as f64 / 1e9).unwrap_or(0.0);
                Button::new(eid("get", spec.id))
                    .label(format!("{} {gb:.1} GB", t.download))
                    .outline()
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_download(spec);
                        cx.notify();
                    }))
                    .into_any_element()
            }
        };
        let row = div()
            .id(eid("model", spec.id))
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(if selected { ORANGE } else { OUTLINE }))
            .when(on_disk && !selected, |d| {
                d.cursor_pointer().hover(|s| s.bg(rgb(SURFACE))).on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_model(spec);
                    cx.notify();
                }))
            })
            .child(
                div()
                    .size_3()
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(if selected { ORANGE } else { MUTED }))
                    .when(selected, |d| d.bg(rgb(ORANGE))),
            )
            .child(div().flex_1().child(spec.name))
            .child(div().w_12().text_sm().text_color(rgb(MUTED)).child(if m.gpu { "GPU" } else { "CPU" }))
            .child(div().w_24().text_sm().child(format!("{:.1} {}", m.wer_percent, t.errors_suffix)))
            .child(div().w_24().text_sm().child(format!("{:.1} {}", m.seconds_per_10s, t.per_10s_suffix)))
            .child(div().w_64().flex().justify_end().child(right));
        row.opacity(if on_disk || selected { 1.0 } else { 0.85 }).into_any_element()
    }

    fn setting_row(&self, title: &str, about: Option<&str>, control: impl IntoElement) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .py_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(title.to_string())
                    .when_some(about, |d, a| d.child(div().text_sm().text_color(rgb(MUTED)).child(a.to_string()))),
            )
            .child(control)
    }

    /// The model this machine should start with: full precision on an NVIDIA card, else the compact
    /// one on the CPU (the phone's).
    fn suggested_model() -> &'static ModelSpec {
        let gpu = jaco_core::gpu::nvidia_card() && jaco_core::gpu::cuda_build();
        models::find(if gpu { "parakeet-v3-fp32" } else { "parakeet-v3" }).expect("in the catalog")
    }

    fn start_gpu_libs(&mut self) {
        *self.gpu_libs.lock().unwrap() = GpuLibs::Running;
        let state = self.gpu_libs.clone();
        std::thread::spawn(move || {
            let result = setup::fetch_nvidia_libs();
            *state.lock().unwrap() = match result {
                Ok(()) => {
                    daemon::reload();
                    GpuLibs::Idle
                }
                Err(e) => GpuLibs::Failed(format!("{e:#}")),
            };
        });
    }

    /// What is left to set up; nothing (None) once everything is in place.
    fn setup_section(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.t();
        let mut rows: Vec<AnyElement> = Vec::new();

        // The daemon.
        if self.watcher.get() == DaemonState::NotRunning && setup::service_installed() {
            rows.push(
                self.setting_row(t.setup_daemon, Some(t.setup_daemon_about), Button::new("start").label(t.start).primary().small().on_click(|_, _, _| setup::start_service()))
                    .into_any_element(),
            );
        }

        // The model.
        let current = models::find(&self.config.model).ok();
        let current_ready = current.is_some_and(|m| jaco_core::download::on_disk(m, &self.models_dir));
        if !current_ready {
            let spec = Self::suggested_model();
            let downloading = self.downloads.lock().unwrap().contains_key(spec.id);
            let gb = spec.source.as_ref().map(|s| s.size() as f64 / 1e9).unwrap_or(0.0);
            let control: AnyElement = if jaco_core::download::on_disk(spec, &self.models_dir) {
                Button::new("use-model").label(t.use_it).primary().small().on_click(cx.listener(move |this, _, _, cx| {
                    if !spec.measured.is_some_and(|m| m.gpu) {
                        let _ = config::set(&this.config_path, "provider", Setting::Text("cpu"));
                    }
                    this.choose_model(spec);
                    cx.notify();
                })).into_any_element()
            } else if downloading {
                div().text_sm().text_color(rgb(MUTED)).child(t.downloading).into_any_element()
            } else {
                Button::new("get-model").label(format!("{} {gb:.1} GB", t.download)).primary().small().on_click(cx.listener(move |this, _, _, cx| {
                    this.start_download(spec);
                    cx.notify();
                })).into_any_element()
            };
            rows.push(self.setting_row(&format!("{}: {}", t.model, spec.name), Some(t.setup_model_about), control).into_any_element());
        }

        // NVIDIA's libraries, on a machine with an NVIDIA card and a build that can use them.
        if jaco_core::gpu::nvidia_card() && jaco_core::gpu::cuda_build() && jaco_core::gpu::nvidia_libs_dir().is_none() {
            let state = self.gpu_libs.lock().unwrap().clone();
            let control: AnyElement = match state {
                GpuLibs::Running => div()
                    .flex().flex_row().items_center().gap_2()
                    .child(div().text_sm().text_color(rgb(MUTED)).child(format!("{} {} %", t.downloading, setup::nvidia_progress_percent())))
                    .child(div().w_24().child(Progress::new("gpu-libs").value(setup::nvidia_progress_percent() as f32)))
                    .into_any_element(),
                GpuLibs::Failed(e) => div()
                    .flex().flex_row().items_center().gap_2()
                    .child(div().text_sm().text_color(rgb(ERROR)).child(t.download_failed).id("gpu-failed").tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(e.clone()).build(w, cx)))
                    .child(Button::new("gpu-retry").label(t.download).outline().small().on_click(cx.listener(|this, _, _, cx| { this.start_gpu_libs(); cx.notify(); })))
                    .into_any_element(),
                GpuLibs::Idle => Button::new("gpu-get")
                    .label(format!("{} {:.1} GB", t.download, setup::NVIDIA_BYTES as f64 / 1e9))
                    .primary().small()
                    .on_click(cx.listener(|this, _, _, cx| { this.start_gpu_libs(); cx.notify(); }))
                    .into_any_element(),
            };
            rows.push(self.setting_row(t.setup_gpu, Some(t.setup_gpu_about), control).into_any_element());
        } else if self.gpu_libs.lock().unwrap().clone() == GpuLibs::Idle && !self.gpu_build && jaco_core::gpu::gpu_ready() {
            self.gpu_build = true; // the libraries just arrived
        }

        // The shortcut.
        if self.shortcut.is_none() {
            rows.push(
                self.setting_row(t.shortcut, Some(t.setup_shortcut_about), Button::new("set-shortcut").label(format!("{} Super+Alt+Space", t.set)).primary().small().on_click(cx.listener(|this, _, _, cx| {
                    match shortcut::set("<Super><Alt>space") {
                        Ok(()) => this.shortcut = Some("<Super><Alt>space".into()),
                        Err(e) => this.notice = Some((format!("{e:#}"), Instant::now())),
                    }
                    cx.notify();
                })))
                .into_any_element(),
            );
        }

        // The top bar button.
        if !self.extension_enabled {
            rows.push(
                self.setting_row(t.setup_button, Some(t.setup_button_about), Button::new("enable-ext").label(t.enable).primary().small().on_click(cx.listener(|this, _, _, cx| {
                    match setup::enable_extension() {
                        Ok(()) => {
                            this.extension_enabled = true;
                            this.notice = Some((this.t().after_login.to_string(), Instant::now()));
                        }
                        Err(e) => this.notice = Some((format!("{e:#}"), Instant::now())),
                    }
                    cx.notify();
                })))
                .into_any_element(),
            );
        }

        if rows.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .mb_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(rgb(ORANGE))
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(rgb(ORANGE)).child(t.setup.to_uppercase()))
                .children(rows)
                .into_any_element(),
        )
    }

    fn section(title: &str) -> impl IntoElement {
        div().pt_4().pb_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTED)).child(title.to_uppercase())
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t();
        if self.raise.swap(false, Ordering::Relaxed) {
            window.activate_window();
        }
        if self.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(4)) {
            self.notice = None;
        }
        let spec = models::find(&self.config.model).ok();
        let rows: Vec<AnyElement> =
            models::CATALOG.iter().filter(|m| m.measured.is_some()).map(|m| self.model_row(m, cx)).collect();

        // Runs on.
        let cuda = self.config.provider == "cuda";
        let runs_on = ButtonGroup::new("provider")
            .small()
            .child(choice("cuda", "GPU", cuda).disabled(!self.gpu_build))
            .child(choice("cpu", "CPU", !cuda))
            .on_click(cx.listener(|this, sel: &Vec<usize>, _, cx| {
                let p = if sel.first() == Some(&0) { "cuda" } else { "cpu" };
                if this.config.provider != p {
                    this.apply("provider", Setting::Text(p), true);
                }
                cx.notify();
            }));

        // Language: what the chosen model accepts.
        let choices: Vec<(&str, &str)> = match spec.map(|s| s.languages) {
            Some(Languages::Auto) | None => vec![("auto", t.detect)],
            Some(Languages::ChooseOrAuto) => vec![("auto", t.detect), ("fr", t.french), ("en", t.english)],
            Some(Languages::Choose(_)) => vec![("fr", t.french), ("en", t.english)],
        };
        let codes: Vec<&'static str> = choices.iter().map(|(c, _)| *c).map(|c| match c {
            "fr" => "fr",
            "en" => "en",
            _ => "auto",
        }).collect();
        let current_lang = self.config.language.clone();
        let mut language = ButtonGroup::new("language").small();
        for (code, label) in &choices {
            language = language.child(choice(code, label, current_lang == *code));
        }
        let language = language.on_click(cx.listener(move |this, sel: &Vec<usize>, _, cx| {
            if let Some(code) = sel.first().and_then(|i| codes.get(*i))
                && this.config.language != *code
            {
                this.apply("language", Setting::Text(code), true);
            }
            cx.notify();
        }));

        // Window language.
        let ui = self.config.ui_language.clone();
        let window_language = ButtonGroup::new("ui-language")
            .small()
            .child(choice("ui-auto", t.system, ui == "auto"))
            .child(choice("ui-en", "English", ui == "en"))
            .child(choice("ui-fr", "Français", ui == "fr"))
            .on_click(cx.listener(|this, sel: &Vec<usize>, _, cx| {
                let v = ["auto", "en", "fr"][sel.first().copied().unwrap_or(0).min(2)];
                this.apply("ui_language", Setting::Text(v), false);
                cx.notify();
            }));

        let switch = |id: &'static str, on: bool, key: &'static str, cx: &mut Context<Self>| {
            Switch::new(id).checked(on).color(rgb(ORANGE)).on_click(cx.listener(move |this, v: &bool, _, cx| {
                this.apply(key, Setting::Flag(*v), true);
                cx.notify();
            }))
        };
        let live = switch("live", self.config.live_text, "live_text", cx);
        let sounds = switch("sounds", self.config.sounds, "sounds", cx);
        let keep = switch("keep", self.config.save_audio, "save_audio", cx);

        let shortcut_control = if self.capturing {
            div()
                .text_sm()
                .text_color(rgb(ORANGE))
                .child(if self.capture_hint { t.needs_modifier } else { t.press_keys })
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(self.shortcut.as_deref().map(shortcut::pretty).unwrap_or_else(|| t.no_shortcut.to_string()))
                .child(Button::new("change").label(t.change).outline().small().on_click(cx.listener(|this, _, window, cx| {
                    this.capturing = true;
                    this.capture_hint = false;
                    window.focus(&this.focus, cx);
                    cx.notify();
                })))
                .into_any_element()
        };

        let setup = self.setup_section(cx);
        let page = div()
            .id("page")
            .flex_1()
            .p_6()
            .pt_2()
            .flex()
            .flex_col()
            .gap_1()
            .when_some(setup, |d, s| d.child(s))
            .child(Self::section(t.model))
            .child(div().flex().flex_col().gap_2().children(rows))
            .child(div().text_xs().text_color(rgb(MUTED)).pt_1().child(t.measured_note))
            .child(self.setting_row(
                t.runs_on,
                (!self.gpu_build).then_some(t.no_gpu),
                runs_on,
            ))
            .child(self.setting_row(
                t.language,
                matches!(spec.map(|s| s.languages), Some(Languages::Choose(_))).then_some(t.must_be_told),
                language,
            ))
            .child(Self::section(t.dictation))
            .child(self.setting_row(t.live_text, Some(t.live_text_about), live))
            .child(self.setting_row(t.sounds, Some(t.sounds_about), sounds))
            .child(self.setting_row(t.shortcut, None, shortcut_control))
            .child(self.setting_row(t.keep_recordings, Some(t.keep_recordings_about), keep))
            .child(div().pt_4().child(self.setting_row(t.window_language, None, window_language)))
            .when_some(self.notice.as_ref(), |d, (n, _)| d.child(div().pt_2().text_sm().text_color(rgb(ORANGE)).child(n.clone())))
            // A visible scrollbar: the page may not fit, and nothing else would say so.
            .overflow_y_scrollbar();
        // GNOME draws no frame for Wayland apps: the window draws its own border (resizing by its
        // edges) and title bar (moving, double click to maximise, the window buttons).
        let radii = window_corner_radii(window, cx);
        // No shadow zone: this GPUI build cannot make it see-through on Wayland, so it showed as a
        // black frame; resizing grabs the window's own edge instead.
        window_border().shadow_size(px(0.0)).child(
            div()
                .id("root")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::on_key))
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(BACKGROUND))
                .text_color(rgb(TEXT))
                .font_family("Inter")
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .rounded_bl(radii.bottom_left)
                .rounded_br(radii.bottom_right)
                .child(self.header())
                .child(page),
        )
    }
}

fn main() {
    let Some(raise) = daemon::single_instance() else {
        return; // the window is already open: it was asked to come forward
    };
    // The component icons (the window buttons among them) come from gpui-kit's asset set.
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let fonts: Vec<Cow<'static, [u8]>> = vec![
            Cow::Borrowed(include_bytes!("../../../assets/fonts/inter_regular.ttf")),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/inter_medium.ttf")),
            Cow::Borrowed(include_bytes!("../../../assets/fonts/inter_semibold.ttf")),
        ];
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("[jaco-settings] cannot load Inter: {e}");
        }
        // Jaco's look: dark only, orange accent (the phone app's theme).
        Theme::change(ThemeMode::Dark, None, cx);
        {
            let theme = Theme::global_mut(cx);
            theme.font_family = "Inter".into();
            theme.primary = rgb(ORANGE).into();
            theme.primary_foreground = rgb(0x2A1300).into();
            theme.background = rgb(BACKGROUND).into();
            theme.foreground = rgb(TEXT).into();
            theme.muted_foreground = rgb(MUTED).into();
            theme.border = rgb(OUTLINE).into();
            theme.scrollbar_mode = gpui_kit::component::scroll::ScrollbarMode::Always;
            // Selected choices and primary buttons: Jaco's orange, dark text (as on the phone).
            theme.tokens.button_primary = Hsla::from(rgb(ORANGE)).into();
            theme.tokens.button_primary_active = Hsla::from(rgb(ORANGE)).into();
            theme.tokens.button_primary_hover = Hsla::from(rgb(0xFF9D68)).into();
            theme.tokens.button_primary_foreground = Hsla::from(rgb(0x2A1300)).into();
        }
        // Tall enough for the whole page when the screen allows (at most 85 % of its height).
        let screen = cx.primary_display().map(|d| d.bounds().size.height).unwrap_or(px(800.0));
        let height = px(940.0).min(screen * 0.85);
        let bounds = Bounds::centered(None, size(px(820.0), height), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_decorations: Some(WindowDecorations::Client),
            window_min_size: Some(size(px(640.0), px(480.0))),
            app_id: Some("dev.pbou.Jaco.Settings".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|cx| SettingsView::new(raise, cx))).expect("failed to open the window");
        let _ = cx.theme();
    });
}
