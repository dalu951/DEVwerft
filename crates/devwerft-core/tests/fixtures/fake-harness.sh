#!/bin/sh
# Nachgebautes Harness für Tests: gibt Stream-JSON aus wie claude -p.
case "$1" in
  ok)
    echo '{"type":"system","subtype":"init","session_id":"f-1","model":"fake"}'
    echo '{"type":"assistant","message":{"content":[{"type":"text","text":"Hallo"}]}}'
    echo '{"type":"result","subtype":"success","is_error":false,"result":"fertig","session_id":"f-1"}'
    ;;
  crash)
    echo '{"type":"system","subtype":"init","session_id":"f-2","model":"fake"}'
    echo "kaputt: Anmeldung fehlt" >&2
    exit 3
    ;;
  hang)
    echo '{"type":"system","subtype":"init","session_id":"f-3","model":"fake"}'
    sleep 30
    ;;
esac
