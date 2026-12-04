#!/bin/sh
# Claude Code's `/tui fullscreen` in a terminal card (issue #389), in steps so
# each can be looked at before the next: a scratch instance on an empty canvas,
# a card running `claude` with fullscreen forced by CLAUDE_CODE_NO_FLICKER=1
# (the setting in ~/.claude/settings.json is never touched), then the pointer.
#
#   tools/drive/fullscreen.sh start     launch, open claude, screenshot
#   tools/drive/fullscreen.sh drag      drag across the banner, did it select and copy
#   tools/drive/fullscreen.sh stop      quit, kill the scratch iftds, count them
#
# Say so first if Ekin is on the Mac (see lib.sh). Related: docs/agent/terminal.md.
. "$(dirname "$0")/lib.sh"
DATA=/tmp/infiniterm-fs-drive
INFINITERM_DATA_DIR=$DATA
export INFINITERM_DATA_DIR
SHOTS=/tmp/infiniterm-fs-drive/shots
case "${1:-}" in
start)
    FRESH=1
    drive_start
    # An empty canvas opens on the welcome page: a terminal card first.
    cmd t; wait_s 2
    cmd 1; wait_s 1
    type_text "cd ~/Code/infiniterm && CLAUDE_CODE_NO_FLICKER=1 claude"; key_code 36
    wait_s 9
    shot fs-01-start 1
    ;;
fit)
    _win
    cmd 0; wait_s 1
    shot fs-01b-actual 1
    ;;
drag)
    _win
    # A sentinel on the clipboard: if the drag selects text inside claude, it
    # copies it (OSC 52) and the sentinel is gone.
    printf 'SENTINEL' | pbcopy
    drag 165 130 330 130
    wait_s 1
    shot fs-02-after-drag 1
    printf 'clipboard after the drag: %s\n' "$(pbpaste | head -c 200)"
    ;;
hover)
    # The pointer over claude's /rc link, then away: a program in mouse mode
    # 1003 redraws a hovered element. Two shots to compare.
    _win
    cliclick "m:$((WX+700)),$((WY+500))"; wait_s 1
    shot fs-04-hover-off 0.5
    cliclick "m:$((WX+330)),$((WY+163))" "m:$((WX+342)),$((WY+164))"; wait_s 1
    shot fs-05-hover-on 0.5
    ;;
help)
    # /help: a dialog with a list longer than the card, to scroll.
    _win
    type_text "/help"; key_code 36; wait_s 2
    shot fs-06-help 1
    ;;
fill)
    # Local commands print text into the conversation with no API call, so
    # the main view gets longer than the card and can scroll.
    _win
    key_code 53; wait_s 1
    for _ in 1 2 3 4; do type_text "/context"; key_code 36; wait_s 2; done
    shot fs-09-filled 1
    ;;
wheel)
    _win
    swift "$ROOT/.scratchpad/scroll.swift" "$((WX+700))" "$((WY+400))" -3 6
    wait_s 1
    shot fs-07-wheel-down 0.5
    swift "$ROOT/.scratchpad/scroll.swift" "$((WX+700))" "$((WY+400))" 3 12
    wait_s 1
    shot fs-08-wheel-up 0.5
    ;;
jump)
    # Claude's "Jump to bottom (click)" button, shown after a wheel scroll up.
    _win
    click 800 785; wait_s 1
    shot fs-10-after-jump 0.5
    ;;
copy)
    # Claude's own copy of its selection: Ctrl+C with a selection, which it
    # puts on the clipboard with OSC 52 (`TermEvent::Clipboard`).
    _win
    key c "control down"; wait_s 1
    shot fs-03-after-copy 1
    printf 'clipboard after ctrl+c: %s\n' "$(pbpaste | head -c 200)"
    ;;
stop)
    drive_stop
    for p in $(pgrep -f "iftd.*--socket $DATA" 2>/dev/null); do kill "$p"; done
    sleep 1
    echo "scratch iftds left: $(pgrep -f "iftd.*--socket $DATA" 2>/dev/null | wc -l | tr -d ' ')"
    ;;
*) echo "usage: fullscreen.sh start|drag|stop" >&2; exit 2 ;;
esac
