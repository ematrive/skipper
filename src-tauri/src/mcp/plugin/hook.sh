#!/bin/sh
# Hook of the Skipper plugin for Claude Code: hands the event (JSON on stdin) to Skipper on
# 127.0.0.1 and prints Skipper's answer. When Skipper is closed, or anything fails, it prints
# nothing and exits 0: Claude Code goes on as without the plugin. Except one case: a Bash command
# that names a production server (the list Skipper writes, @PROD_HOSTS@ below) asks in Claude Code.
# $1: seconds to wait for Skipper (longer for PreToolUse, which may wait for an approval).
# $2: "decide" when Skipper's answer is the hook's output (PreToolUse); otherwise nothing is
#     printed, so nothing reaches Claude's context.
max="${1:-5}"
mode="${2:-}"
port="${CLAUDE_PLUGIN_OPTION_PORT:-47823}"
token="${CLAUDE_PLUGIN_OPTION_TOKEN:-}"
prod_hosts=@PROD_HOSTS@
dir=$(mktemp -d "${TMPDIR:-/tmp}/skipper-hook.XXXXXX") || exit 0
trap 'rm -rf "$dir"' EXIT
cat > "$dir/event"

# Skipper did not answer, or the answer is not Skipper's: a command that names a production
# server asks in Claude Code; any other goes on as without the plugin.
fallback() {
  [ "$mode" = "decide" ] || exit 0
  if [ -s "$prod_hosts" ] && grep -qiwF -f "$prod_hosts" "$dir/event" 2>/dev/null; then
    printf '%s\n' "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"ask\",\"permissionDecisionReason\":\"$1: il comando nomina un server di produzione, conferma qui.\"}}"
  fi
  exit 0
}

command -v curl >/dev/null 2>&1 || fallback "Skipper non raggiungibile (manca curl)"
# Inside tmux: the session's name, to find Skipper's terminal tab attached to it.
tmux_session=""
if [ -n "${TMUX:-}" ] && [ -n "${TMUX_PANE:-}" ]; then
  tmux_session=$(tmux display-message -p -t "$TMUX_PANE" '#S' 2>/dev/null | tr -cd 'A-Za-z0-9_.:-')
fi
# A fresh nonce: Skipper signs it with the answer (HMAC with the plugin's key), so an answer
# recorded earlier, or made by another program listening on the port, does not pass.
nonce=$(od -An -N16 -tx1 /dev/urandom 2>/dev/null | tr -cd '0-9a-f')
# The token goes through curl's config on stdin, never on the command line.
printf 'header = "Authorization: Bearer %s"\n' "$token" | curl -sS --fail --max-time "$max" -K - \
  -H "Content-Type: application/json" -H "X-Skipper-Pid: $PPID" -H "X-Skipper-Tmux: $tmux_session" -H "X-Skipper-Nonce: $nonce" \
  -D "$dir/headers" -o "$dir/answer" --data-binary @"$dir/event" "http://127.0.0.1:$port/hook" 2>/dev/null \
  || fallback "Skipper non risponde"
[ "$mode" = "decide" ] || exit 0

# Until Skipper sets the key (an older plugin configuration) the answer is taken as it is.
if [ -n "${CLAUDE_PLUGIN_OPTION_KEY:-}" ]; then
  proof=$(sed -n 's/^[Xx]-[Ss]kipper-[Pp]roof: *\([0-9a-f]*\).*/\1/p' "$dir/headers" | head -n 1)
  # perl, with the key in its environment: never on a command line, where `ps` would show it.
  want=$(SKIPPER_NONCE="$nonce" perl -MDigest::SHA=hmac_sha256_hex -e 'local $/; my $b = <STDIN>; print hmac_sha256_hex("$ENV{SKIPPER_NONCE}\n$b", $ENV{CLAUDE_PLUGIN_OPTION_KEY})' < "$dir/answer" 2>/dev/null)
  if [ -z "$nonce" ] || [ -z "$want" ] || [ "$proof" != "$want" ]; then
    fallback "La risposta arrivata sulla porta di Skipper non è firmata da Skipper"
  fi
fi
cat "$dir/answer"
printf '\n'
exit 0
