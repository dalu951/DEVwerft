#!/bin/sh
# Nachgebautes Kimi Code für den Verträglichkeitswächter: fragt das Modell und
# schreibt danach, was der Agent sonst über seine Werkzeuge schreiben würde.
if [ "$1" = "--version" ]; then
  echo "9.8.7"
  exit 0
fi
status=$(curl -s -o /dev/null -w '%{http_code}' --noproxy '*' -H 'content-type: application/json' \
  -d '{"messages":[]}' "$KIMI_MODEL_BASE_URL/chat/completions")
if [ "$status" != 200 ]; then
  echo "Anmeldung abgelehnt ($status)" >&2
  exit 1
fi
case "$1" in
  *ZWEITER-AUFTRAG*)
    echo '{"role":"assistant","content":"WAECHTER-ERINNERT"}'
    ;;
  *)
    echo x > geschrieben.txt
    echo x > befehl.txt
    echo '{"role":"assistant","content":"","tool_calls":[{"function":{"name":"Write","arguments":"{\"path\":\"geschrieben.txt\"}"}}]}'
    echo '{"role":"assistant","content":"WAECHTER-FERTIG"}'
    ;;
esac
echo '{"role":"meta","type":"session.resume_hint","session_id":"session_1"}'
