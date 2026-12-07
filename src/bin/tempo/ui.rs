use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext, Application, Bounds, Context, Div, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement, Styled, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, canvas, div, font, point, px, rgb,
    size, uniform_list,
};
use tempo_review::presentation::Presentation;
use tempo_review::study::{Rating, StudyView};

use crate::web::Surface;
use crate::worker::{Request, Worker};

#[path = "screens.rs"]
mod screens;
use crate::input::TextInput;
use crate::macos_bridge::{MacScreen, attach_window, sync_window};
use crate::theme::{Palette, Theme};
use screens::{Desktop, Screen};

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
                "tempo [COLLECTION.anki2 | --demo PATH.anki2 | --empty PATH.anki2 | --prepare-demo PATH.anki2]"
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
                    attach_window(window, palette.dark, MacScreen::Decks, tx);
                    cx.spawn_in(window, async move |app, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(50))
                                .await;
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
                    let mut app = Tempo {
                        worker,
                        desktop: Desktop::new(theme, folder, cx),
                        focus,
                        view: None,
                        error: None,
                        busy: false,
                        choosing_file: false,
                        answer: false,
                        comparison: None,
                        shown: Instant::now(),
                        web: Rc::default(),
                        web_idle: None,
                        web_ipc: None,
                        last_mac_dark: palette.dark,
                        last_mac_screen: MacScreen::Decks,
                    };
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
    last_mac_dark: bool,
    last_mac_screen: MacScreen,
}

impl Tempo {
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
        );
        self.busy = true;
        self.error = None;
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
                            this.search(window, cx);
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
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn update_surface(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.desktop.screen == Screen::Review
            && let Some(view) = &self.view
            && let Some(Presentation::Web(card)) = view.card.as_ref().map(|card| &card.presentation)
        {
            self.web_idle = None;
            self.web.borrow_mut().show(
                card.document_with_appearance(
                    self.answer,
                    self.comparison.as_deref(),
                    cx.global::<Palette>().dark,
                ),
                view.media.clone(),
            );
            if self.web_ipc.is_none() {
                self.web_ipc = Some(cx.spawn_in(window, async move |entity, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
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
        } else if no_cmd
            && key.key == "tab"
            && (self.desktop.screen == Screen::Add
                || (self.desktop.screen == Screen::Browse && self.desktop.has_note()))
            && self.desktop.focus_next_field(key.modifiers.shift, window, cx)
        {
            // Handled field focus cycling.
        } else if key.modifiers.platform && key.key == "enter" && self.desktop.screen == Screen::Add
        {
            self.save_note(false, window, cx);
        } else if key.modifiers.platform
            && key.key == "enter"
            && self.desktop.screen == Screen::Browse
            && self.desktop.has_note()
        {
            self.save_note(true, window, cx);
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
            && matches!(key.key.as_str(), "1" | "2" | "3" | "4" | "5" | "6" | "7")
        {
            let flag = key.key.parse::<u32>().unwrap_or(0);
            self.flag_current_card(flag, window, cx);
        } else if no_cmd {
            let screen = self.desktop.screen;
            match key.key.as_str() {
                "escape" if self.desktop.close_active_modal() => cx.notify(),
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
        let mac_screen = match self.desktop.screen {
            Screen::Decks | Screen::Overview | Screen::Review => MacScreen::Decks,
            Screen::Add => MacScreen::Add,
            Screen::Browse => MacScreen::Browse,
            Screen::Stats => MacScreen::Stats,
            Screen::Sync => MacScreen::Sync,
            Screen::Preferences => MacScreen::Preferences,
        };
        if colors.dark != self.last_mac_dark || mac_screen != self.last_mac_screen {
            self.last_mac_dark = colors.dark;
            self.last_mac_screen = mac_screen;
            sync_window(window, colors.dark, mac_screen);
        }
        div()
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
            .children(self.error.as_ref().map(|error| {
                div()
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(colors.hairline())
                    .text_color(colors.red())
                    .child(error.clone())
            }))
            .children(
                self.view
                    .as_ref()
                    .and_then(|view| view.message.as_ref())
                    .map(|message| {
                        div()
                            .px(px(16.))
                            .py(px(7.))
                            .border_t_1()
                            .border_color(colors.hairline())
                            .text_color(rgb(colors.subdued))
                            .child(message.clone())
                    }),
            )
    }
}
