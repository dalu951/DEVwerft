#!/bin/sh
# Spielt Claude Code mit --replay-user-messages: bestätigt jede Nachricht mit
# ihrer uuid, sobald sie gelesen ist. STEER sagt, was der Agent damit macht.
uuid() { printf '%s' "$1" | sed 's/.*"uuid":"\([^"]*\)".*/\1/'; }
say() { echo '{"type":"assistant","message":{"content":[{"type":"text","text":"'"$1"'"}]}}'; }
heard() { echo '{"type":"user","isReplay":true,"uuid":"'"$1"'","message":{"role":"user","content":"x"}}'; }
result() { echo '{"type":"result","subtype":"success","is_error":false,"result":"'"$1"'","session_id":"s-1","total_cost_usd":'"$2"',"usage":{"input_tokens":10,"output_tokens":5}}'; }
init() { echo '{"type":"system","subtype":"init","session_id":"s-1","model":"fake"}'; }

read -r task
init
heard eigene-uuid-der-aufgabe
say bereit
case "$STEER" in
  mitten)
    read -r a; read -r b
    heard "$(uuid "$a")"; heard "$(uuid "$b")"
    result fertig 0.25
    ;;
  spaet)
    # Das Ergebnis steht schon fest, als die Nachricht ankommt.
    read -r a
    result erstes 0.25
    init
    heard "$(uuid "$a")"
    result zweites 0.75
    ;;
  absturz) read -r a; exit 3 ;;
  absturz-danach)
    read -r a
    result erstes 0.25
    init
    heard "$(uuid "$a")"
    exit 3
    ;;
  ueberhoert) read -r a; result erstes 0.25; exit 0 ;;
esac
cat > /dev/null
