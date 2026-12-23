#!/bin/sh
# Nachgestelltes OpenCode: antwortet mit den Texten neben dem Projektordner
# und hält dort fest, womit der Lauf gestartet wurde.
case "$1" in
--version) cat ../version ;;
debug) cat ../agents ;;
run)
  printf '%s\n' "$@" >../args
  printf '%s' "$OPENCODE_CONFIG_CONTENT" >../config
  if [ -n "$OPENCODE_CONFIG" ]; then cat "$OPENCODE_CONFIG"; else echo '{}'; fi >../rules
  printf '%s' "$PWD" >../pwd
  printf '%s' "$OPENCODE_PASSWORD" >../password
  ;;
esac
