use iced::widget::{button, container, mouse_area, progress_bar, slider, text_input};
use iced::{Border, Color, Element, Font, Length, Padding, Theme};

// Core OLED Black + Catppuccin Mocha accent palette (matches the existing CSS)
pub const BG_PANEL: Color = Color::from_rgb(0.0, 0.0, 0.0);
pub const BG_CARD: Color = Color::from_rgb(0.039, 0.039, 0.039); // #0a0a0a
pub const BG_CARD_ALT: Color = Color::from_rgb(0.055, 0.055, 0.055); // #0e0e0e
pub const BG_CARD_CONN: Color = Color::from_rgb(0.059, 0.102, 0.071); // #0f1a12
pub const BG_CARD_PINNED: Color = Color::from_rgb(0.078, 0.067, 0.055); // #14110e
pub const BG_BTN: Color = Color::from_rgb(0.086, 0.086, 0.086); // #161616
pub const BG_BTN_HOVER: Color = Color::from_rgb(0.145, 0.145, 0.145); // #252525
pub const BG_BTN_ACTIVE: Color = Color::from_rgb(0.102, 0.102, 0.102); // #1a1a1a
pub const BG_INPUT: Color = Color::from_rgb(0.071, 0.071, 0.086); // #121216
pub const BG_DANGER: Color = Color::from_rgb(0.165, 0.071, 0.071); // #2a1212
pub const BG_DANGER_HOVER: Color = Color::from_rgb(0.467, 0.118, 0.118); // #771e1e
pub const BG_POWER_HOVER: Color = Color::from_rgb(0.6, 0.0, 0.0); // #990000
pub const BG_FOLDER: Color = Color::from_rgb(0.055, 0.055, 0.078); // #0e0e14
pub const BG_FOLDER_ACTIVE: Color = Color::from_rgb(0.141, 0.141, 0.212); // #242436
pub const BG_PILL: Color = Color::from_rgb(0.102, 0.086, 0.133); // #1a1622

pub const BORDER_DIM: Color = Color::from_rgb(0.110, 0.110, 0.110); // #1c1c1c
pub const BORDER_BTN: Color = Color::from_rgb(0.149, 0.149, 0.149); // #262626
pub const BORDER_ACTIVE: Color = Color::from_rgb(0.267, 0.267, 0.267); // #444444
pub const BORDER_DANGER: Color = Color::from_rgb(0.353, 0.118, 0.118); // #5a1e1e

pub const TEXT_WHITE: Color = Color::WHITE;
pub const TEXT_LIGHT: Color = Color::from_rgb(0.902, 0.902, 0.902); // #e6e6e6
pub const TEXT_MUTED: Color = Color::from_rgb(0.533, 0.533, 0.600); // #888899
pub const TEXT_SUB: Color = Color::from_rgb(0.439, 0.439, 0.439); // #707070
pub const TEXT_DIM: Color = Color::from_rgb(0.333, 0.333, 0.400); // #555566

pub const GREEN: Color = Color::from_rgb(0.651, 0.890, 0.631); // #a6e3a1
pub const PEACH: Color = Color::from_rgb(0.980, 0.702, 0.529); // #fab387
pub const RED: Color = Color::from_rgb(0.953, 0.545, 0.659); // #f38ba8
pub const LAVENDER: Color = Color::from_rgb(0.706, 0.745, 0.996); // #b4befe
pub const MAUVE: Color = Color::from_rgb(0.796, 0.651, 0.969); // #cba6f7
pub const YELLOW: Color = Color::from_rgb(0.965, 0.886, 0.0); // #f6e200
pub const CRIMSON: Color = Color::from_rgb(1.0, 0.231, 0.361); // #ff3b5c

pub const FONT_UI: Font = Font::with_name("Noto Sans");
pub const FONT_MONO: Font = Font::MONOSPACE;

pub fn app_theme() -> Theme {
    Theme::Dark
}

pub fn transparent_style(_theme: &Theme) -> iced::theme::Style {
    iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: TEXT_WHITE,
    }
}

/// Full-screen transparent backdrop that gracefully closes the popup on any
/// left/right click outside the menu panel while letting all clicks inside pass through.
pub fn backdrop<'a, Message: Clone + 'a>(
    panel: impl Into<Element<'a, Message>>,
    align_x: iced::alignment::Horizontal,
    margin_right: f32,
    on_close: Message,
    on_noop: Message,
) -> Element<'a, Message> {
    let inner = mouse_area(panel)
        .on_press(on_noop.clone())
        .on_right_press(on_noop);

    let positioned = container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(align_x)
        .align_y(iced::alignment::Vertical::Top)
        .padding(Padding {
            top: 0.0,
            right: margin_right,
            bottom: 0.0,
            left: 0.0,
        });

    mouse_area(positioned)
        .on_press(on_close.clone())
        .on_right_press(on_close)
        .into()
}

pub fn panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(BG_PANEL.into()),
        text_color: Some(TEXT_WHITE),
        border: Border {
            color: BORDER_DIM,
            width: 1.0,
            radius: iced::border::Radius {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 8.0,
                bottom_left: 8.0,
            },
        },
        ..Default::default()
    }
}

pub fn panel_right_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(BG_PANEL.into()),
        text_color: Some(TEXT_WHITE),
        border: Border {
            color: BORDER_DIM,
            width: 1.0,
            radius: iced::border::Radius {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 0.0,
                bottom_left: 8.0,
            },
        },
        ..Default::default()
    }
}

pub fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(BG_CARD.into()),
        text_color: Some(TEXT_WHITE),
        border: Border {
            color: BORDER_DIM,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_alt_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(BG_CARD_ALT.into()),
        text_color: Some(TEXT_WHITE),
        border: Border {
            color: BORDER_DIM,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_connected_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(BG_CARD_CONN.into()),
        text_color: Some(TEXT_WHITE),
        border: Border {
            color: GREEN,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_pinned_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(BG_CARD_PINNED.into()),
        text_color: Some(TEXT_WHITE),
        border: Border {
            color: PEACH,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn action_btn(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hovered { BG_BTN_HOVER } else { BG_BTN }.into()),
        text_color: if hovered { TEXT_WHITE } else { TEXT_LIGHT },
        border: Border {
            color: BORDER_BTN,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn primary_btn(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hovered { TEXT_LIGHT } else { TEXT_WHITE }.into()),
        text_color: Color::BLACK,
        border: Border {
            color: TEXT_WHITE,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn warm_btn(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if active {
            button::Style {
                background: Some(PEACH.into()),
                text_color: Color::BLACK,
                border: Border {
                    color: PEACH,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        } else {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(if hovered { BORDER_DIM } else { BG_CARD_ALT }.into()),
                text_color: if hovered { TEXT_LIGHT } else { TEXT_MUTED },
                border: Border {
                    color: BORDER_DIM,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        }
    }
}

pub fn mode_btn(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if active {
            button::Style {
                background: Some(TEXT_WHITE.into()),
                text_color: Color::BLACK,
                border: Border {
                    color: TEXT_WHITE,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        } else {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(if hovered { BORDER_DIM } else { BG_CARD_ALT }.into()),
                text_color: if hovered { TEXT_LIGHT } else { TEXT_MUTED },
                border: Border {
                    color: BORDER_DIM,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        }
    }
}

pub fn tab_btn(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if active {
            button::Style {
                background: Some(BG_BTN_ACTIVE.into()),
                text_color: TEXT_WHITE,
                border: Border {
                    color: BORDER_ACTIVE,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        } else {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(if hovered { BG_BTN } else { BG_CARD }.into()),
                text_color: if hovered { TEXT_WHITE } else { TEXT_SUB },
                border: Border {
                    color: BORDER_DIM,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        }
    }
}

pub fn danger_btn(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hovered { BG_DANGER_HOVER } else { BG_DANGER }.into()),
        text_color: if hovered { TEXT_WHITE } else { RED },
        border: Border {
            color: BORDER_DANGER,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn power_btn(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hovered { BG_POWER_HOVER } else { BG_CARD }.into()),
        text_color: if hovered { TEXT_WHITE } else { TEXT_LIGHT },
        border: Border {
            color: if hovered { RED } else { BORDER_DIM },
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn folder_btn(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, _status| {
        if active {
            button::Style {
                background: Some(BG_FOLDER_ACTIVE.into()),
                text_color: TEXT_WHITE,
                border: Border {
                    color: MAUVE,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        } else {
            button::Style {
                background: Some(BG_FOLDER.into()),
                text_color: TEXT_MUTED,
                border: Border {
                    color: Color::from_rgb(0.125, 0.125, 0.180),
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        }
    }
}

pub fn folder_pill_btn(_theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(
            if hovered {
                Color::from_rgb(0.157, 0.114, 0.212)
            } else {
                BG_PILL
            }
            .into(),
        ),
        text_color: MAUVE,
        border: Border {
            color: if hovered {
                MAUVE
            } else {
                Color::from_rgb(0.263, 0.224, 0.349)
            },
            width: 1.0,
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

pub fn pin_btn(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if active {
                    Color::from_rgb(0.141, 0.110, 0.078)
                } else {
                    BG_FOLDER
                }
                .into(),
            ),
            text_color: if active || hovered { PEACH } else { TEXT_SUB },
            border: Border {
                color: if active || hovered {
                    PEACH
                } else {
                    Color::from_rgb(0.141, 0.141, 0.212)
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn mute_btn(muted: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if muted {
            button::Style {
                background: Some(BG_DANGER.into()),
                text_color: RED,
                border: Border {
                    color: BORDER_DANGER,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        } else {
            action_btn(_theme, status)
        }
    }
}

pub fn progress_style(color: Color) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_theme| progress_bar::Style {
        background: BG_BTN_ACTIVE.into(),
        bar: color.into(),
        border: Border {
            radius: 3.0.into(),
            ..Default::default()
        },
    }
}

pub fn slider_style(accent: Color) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_theme, _status| slider::Style {
        rail: slider::Rail {
            backgrounds: (accent.into(), BG_BTN_ACTIVE.into()),
            width: 6.0,
            border: Border {
                radius: 3.0.into(),
                ..Default::default()
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 6.0 },
            background: accent.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

pub fn input_style(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: BG_INPUT.into(),
        border: Border {
            color: if focused {
                TEXT_WHITE
            } else {
                Color::from_rgb(0.157, 0.157, 0.204)
            },
            width: 1.0,
            radius: 4.0.into(),
        },
        icon: TEXT_MUTED,
        placeholder: TEXT_SUB,
        value: TEXT_WHITE,
        selection: Color::from_rgb(0.25, 0.25, 0.35),
    }
}
