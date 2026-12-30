// SPDX-License-Identifier: MPL-2.0
//! corvi browser setup: pick web browsers on first login and install them
//! from Flathub. Started from /etc/xdg/autostart with --autostart, and from
//! the app launcher without it.

mod browsers;
mod setup;

use browsers::{BROWSERS, Browser};
use cosmic::app::{Core, Settings, Task};
use cosmic::iced::{Alignment, Length, Size, window};
use cosmic::prelude::*;
use cosmic::{executor, widget};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn main() -> cosmic::iced::Result {
    let autostart = std::env::args().any(|a| a == "--autostart");
    if autostart {
        if setup::is_done(&setup::config_home()) {
            // Already finished or skipped once: stay quiet on later logins.
            return Ok(());
        }
        if !wait_for_initial_setup() {
            return Ok(());
        }
    }

    let settings = Settings::default()
        .size(Size::new(560.0, 680.0))
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(420.0)
                .min_height(480.0),
        );
    cosmic::app::run::<App>(settings, ())
}

/// On first login, COSMIC's own setup wizard starts at the same time. Wait
/// (without a window) until it's finished, so the browser setup comes after
/// it. Returns false if the wizard was closed without finishing; it starts
/// again on the next login, and so does this.
fn wait_for_initial_setup() -> bool {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let installed = Path::new(setup::INITIAL_SETUP_BIN).exists();
    let interval = std::time::Duration::from_secs(2);
    let mut idle_secs = 0;
    loop {
        let done = setup::initial_setup_marker(&home).exists();
        let running = setup::initial_setup_running(Path::new("/proc"));
        match setup::next_wait_step(installed, done, running, idle_secs) {
            setup::WaitStep::Show => return true,
            setup::WaitStep::GiveUp => return false,
            setup::WaitStep::Wait => {
                std::thread::sleep(interval);
                idle_secs = if running {
                    0
                } else {
                    idle_secs + interval.as_secs()
                };
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Toggle(&'static str, bool),
    /// Flathub's catalog was refreshed; look for icons again.
    CatalogRefreshed(Result<(), String>),
    Install,
    Installed(Result<(), String>),
    Skip,
    Close,
}

enum State {
    Choosing,
    Installing,
    Finished(Result<(), String>),
}

pub struct App {
    core: Core,
    state: State,
    /// Selected app IDs, in the order they were picked; the first one
    /// becomes the default browser.
    selected: Vec<&'static str>,
    /// App IDs that are already installed when the app started.
    installed: Vec<&'static str>,
    /// Icons from Flathub's catalog, by app ID.
    icons: HashMap<&'static str, PathBuf>,
}

impl App {
    fn close(&self) -> Task<Message> {
        match self.core.main_window_id() {
            Some(id) => window::close(id),
            None => Task::none(),
        }
    }

    fn load_icons(&mut self) {
        let ids: Vec<&'static str> = BROWSERS.iter().map(|b| b.id).collect();
        self.icons = setup::find_icons(&ids).into_iter().collect();
    }

    fn names(&self) -> String {
        self.selected
            .iter()
            .filter_map(|id| BROWSERS.iter().find(|b| b.id == *id))
            .map(|b| b.name)
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn browser_item(&self, browser: &'static Browser) -> widget::list::ListButton<'_, Message> {
        let installed = self.installed.contains(&browser.id);
        let checked = installed || self.selected.contains(&browser.id);
        let description = if installed {
            format!("{} (already installed)", browser.description)
        } else {
            browser.description.to_string()
        };
        let id = browser.id;

        let icon: Element<'_, Message> = match self.icons.get(id) {
            Some(path) => widget::icon(widget::icon::from_path(path.clone()))
                .size(32)
                .into(),
            None => widget::icon::from_name("web-browser-symbolic")
                .size(32)
                .into(),
        };
        let checkbox = widget::checkbox(checked)
            .on_toggle_maybe((!installed).then_some(move |on| Message::Toggle(id, on)));
        let label = widget::column::with_capacity(2)
            .push(widget::text::body(browser.name))
            .push(widget::text::caption(description))
            .spacing(2)
            .width(Length::Fill);

        // checkbox, icon, name + description; the whole row toggles
        widget::list::button(widget::settings::item_row(vec![
            checkbox.into(),
            icon,
            label.into(),
        ]))
        .on_press_maybe((!installed).then_some(Message::Toggle(id, !checked)))
    }

    fn choosing_view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();

        let mut list = widget::settings::section();
        for browser in BROWSERS {
            list = list.add(self.browser_item(browser));
        }

        let hint = match self.selected.first() {
            Some(first) => {
                let name = BROWSERS
                    .iter()
                    .find(|b| b.id == *first)
                    .map_or("", |b| b.name);
                format!("{name} will be your default browser and gets pinned to the dock.")
            }
            None => "The first browser you pick becomes your default browser.".to_string(),
        };

        let buttons = widget::row::with_capacity(3)
            .push(widget::space::horizontal())
            .push(widget::button::standard("Skip").on_press(Message::Skip))
            .push(
                widget::button::suggested("Install")
                    .on_press_maybe((!self.selected.is_empty()).then_some(Message::Install)),
            )
            .spacing(spacing.space_s)
            .align_y(Alignment::Center);

        widget::column::with_capacity(5)
            .push(widget::text::title3("Choose your web browser"))
            .push(widget::text::body(
                "corvi doesn't come with a browser. Pick one or more; they are \
                 installed from Flathub for your user, no password needed.",
            ))
            .push(widget::scrollable(list).height(Length::Fill))
            .push(widget::text::caption(hint))
            .push(buttons)
            .spacing(spacing.space_m)
            .padding(spacing.space_l)
            .into()
    }

    fn installing_view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        widget::container(
            widget::column::with_capacity(3)
                .push(widget::progress_bar::circular::Circular::new().size(48.0))
                .push(widget::text::title4(format!("Installing {}", self.names())))
                .push(widget::text::body(
                    "This can take a few minutes, depending on your connection.",
                ))
                .spacing(spacing.space_m)
                .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .padding(spacing.space_l)
        .into()
    }

    fn finished_view(&self, result: &Result<(), String>) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let (icon, title, body, buttons) = match result {
            Ok(()) => (
                "emblem-ok-symbolic",
                "All set".to_string(),
                format!(
                    "{} installed. You'll find it in the dock and the app launcher.",
                    self.names()
                ),
                widget::row::with_capacity(1)
                    .push(widget::button::suggested("Close").on_press(Message::Close)),
            ),
            Err(error) => (
                "dialog-error-symbolic",
                "Installation failed".to_string(),
                format!("{error}\n\nCheck your internet connection and try again."),
                widget::row::with_capacity(2)
                    .push(widget::button::standard("Skip").on_press(Message::Skip))
                    .push(widget::button::suggested("Try again").on_press(Message::Install))
                    .spacing(spacing.space_s),
            ),
        };
        widget::container(
            widget::column::with_capacity(4)
                .push(widget::icon::from_name(icon).size(48))
                .push(widget::text::title4(title))
                .push(widget::text::body(body).align_x(Alignment::Center))
                .push(buttons)
                .spacing(spacing.space_m)
                .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .padding(spacing.space_l)
        .into()
    }
}

impl cosmic::Application for App {
    type Executor = executor::Default;
    type Flags = ();
    type Message = Message;

    const APP_ID: &'static str = "io.github.stiat.CorviBrowserSetup";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: ()) -> (Self, Task<Message>) {
        let installed = BROWSERS
            .iter()
            .map(|b| b.id)
            .filter(|id| setup::is_installed(id))
            .collect();
        let mut app = App {
            core,
            state: State::Choosing,
            selected: Vec::new(),
            installed,
            icons: HashMap::new(),
        };
        app.load_icons();
        app.set_header_title("Browser setup".into());
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title("Browser setup".into(), id),
            None => Task::none(),
        };
        // Icons normally come with the image. Only if one is missing, get
        // Flathub's catalog in the background and look again.
        let task = if app.icons.len() < BROWSERS.len() {
            let refresh = cosmic::task::future(async {
                Message::CatalogRefreshed(setup::refresh_appstream().await)
            });
            Task::batch([title, refresh])
        } else {
            title
        };
        (app, task)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Toggle(id, on) => {
                self.selected.retain(|s| *s != id);
                if on {
                    self.selected.push(id);
                }
            }
            Message::CatalogRefreshed(result) => {
                // Without network the generic icon simply stays.
                if let Err(e) = result {
                    eprintln!("could not refresh the Flathub catalog: {e}");
                }
                self.load_icons();
            }
            Message::Install => {
                if self.selected.is_empty() {
                    return Task::none();
                }
                self.state = State::Installing;
                let ids: Vec<String> = self.selected.iter().map(|s| (*s).to_string()).collect();
                return cosmic::task::future(async move {
                    Message::Installed(setup::install(ids).await)
                });
            }
            Message::Installed(result) => {
                if result.is_ok()
                    && let Err(e) = setup::mark_done(&setup::config_home())
                {
                    eprintln!("could not save that setup is done: {e}");
                }
                self.state = State::Finished(result);
            }
            Message::Skip => {
                if let Err(e) = setup::mark_done(&setup::config_home()) {
                    eprintln!("could not save that setup is done: {e}");
                }
                return self.close();
            }
            Message::Close => return self.close(),
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        match &self.state {
            State::Choosing => self.choosing_view(),
            State::Installing => self.installing_view(),
            State::Finished(result) => self.finished_view(result),
        }
    }
}
