use crate::ipc::{self, SocketGuard};
use crate::theme;
use chrono::{Datelike, Local, NaiveDate};
use iced::widget::{button, column, container, row, text, Space};
use iced::{Alignment, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use std::time::{Duration, Instant};

const SOCK_NAME: &str = "calendar_popup";

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    PrevMonth,
    NextMonth,
    JumpToday,
    Close,
    Noop,
    Ipc(String),
    Event(Event),
}

struct CalendarState {
    opened_at: Instant,
    has_focused: bool,
    cursor_inside: bool,
    view_year: i32,
    view_month: u32,
    now_time: String,
    now_date: String,
    now_tz: String,
    today: NaiveDate,
}

impl CalendarState {
    fn new() -> Self {
        let mut s = Self {
            opened_at: Instant::now(),
            has_focused: false,
            cursor_inside: false,
            view_year: 2026,
            view_month: 1,
            now_time: String::new(),
            now_date: String::new(),
            now_tz: String::new(),
            today: Local::now().date_naive(),
        };
        s.refresh_clock();
        s.view_year = s.today.year();
        s.view_month = s.today.month();
        s
    }

    fn refresh_clock(&mut self) {
        let now = Local::now();
        self.today = now.date_naive();
        self.now_time = now.format("%H:%M:%S").to_string();
        self.now_date = now.format("%A, %d %B %Y").to_string();
        let tz = now.format("%Z").to_string();
        let offset = now.format("%:z").to_string();
        self.now_tz = format!("{} • UTC{}", if tz.is_empty() { "Local" } else { &tz }, offset);
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    let next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    (next - first).num_days() as u32
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

fn update(state: &mut CalendarState, message: Message) -> Task<Message> {
    match message {
        Message::Tick => {
            state.refresh_clock();
            Task::none()
        }
        Message::PrevMonth => {
            if state.view_month == 1 {
                state.view_month = 12;
                state.view_year -= 1;
            } else {
                state.view_month -= 1;
            }
            Task::none()
        }
        Message::NextMonth => {
            if state.view_month == 12 {
                state.view_month = 1;
                state.view_year += 1;
            } else {
                state.view_month += 1;
            }
            Task::none()
        }
        Message::JumpToday => {
            state.refresh_clock();
            state.view_year = state.today.year();
            state.view_month = state.today.month();
            Task::none()
        }
        Message::Close => iced::exit(),
        Message::Ipc(cmd) => {
            if matches!(cmd.as_str(), "toggle" | "close" | "quit") {
                iced::exit()
            } else {
                Task::none()
            }
        }
        Message::Event(ev) => match ev {
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => iced::exit(),
            Event::Mouse(iced::mouse::Event::CursorEntered) => {
                state.cursor_inside = true;
                Task::none()
            }
            Event::Mouse(iced::mouse::Event::CursorLeft) => {
                state.cursor_inside = false;
                Task::none()
            }
            Event::Window(iced::window::Event::Focused) => {
                state.has_focused = true;
                Task::none()
            }
            Event::Window(iced::window::Event::Unfocused) => {
                if state.has_focused
                    && !state.cursor_inside
                    && state.opened_at.elapsed() > Duration::from_millis(350)
                {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        },
        _ => Task::none(),
    }
}

fn view(state: &CalendarState) -> Element<'_, Message> {
    let clock_info = column![
        text(&state.now_time)
            .size(26)
            .font(theme::FONT_MONO)
            .color(theme::TEXT_WHITE),
        text(&state.now_date).size(12).color(theme::LAVENDER),
        text(&state.now_tz).size(10).color(theme::TEXT_MUTED),
    ]
    .spacing(2)
    .width(Length::Fill);

    let btn_box = column![
        button(text("✕").size(11))
            .style(theme::action_btn)
            .padding([4, 10])
            .on_press(Message::Close),
        button(text("Today").size(11))
            .style(theme::action_btn)
            .padding([4, 10])
            .on_press(Message::JumpToday),
    ]
    .spacing(6)
    .align_x(Alignment::End);

    let clock_card = container(row![clock_info, btn_box].spacing(8).align_y(Alignment::Center))
        .padding([10, 12])
        .width(Length::Fill)
        .style(theme::card_style);

    // Calendar month header
    let cal_hdr = row![
        button(text("‹").size(13))
            .style(theme::action_btn)
            .padding([2, 8])
            .on_press(Message::PrevMonth),
        container(
            text(format!("{} {}", month_name(state.view_month), state.view_year))
                .size(12)
                .color(theme::TEXT_WHITE)
        )
        .width(Length::Fill)
        .center_x(Length::Fill),
        button(text("›").size(13))
            .style(theme::action_btn)
            .padding([2, 8])
            .on_press(Message::NextMonth),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut day_hdr = row![].spacing(4);
    for d in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] {
        day_hdr = day_hdr.push(
            container(text(d).size(10).color(theme::TEXT_MUTED))
                .width(Length::Fill)
                .center_x(Length::Fill),
        );
    }

    let first = NaiveDate::from_ymd_opt(state.view_year, state.view_month, 1).unwrap();
    let offset = first.weekday().num_days_from_sunday() as usize;
    let total_days = days_in_month(state.view_year, state.view_month);

    let mut grid = column![cal_hdr, Space::new().height(4), day_hdr].spacing(4);
    let mut day = 1u32;
    for week in 0..6 {
        if day > total_days && week > 0 {
            break;
        }
        let mut r = row![].spacing(4);
        for col in 0..7 {
            let idx = week * 7 + col;
            if idx < offset || day > total_days {
                r = r.push(container(text("")).width(Length::Fill).height(24));
            } else {
                let is_today = state.today.year() == state.view_year
                    && state.today.month() == state.view_month
                    && state.today.day() == day;
                let cell: Element<'_, Message> = if is_today {
                    container(text(day.to_string()).size(11).color(iced::Color::BLACK))
                        .width(Length::Fill)
                        .height(24)
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .style(|_| container::Style {
                            background: Some(theme::TEXT_WHITE.into()),
                            border: iced::Border {
                                radius: 4.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .into()
                } else {
                    container(text(day.to_string()).size(11).color(theme::TEXT_LIGHT))
                        .width(Length::Fill)
                        .height(24)
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .into()
                };
                r = r.push(cell);
                day += 1;
            }
        }
        grid = grid.push(r);
    }

    let cal_card = container(grid)
        .padding([8, 10])
        .width(Length::Fill)
        .style(theme::card_style);

    let panel = container(column![clock_card, cal_card].spacing(10))
        .padding(12)
        .width(Length::Fixed(324.0))
        .height(Length::Fixed(326.0))
        .style(theme::panel_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Center,
        0.0,
        Message::Close,
        Message::Noop,
    )
}

fn subscription(_state: &CalendarState) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
        ipc::spawn_ipc_listener(SOCK_NAME).map(Message::Ipc),
        iced::event::listen().map(Message::Event),
    ])
}

pub fn run() {
    if ipc::try_send_to_existing(SOCK_NAME, "toggle") {
        return;
    }
    ipc::close_other_popups(SOCK_NAME);
    let _guard = SocketGuard::new(SOCK_NAME);
    iced_layershell::disable_clipboard();

    let layer_settings = LayerShellSettings {
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        layer: Layer::Top,
        exclusive_zone: 0,
        size: None,
        margin: (0, 0, 0, 0),
        keyboard_interactivity: KeyboardInteractivity::OnDemand,
        ..Default::default()
    };

    let _ = iced_layershell::application(CalendarState::new, "waybar-calendar", update, view)
        .layer_settings(layer_settings)
        .default_font(theme::FONT_UI)
        .theme(|_: &CalendarState| theme::app_theme())
        .style(|_: &CalendarState, t: &iced::Theme| theme::transparent_style(t))
        .scale_factor(|_: &CalendarState| 1.15)
        .subscription(subscription)
        .run();
}
