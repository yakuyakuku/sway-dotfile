from datetime import datetime

from kitty.fast_data_types import Screen, get_boss
from kitty.tab_bar import (
    DrawData,
    ExtraData,
    TabBarData,
    as_rgb,
    draw_tab_with_powerline,
)

# Endfield Tactical Monochrome + Yellow palette
KEY_COLOR = as_rgb(0xF6E200)
LABEL_COLOR = as_rgb(0xC8CDD8)
MUTED_COLOR = as_rgb(0x8A92A4)
SEP_COLOR = as_rgb(0x525866)

FG_MAP = {
    "key": KEY_COLOR,
    "label": LABEL_COLOR,
    "muted": MUTED_COLOR,
    "sep": SEP_COLOR,
    "info": MUTED_COLOR,
}


def _get_terminal_info() -> str:
    parts: list[str] = []
    try:
        boss = get_boss()
        if boss is not None:
            tm = boss.active_tab_manager
            if tm is not None and tm.active_tab is not None:
                tab = tm.active_tab
                layout = tab.current_layout.name
                win_count = len(tab.windows)
                parts.append(f"{layout} [{win_count}]" if win_count > 1 else layout)
    except Exception:
        pass
    parts.append(datetime.now().strftime("%H:%M"))
    return " │ ".join(parts)


def _build_tiers() -> list[list[tuple[str, str, int]]]:
    info = _get_terminal_info()
    return [
        [
            ("Alt+T", "key", 1), (" New", "label", 0), (" · ", "sep", 0),
            ("Alt+W", "key", 1), (" Close", "label", 0), (" · ", "sep", 0),
            ("Alt+S", "key", 1), (" Split", "label", 0), (" · ", "sep", 0),
            ("Alt+H", "key", 1), (" Help", "label", 0), ("  │  ", "sep", 0),
            (info, "info", 0),
        ],
        [
            ("Alt+T", "key", 1), (" New", "label", 0), (" · ", "sep", 0),
            ("Alt+H", "key", 1), (" Help", "label", 0), ("  │  ", "sep", 0),
            (info, "info", 0),
        ],
        [
            ("Alt+H", "key", 1), (" Help", "label", 0), (" │ ", "sep", 0),
            (info, "info", 0),
        ],
        [
            ("Alt+H", "key", 1), (" Help", "label", 0),
        ],
    ]


def _segments_width(segments: list[tuple[str, str, int]]) -> int:
    return sum(len(text) for text, _, _ in segments)


def draw_tab(
    draw_data: DrawData,
    screen: Screen,
    tab: TabBarData,
    before: int,
    max_title_length: int,
    index: int,
    is_last: bool,
    extra_data: ExtraData,
) -> int:
    end = draw_tab_with_powerline(
        draw_data, screen, tab, before, max_title_length, index, is_last, extra_data
    )

    if is_last and not extra_data.for_layout:
        default_bg = as_rgb(int(draw_data.default_bg))
        screen.cursor.bg = default_bg
        screen.cursor.fg = MUTED_COLOR
        screen.cursor.bold = False
        screen.cursor.italic = False

        # Stay strictly within [0 .. screen.columns - 1] so Kitty never wraps or clips
        right_limit = screen.columns - 1
        remaining = right_limit - end

        chosen = None
        chosen_width = 0
        for segments in _build_tiers():
            w = _segments_width(segments)
            if remaining >= w + 2:
                chosen = segments
                chosen_width = w
                break

        if chosen is not None:
            start_x = right_limit - chosen_width
            if screen.cursor.x < start_x:
                screen.draw(" " * (start_x - screen.cursor.x))
            screen.cursor.x = start_x
            for text, fg_type, is_bold in chosen:
                screen.cursor.fg = FG_MAP[fg_type]
                screen.cursor.bold = bool(is_bold)
                screen.draw(text)
            screen.cursor.bold = False

    return end
