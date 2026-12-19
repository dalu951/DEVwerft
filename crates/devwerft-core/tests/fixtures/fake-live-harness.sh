#!/bin/sh
# Spielt Claude Code im Steuer-Modus (--input-format stream-json,
# --permission-prompt-tool stdio): fragt nach einer Freigabe und stellt eine
# Frage, gibt die Antworten als Text zurück und endet erst, wenn stdin zu ist.
read -r task
echo '{"type":"system","subtype":"init","session_id":"live-1","model":"fake"}'
echo '{"type":"control_request","request_id":"req-a","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"npm test","description":"Tests"},"description":"Tests ausführen"}}'
read -r first
printf '{"type":"assistant","message":{"content":[{"type":"text","text":%s}]}}\n' "$(printf '%s' "$first" | sed 's/\\/\\\\/g; s/"/\\"/g; s/^/"/; s/$/"/')"
echo '{"type":"control_request","request_id":"req-b","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Welche Datenbank?","header":"DB","multiSelect":false,"options":[{"label":"SQLite","description":"lokal"},{"label":"Postgres","description":"Server"}]}]}}}'
read -r second
printf '{"type":"assistant","message":{"content":[{"type":"text","text":%s}]}}\n' "$(printf '%s' "$second" | sed 's/\\/\\\\/g; s/"/\\"/g; s/^/"/; s/$/"/')"
echo '{"type":"control_request","request_id":"req-c","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"a.txt","content":"x"}}}'
echo '{"type":"control_cancel_request","request_id":"req-c"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"fertig","session_id":"live-1"}'
# Wie Claude Code: auf weitere Nachrichten warten, bis stdin zu ist.
cat > /dev/null
