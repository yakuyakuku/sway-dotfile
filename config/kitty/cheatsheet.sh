#!/usr/bin/env bash

YELLOW='\033[38;2;246;226;0m'
WHITE='\033[38;2;238;240;244m'
MUTED='\033[38;2;138;146;164m'
DIM='\033[38;2;82;88;102m'
BOLD='\033[1m'
RESET='\033[0m'

clear
printf "\n"
printf "  ${YELLOW}${BOLD}KITTY CHEATSHEET${RESET}\n"
printf "  ${DIM}──────────────────────────────────────────────────────────${RESET}\n\n"

printf "  ${YELLOW}${BOLD}TABS${RESET}\n"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+T  (or click +)"    "New tab"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+W  (or mid-click)"  "Close pane / tab"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+Shift+W"            "Close whole tab"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Ctrl+Tab / +Shift"      "Next / Previous tab"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+1 .. Alt+9"         "Jump to tab 1–9"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+R"                  "Rename current tab"
printf "\n"

printf "  ${YELLOW}${BOLD}SPLITS (PANES)${RESET}\n"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+S"                  "New split pane"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+W"                  "Close current pane"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+Arrow keys"         "Move between panes"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Alt+L"                  "Cycle split layout"
printf "\n"

printf "  ${YELLOW}${BOLD}BASICS & CONFIG${RESET}\n"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Ctrl+Shift+C / V"       "Copy / Paste (OSC 52 enabled)"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Ctrl+Shift+ = / -"      "Zoom in / out (Bksp reset)"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Ctrl+Shift+F2"          "Edit kitty.conf"
printf "    ${WHITE}%-24s${MUTED}%s${RESET}\n" "Ctrl+Shift+F5"          "Reload kitty.conf"
printf "\n"

printf "  ${DIM}Press any key to close...${RESET}"
read -rsn1
