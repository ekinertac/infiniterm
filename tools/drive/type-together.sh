#!/bin/sh
# Typing with several terminals selected goes to all of them
# (`Model::typing_along`, input.rs, ime.rs): three shells on a fresh canvas,
# Select All, one typed line, a paste, the up arrow, then one card alone.
# `ift read` prints what each card shows, so the check is text, not pixels;
# one screenshot shows the status bar's count.
#
# Say so first if Ekin is on the Mac (see lib.sh). It puts a line on the
# clipboard. Related: docs/agent/canvas-interaction.md.
. "$(dirname "$0")/lib.sh"
DATA=/tmp/infiniterm-type-drive
INFINITERM_DATA_DIR=$DATA
export INFINITERM_DATA_DIR
SHOTS=$DATA/shots
FRESH=1
drive_start
cmd t; wait_s 2
cmd t; wait_s 2
cmd t; wait_s 3
# Card 4, the last one made, stays focused; 1 is the welcome page.
ift run focus.selectAll; wait_s 1
type_text "echo typed-to-all"; key_code 36; wait_s 1
printf 'echo pasted-to-all' | pbcopy
cmd v; wait_s 1; key_code 36; wait_s 1
key_code 126; wait_s 1
shot type-01-all-selected 0.5
key c "control down"; wait_s 1
ift focus 2; wait_s 1
type_text "echo only-card-two"; key_code 36; wait_s 1
for n in 2 3 4; do
    printf 'card %s: ' "$n"
    ift read "$n" --all | grep -E '^(typed-to-all|pasted-to-all|only-card-two)' | tr '\n' ' '
    echo
done
drive_stop
for p in $(pgrep -f "iftd.*--socket $DATA" 2>/dev/null); do kill "$p"; done
sleep 1
echo "scratch iftds left: $(pgrep -f "iftd.*--socket $DATA" 2>/dev/null | wc -l | tr -d ' ')"
