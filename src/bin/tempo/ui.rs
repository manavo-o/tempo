use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt, AnyElement, App, AppContext, Application, Bounds, Context, Div,
    FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, canvas, div, font, point, px,
    rgb, size, uniform_list,
};
use tempo_review::presentation::Presentation;
use tempo_review::study::{Rating, StudyView};

use crate::mcp_server::{McpServer, resolve_mcp_port, run_stdio_mcp};
use crate::web::Surface;
use crate::worker::{Request, Worker};

#[path = "screens.rs"]
mod screens;
use crate::input::TextInput;
use crate::macos_bridge::{MacScreen, attach_window_with_waker, haptic_alignment, sync_window};
use crate::motion;
use crate::theme::{Palette, Theme};
use screens::{Desktop, Screen};

struct WakeSignal(Mutex<(bool, Option<Waker>)>);

impl WakeSignal {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new((false, None))))
    }

    fn notify(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.0 = true;
            if let Some(waker) = guard.1.take() {
                waker.wake();
            }
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let mut guard = self.0.lock().expect("wake signal lock");
            if std::mem::take(&mut guard.0) {
                Poll::Ready(())
            } else {
                guard.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
    }
}

pub(crate) fn support_directory() -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("TEMPO_DATA_DIR").filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(directory));
    }
    let home = std::env::var_os("HOME").context("Cannot locate your home folder")?;
    Ok(PathBuf::from(home).join("Library/Application Support/Tempo"))
}

pub fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next();
    let initial = match arg.as_deref().and_then(|arg| arg.to_str()) {
        Some("--mcp") => {
            let folder = support_directory()?;
            let prefs = screens::load_prefs(&folder);
            let mut port_override: Option<u16> = None;
            let mut collection_path: Option<PathBuf> = None;
            while let Some(next) = args.next() {
                if next.to_str() == Some("--port") {
                    let raw = args
                        .next()
                        .context("Usage: tempo --mcp [--port PORT] [COLLECTION.anki2]")?;
                    let parsed = raw
                        .to_str()
                        .and_then(|s| s.parse::<u16>().ok())
                        .filter(|&p| p > 0)
                        .context("Invalid --port value.")?;
                    port_override = Some(parsed);
                } else if collection_path.is_none() {
                    collection_path = Some(PathBuf::from(next));
                } else {
                    anyhow::bail!("Unexpected command-line argument.");
                }
            }
            let port = port_override.unwrap_or_else(|| resolve_mcp_port(Some(prefs.mcp_port)));
            let path = collection_path.unwrap_or_else(|| folder.join("collection.anki2"));
            return run_stdio_mcp(port, path);
        }
        Some("--prepare-demo") => {
            let path = args
                .next()
                .map(PathBuf::from)
                .context("Usage: tempo --prepare-demo PATH.anki2")?;
            ensure!(args.next().is_none(), "Unexpected command-line argument.");
            tempo_review::study::StudySession::open(&path, true, true)?;
            return Ok(());
        }
        Some("--demo") => {
            let path = args
                .next()
                .map(PathBuf::from)
                .context("Usage: tempo --demo PATH.anki2")?;
            Request::Open(path, true, true)
        }
        Some("--empty") => {
            let path = args
                .next()
                .map(PathBuf::from)
                .context("Usage: tempo --empty PATH.anki2")?;
            Request::Open(path, true, false)
        }
        Some("--help" | "-h") => {
            println!(
                "tempo [COLLECTION.anki2 | --demo PATH.anki2 | --empty PATH.anki2 | --prepare-demo PATH.anki2 | --mcp [--port PORT] [COLLECTION.anki2]]"
            );
            return Ok(());
        }
        _ if arg.is_some() => Request::Open(PathBuf::from(arg.unwrap()), false, false),
        _ => Request::Open(support_directory()?.join("collection.anki2"), true, false),
    };
    ensure!(args.next().is_none(), "Unexpected command-line argument.");

    let worker = Worker::start()?;
    let folder = support_directory()?;
    let (theme, palette) = Theme::load(&folder);
    Application::new().run(move |cx: &mut App| {
        cx.set_global(palette);
        crate::input::bind(cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1160.), px(780.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(16.), px(20.))),
                }),
                window_background: WindowBackgroundAppearance::Transparent,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(780.), px(610.))),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window);
                    let (tx, mut rx) = futures_channel::mpsc::unbounded::<MacScreen>();
                    let mac_wake = WakeSignal::new();
                    let mac_wake_tx = mac_wake.clone();
                    attach_window_with_waker(window, palette.dark, MacScreen::Decks, tx, move || {
                        mac_wake_tx.notify();
                    });
                    cx.spawn_in(window, async move |app, cx| {
                        loop {
                            mac_wake.wait().await;
                            let mut next_screen = None;
                            let mut closed = false;
                            loop {
                                match rx.try_recv() {
                                    Ok(mac_screen) => next_screen = Some(mac_screen),
                                    Err(futures_channel::mpsc::TryRecvError::Empty) => break,
                                    Err(futures_channel::mpsc::TryRecvError::Closed) => {
                                        closed = true;
                                        break;
                                    }
                                }
                            }
                            if let Some(mac_screen) = next_screen {
                                let keep_going = app
                                    .update_in(cx, |this: &mut Tempo, window, cx| {
                                        let prev = this.desktop.screen;
                                        match mac_screen {
                                            MacScreen::Decks => {
                                                this.go(Screen::Decks, window, cx)
                                            }
                                            MacScreen::Add => this.open_add(window, cx),
                                            MacScreen::Browse => {
                                                this.go(Screen::Browse, window, cx)
                                            }
                                            MacScreen::Stats => {
                                                this.go(Screen::Stats, window, cx)
                                            }
                                            MacScreen::Sync => this.go(Screen::Sync, window, cx),
                                            MacScreen::Preferences => {
                                                this.go(Screen::Preferences, window, cx)
                                            }
                                        }
                                        if this.desktop.screen != prev {
                                            haptic_alignment();
                                        } else {
                                            this.force_mac_sync = true;
                                        }
                                        cx.notify();
                                    })
                                    .is_ok();
                                if !keep_going {
                                    break;
                                }
                            }
                            if closed {
                                break;
                            }
                        }
                    })
                    .detach();
                    let web_wake = WakeSignal::new();
                    let web = Rc::new(RefCell::new(Surface::default()));
                    {
                        let wake = web_wake.clone();
                        web.borrow_mut().set_ipc_waker(move || wake.notify());
                    }
                    let mcp_wake = WakeSignal::new();
                    {
                        let wake = mcp_wake.clone();
                        worker.set_mcp_notifier(move || wake.notify());
                    }
                    cx.spawn_in(window, async move |app, cx| {
                        loop {
                            mcp_wake.wait().await;
                            let keep_going = app
                                .update_in(cx, |this: &mut Tempo, window, cx| {
                                    this.refresh_after_mcp(window, cx);
                                })
                                .is_ok();
                            if !keep_going {
                                break;
                            }
                        }
                    })
                    .detach();
                    let desktop = Desktop::new(theme, folder, cx);
                    let mcp_server = if desktop.mcp_enabled {
                        Some(McpServer::start(desktop.mcp_port, worker.handle()))
                    } else {
                        None
                    };
                    let mut app = Tempo {
                        worker,
                        desktop,
                        mcp_server,
                        pending_mcp_refresh: false,
                        focus,
                        view: None,
                        error: None,
                        busy: false,
                        choosing_file: false,
                        answer: false,
                        comparison: None,
                        shown: Instant::now(),
                        web,
                        web_idle: None,
                        web_ipc: None,
                        web_wake,
                        last_mac_dark: palette.dark,
                        last_mac_screen: MacScreen::Decks,
                        force_mac_sync: false,
                        dismissed_message: None,
                        toast_timer: None,
                        last_toast_key: None,
                    };
                    app.desktop.sync_input_themes(palette.selection_bg(), cx);
                    app.submit(initial, window, cx);
                    app
                })
            },
        );
        if let Err(error) = opened {
            eprintln!("Could not open Tempo: {error}");
            cx.quit();
        }
        cx.activate(true);
    });
    Ok(())
}

struct Tempo {
    worker: Worker,
    desktop: Desktop,
    mcp_server: Option<McpServer>,
    pending_mcp_refresh: bool,
    focus: FocusHandle,
    view: Option<StudyView>,
    busy: bool,
    choosing_file: bool,
    answer: bool,
    comparison: Option<String>,
    error: Option<String>,
    shown: Instant,
    web: Rc<RefCell<Surface>>,
    web_idle: Option<gpui::Task<()>>,
    web_ipc: Option<gpui::Task<()>>,
    web_wake: Arc<WakeSignal>,
    last_mac_dark: bool,
    last_mac_screen: MacScreen,
    force_mac_sync: bool,
    dismissed_message: Option<String>,
    toast_timer: Option<gpui::Task<()>>,
    last_toast_key: Option<String>,
}

impl Tempo {
    fn refresh_after_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            self.pending_mcp_refresh = true;
            return;
        }
        self.submit(Request::Refresh, window, cx);
    }

    fn submit(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let switched_collection = matches!(request, Request::Open(..) | Request::Restore(_));
        let added = matches!(request, Request::AddNote(..));
        let is_sync = matches!(request, Request::Sync(..));
        let is_full_sync = matches!(
            request,
            Request::FullUpload(_) | Request::FullDownload(_)
        );
        let table_changed = matches!(
            request,
            Request::Open(..)
                | Request::Restore(_)
                | Request::Select(_)
                | Request::Undo
                | Request::Redo
                | Request::Refresh
                | Request::Sync(..)
                | Request::FullUpload(_)
                | Request::FullDownload(_)
                | Request::CreateDeck(_)
                | Request::RenameDeck(..)
                | Request::DeleteDeck(_)
                | Request::CreateFilteredDeck(_)
                | Request::UpdateFilteredDeck(..)
                | Request::RebuildFilteredDeck(_)
                | Request::EmptyFilteredDeck(_)
                | Request::Import(_)
                | Request::EditNote(..)
                | Request::AddNote(..)
                | Request::BuryCards(_)
                | Request::BuryNotes(_)
                | Request::SuspendCards(_)
                | Request::SuspendNotes(_)
                | Request::UnsuspendCards(_)
                | Request::SetUserFlag(..)
                | Request::ToggleMark(_)
                | Request::RemoveNotes(_)
                | Request::SetDeck(..)
                | Request::ForgetCards(..)
                | Request::SetDueDate(..)
                | Request::CustomStudy(..)
                | Request::AddTags(..)
                | Request::RemoveTags(..)
                | Request::RepositionCards(..)
                | Request::FindAndReplace(..)
                | Request::ChangeNotetypeBulk(..)
        );
        self.busy = true;
        self.error = None;
        self.dismissed_message = None;
        if is_full_sync {
            self.desktop.full_sync_prompt = false;
        }
        let response = self.worker.submit(request);
        cx.spawn_in(window, async move |app, cx| {
            let response = response
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("The collection worker stopped.")));
            let _ = app.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.desktop.pending_deck = None;
                match response {
                    Ok(view) => {
                        if switched_collection {
                            this.web.borrow_mut().hide();
                            this.web.borrow_mut().release_if_hidden();
                            this.desktop.reset_collection();
                        }
                        if is_sync || is_full_sync {
                            this.desktop.full_sync_prompt = false;
                            this.desktop.sync_signed_in = true;
                        }
                        this.view = Some(view);
                        this.answer = false;
                        this.comparison = None;
                        this.shown = Instant::now();
                        if added {
                            this.desktop.clear_fields(cx);
                        }
                        if table_changed && this.desktop.screen == Screen::Decks {
                            this.load_today(window, cx);
                        }
                        if table_changed && this.desktop.screen == Screen::Browse {
                            this.load_note_types(window, cx);
                            this.load_all_tags(window, cx);
                            this.search(window, cx);
                        }
                        if table_changed && this.desktop.screen == Screen::Stats {
                            this.load_stats(window, cx);
                        }
                        this.update_surface(window, cx);
                        this.autoplay_current();
                    }
                    Err(error) => {
                        let msg = format!("{error:#}");
                        if is_sync && msg.to_ascii_lowercase().contains("full sync") {
                            this.desktop.full_sync_prompt = true;
                        }
                        this.error = Some(msg);
                    }
                }
                if added && this.error.is_none() {
                    this.desktop.focus_first(window, cx);
                } else {
                    this.focus.focus(window);
                }
                if std::mem::take(&mut this.pending_mcp_refresh) {
                    this.submit(Request::Refresh, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn update_surface(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.desktop.has_active_modal() {
            self.web.borrow_mut().hide();
            return;
        }
        let palette = *cx.global::<Palette>();
        self.web.borrow_mut().set_surface_rgb(palette.surface_rgb());
        if self.desktop.screen == Screen::Review
            && let Some(view) = &self.view
            && let Some(Presentation::Web(card)) = view.card.as_ref().map(|card| &card.presentation)
        {
            self.web_idle = None;
            let payload = card.payload_with_appearance(
                self.answer,
                self.comparison.as_deref(),
                palette.dark,
            );
            let body_class = format!(
                "card card{}{}",
                payload.template_number,
                if payload.dark {
                    " nightMode night_mode"
                } else {
                    ""
                }
            );
            let html_class = if payload.dark {
                "nightMode night_mode".to_owned()
            } else {
                String::new()
            };
            self.web.borrow_mut().show_payload(
                crate::web::CardPayload {
                    html_class,
                    body_class,
                    side: payload.side.to_owned(),
                    css: payload.css,
                    html: payload.html,
                    dark: payload.dark,
                    has_math: payload.needs_mathjax,
                },
                view.media.clone(),
            );
            if self.web_ipc.is_none() {
                let wake = self.web_wake.clone();
                self.web_ipc = Some(cx.spawn_in(window, async move |entity, cx| {
                    loop {
                        wake.wait().await;
                        let keep_going = entity
                            .update_in(cx, |this, window, cx| {
                                if this.desktop.screen != Screen::Review {
                                    this.web_ipc = None;
                                    return false;
                                }
                                let msgs = this.web.borrow_mut().take_ipc_messages();
                                for msg in msgs {
                                    this.handle_web_ipc(&msg, window, cx);
                                }
                                true
                            })
                            .unwrap_or(false);
                        if !keep_going {
                            break;
                        }
                    }
                }));
            }
            return;
        }
        self.web_ipc = None;
        if !self.web.borrow_mut().hide() {
            return;
        }
        let timer = cx.background_executor().timer(Duration::from_secs(20));
        self.web_idle = Some(cx.spawn_in(window, async move |entity, cx| {
            timer.await;
            let _ = entity.update_in(cx, |this, _, _| this.web.borrow_mut().release_if_hidden());
        }));
    }

    fn handle_web_ipc(&mut self, msg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match msg {
            "ans" | "showAnswer" => self.reveal(window, cx),
            "ease1" => self.grade(Rating::Again, window, cx),
            "ease2" => self.grade(Rating::Hard, window, cx),
            "ease3" => self.grade(Rating::Good, window, cx),
            "ease4" => self.grade(Rating::Easy, window, cx),
            _ if msg.starts_with("play:") => {
                if let Some(file) = msg.strip_prefix("play:")
                    && let Some(view) = &self.view
                {
                    self.desktop.play_sound(&view.media, file);
                }
            }
            _ => {}
        }
    }

    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.answer || self.web.borrow().error.is_some() {
            return;
        }
        let Some(card) = self.view.as_ref().and_then(|view| view.card.as_ref()) else {
            return;
        };
        if matches!(&card.presentation, Presentation::Web(card) if card.has_typing) {
            let ticket = card.ticket;
            let input = match self.web.borrow().typed_input() {
                Ok(input) => input,
                Err(error) => {
                    self.error = Some(error.to_string());
                    cx.notify();
                    return;
                }
            };
            self.busy = true;
            cx.spawn_in(window, async move |app, cx| {
                let input = input.await.unwrap_or_default();
                let Ok(response) =
                    app.update_in(cx, |this, _, _| this.worker.compare(ticket, input))
                else {
                    return;
                };
                let result = response
                    .await
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("The collection worker stopped.")));
                let _ = app.update_in(cx, |this, window, cx| {
                    this.busy = false;
                    match result {
                        Ok(comparison) => {
                            this.comparison = Some(comparison);
                            this.flip(window, cx);
                        }
                        Err(error) => this.error = Some(format!("{error:#}")),
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        self.flip(window, cx);
    }

    fn flip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.answer = true;
        self.update_surface(window, cx);
        self.autoplay_current();
        self.focus.focus(window);
        cx.notify();
    }

    fn grade(&mut self, rating: Rating, window: &mut Window, cx: &mut Context<Self>) {
        if self.answer
            && self.web.borrow().error.is_none()
            && let Some(card) = self.view.as_ref().and_then(|view| view.card.as_ref())
        {
            haptic_alignment();
            let elapsed = self.shown.elapsed().as_millis().min(u32::MAX as u128) as u32;
            self.submit(Request::Grade(card.ticket, rating, elapsed), window, cx);
        }
    }

    fn handle_keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.is_held || self.busy || self.choosing_file {
            return;
        }
        let key = &event.keystroke;
        let no_cmd = !key.modifiers.platform && !key.modifiers.control && !key.modifiers.alt;
        if key.modifiers.platform && key.key == "," {
            self.go(Screen::Preferences, window, cx);
        } else if self.desktop.has_deck_form() && no_cmd && key.key == "escape" {
            self.cancel_deck_form(window, cx);
        } else if self.desktop.has_deck_form() && no_cmd && key.key == "enter" {
            self.save_deck_form(window, cx);
        } else if no_cmd && key.key == "escape" && self.desktop.close_active_modal() {
            self.update_surface(window, cx);
            self.focus.focus(window);
            cx.notify();
        } else if no_cmd && key.key == "enter" && self.submit_active_modal(window, cx) {
            // Handled active modal Enter submit.
        } else if no_cmd
            && key.key == "tab"
            && (self.desktop.screen == Screen::Add
                || self.desktop.screen == Screen::Sync
                || self.desktop.has_active_modal()
                || (self.desktop.screen == Screen::Browse && self.desktop.has_note()))
            && self.desktop.focus_next_field(key.modifiers.shift, window, cx)
        {
            // Handled field focus cycling.
        } else if key.modifiers.platform && key.key == "enter" && self.desktop.screen == Screen::Add
        {
            self.save_note(false, window, cx);
        } else if key.modifiers.platform
            && key.key == "enter"
            && ((self.desktop.screen == Screen::Browse && self.desktop.has_note())
                || (self.desktop.screen == Screen::Review && self.desktop.review_edit))
        {
            self.save_note(true, window, cx);
        } else if key.modifiers.platform
            && !key.modifiers.shift
            && !key.modifiers.control
            && !key.modifiers.alt
            && key.key.eq_ignore_ascii_case("f")
            && self.desktop.screen == Screen::Browse
        {
            self.desktop.focus_query(window, cx);
        } else if self.desktop.screen == Screen::Browse
            && no_cmd
            && key.key == "enter"
            && self.desktop.is_query_focused(window, cx)
        {
            self.desktop.offset = 0;
            self.search(window, cx);
        } else if self.desktop.any_input_focused(window, cx) {
            return;
        } else if key.modifiers.platform
            && key.modifiers.shift
            && key.key.eq_ignore_ascii_case("z")
            && self.view.as_ref().is_some_and(|view| view.can_redo)
        {
            self.submit(Request::Redo, window, cx);
        } else if key.modifiers.platform
            && !key.modifiers.shift
            && key.key == "z"
            && self.view.as_ref().is_some_and(|view| view.can_undo)
        {
            self.submit(Request::Undo, window, cx);
        } else if key.modifiers.platform
            && !key.modifiers.shift
            && !key.modifiers.control
            && !key.modifiers.alt
            && self.desktop.screen == Screen::Review
            && matches!(key.key.as_str(), "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7")
        {
            let flag = key.key.parse::<u32>().unwrap_or(0);
            self.flag_current_card(flag, window, cx);
        } else if key.modifiers.platform
            && !key.modifiers.shift
            && !key.modifiers.control
            && !key.modifiers.alt
            && self.desktop.screen != Screen::Review
            && matches!(key.key.as_str(), "1" | "2" | "3" | "4" | "5")
        {
            match key.key.as_str() {
                "1" => self.go(Screen::Decks, window, cx),
                "2" => self.open_add(window, cx),
                "3" => self.go(Screen::Browse, window, cx),
                "4" => self.go(Screen::Stats, window, cx),
                "5" => self.go(Screen::Sync, window, cx),
                _ => {}
            }
        } else if no_cmd {
            let screen = self.desktop.screen;
            match key.key.as_str() {
                "escape" if self.desktop.close_active_modal() => {
                    self.update_surface(window, cx);
                    cx.notify();
                }
                "escape" if matches!(screen, Screen::Review | Screen::Overview) => {
                    self.go(Screen::Decks, window, cx)
                }
                "s" if screen == Screen::Decks => self.go(Screen::Overview, window, cx),
                "s" if screen == Screen::Review => self.go(Screen::Overview, window, cx),
                "enter" | "space" if screen == Screen::Overview => {
                    self.go(Screen::Review, window, cx)
                }
                "a" if screen == Screen::Decks => self.open_add(window, cx),
                "b" if screen == Screen::Decks => self.go(Screen::Browse, window, cx),
                "r" if screen == Screen::Review => self.replay_audio(),
                "-" if screen == Screen::Review => self.bury_current_card(window, cx),
                "@" if screen == Screen::Review => self.suspend_current_card(window, cx),
                "!" if screen == Screen::Review => self.suspend_current_note(window, cx),
                "*" if screen == Screen::Review => self.toggle_mark_current(window, cx),
                "e" if screen == Screen::Review => self.edit_current_note(window, cx),
                "i" if screen == Screen::Review => self.open_current_card_info(window, cx),
                "space" | "enter" if screen == Screen::Review && !self.answer => {
                    self.reveal(window, cx)
                }
                "space" | "enter" | "3" if screen == Screen::Review => {
                    self.grade(Rating::Good, window, cx)
                }
                "1" if screen == Screen::Review => self.grade(Rating::Again, window, cx),
                "2" if screen == Screen::Review => self.grade(Rating::Hard, window, cx),
                "4" if screen == Screen::Review => self.grade(Rating::Easy, window, cx),
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn choose(&mut self, is_import: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.choosing_file {
            return;
        }
        self.choosing_file = true;
        let prompt = if is_import {
            "Import an Anki deck package (.apkg)"
        } else {
            "Open an Anki collection or backup (.anki2 or .colpkg)"
        };
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |app, cx| {
            let selection = selection.await;
            let _ = app.update_in(cx, |this, window, cx| {
                this.choosing_file = false;
                match selection {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            let request = if is_import {
                                Request::Import(path)
                            } else if path
                                .extension()
                                .and_then(|ext| ext.to_str())
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("colpkg"))
                            {
                                Request::Restore(path)
                            } else {
                                Request::Open(path, false, false)
                            };
                            this.submit(request, window, cx);
                        }
                    }
                    Ok(Err(error)) => this.error = Some(error.to_string()),
                    _ => {}
                }
                this.focus.focus(window);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Tempo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = *cx.global::<Palette>();
        self.desktop.sync_input_themes(colors.selection_bg(), cx);
        if self.desktop.step_animations() {
            window.request_animation_frame();
        }
        let mac_screen = match self.desktop.screen {
            Screen::Decks | Screen::Overview | Screen::Review => MacScreen::Decks,
            Screen::Add => MacScreen::Add,
            Screen::Browse => MacScreen::Browse,
            Screen::Stats => MacScreen::Stats,
            Screen::Sync => MacScreen::Sync,
            Screen::Preferences => MacScreen::Preferences,
        };
        if self.force_mac_sync
            || colors.dark != self.last_mac_dark
            || mac_screen != self.last_mac_screen
        {
            self.force_mac_sync = false;
            self.last_mac_dark = colors.dark;
            self.last_mac_screen = mac_screen;
            sync_window(window, colors.dark, mac_screen);
        }

        let active_toast: Option<(bool, String)> = if let Some(error) = &self.error {
            Some((true, error.clone()))
        } else if let Some(message) = self
            .view
            .as_ref()
            .and_then(|view| view.message.as_ref())
            .filter(|msg| self.dismissed_message.as_ref() != Some(*msg))
        {
            Some((false, message.clone()))
        } else {
            None
        };

        let toast_key = active_toast
            .as_ref()
            .map(|(is_err, text)| format!("{is_err}:{text}"));
        if toast_key != self.last_toast_key {
            self.last_toast_key = toast_key.clone();
            if toast_key.is_some() {
                let expected = toast_key.clone();
                self.toast_timer = Some(cx.spawn_in(window, async move |entity, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(3500))
                        .await;
                    let _ = entity.update_in(cx, |this, _, cx| {
                        if this.last_toast_key == expected {
                            if this.error.is_some() {
                                this.error = None;
                            } else if let Some(msg) =
                                this.view.as_ref().and_then(|v| v.message.clone())
                            {
                                this.dismissed_message = Some(msg);
                            }
                            this.last_toast_key = None;
                            cx.notify();
                        }
                    });
                }));
            } else {
                self.toast_timer = None;
            }
        }

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.window_glass())
            .text_color(rgb(colors.text))
            .font(font(".SystemUIFont"))
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_keys))
            .child(self.toolbar(colors, cx))
            .child(self.screen(colors, cx))
            .children(active_toast.map(|(is_err, text)| {
                let text_for_dismiss = text.clone();
                div()
                    .id("toast-capsule-wrap")
                    .absolute()
                    .bottom(px(18.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .px(px(24.))
                    .child(
                        div()
                            .id(("toast-capsule", is_err as usize))
                            .max_w(px(560.))
                            .max_h(px(64.))
                            .overflow_hidden()
                            .rounded_full()
                            .bg(colors.elevated_bg())
                            .border_1()
                            .border_color(colors.hairline())
                            .shadow(screens::toast_shadow(colors))
                            .px(px(14.))
                            .py(px(7.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .w(px(7.))
                                    .h(px(7.))
                                    .rounded_full()
                                    .flex_none()
                                    .bg(if is_err {
                                        colors.red()
                                    } else {
                                        rgb(colors.accent).into()
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if is_err {
                                        colors.red()
                                    } else {
                                        rgb(colors.text).into()
                                    })
                                    .child(text),
                            )
                            .child(
                                div()
                                    .id("toast-dismiss")
                                    .w(px(20.))
                                    .h(px(20.))
                                    .rounded_full()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.subdued))
                                    .hover(|s| s.bg(colors.pill_hover()).text_color(rgb(colors.text)))
                                    .child("✕")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if is_err {
                                            this.error = None;
                                        } else {
                                            this.dismissed_message = Some(text_for_dismiss.clone());
                                        }
                                        this.last_toast_key = None;
                                        this.toast_timer = None;
                                        cx.notify();
                                    })),
                            )
                            .with_animation(
                                ("toast-enter", is_err as usize),
                                Animation::new(motion::NORMAL)
                                    .with_easing(motion::apple_snappy_spring),
                                |el, delta| {
                                    el.opacity(delta)
                                        .mb(px((1.0 - delta) * -12.0))
                                },
                            ),
                    )
            }))
    }
}
