#!/usr/bin/env bash
# Publishes a Skipper release in the team archive (releases/latest.json + the .dmg), where the
# apps up to 1.46 look for updates: from 1.47 the app updates itself from the GitHub releases,
# so this is needed only to bring the colleagues still on 1.46 or earlier to 1.47.
#
#   scripts/publish-team.sh v1.47.0            the .dmg of the GitHub release (needs gh)
#   scripts/publish-team.sh v1.47.0 file.dmg   a .dmg built here (scripts/release-mac.sh --team)
#
# Destination: SKIPPER_RELEASE_HOST (SSH destination, e.g. deploy@team-server) and
# SKIPPER_RELEASE_DIR (archive folder, relative to the remote home, e.g. skipper-shared), from
# the environment or from .env.apple. No defaults. The older CONNECTOR_TEAM_SSH /
# CONNECTOR_TEAM_DIR are still read as a fallback.
set -euo pipefail

cd "$(dirname "$0")/.."
red() { printf '\033[31m%s\033[0m\n' "$*"; }
step() { printf '\n\033[1;34m▸ %s\033[0m\n' "$*"; }
fail() { red "✗ $*"; exit 1; }

TAG=${1:-}
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "uso: scripts/publish-team.sh vX.Y.Z [file.dmg]"
VERSION=${TAG#v}

if [[ -f .env.apple ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env.apple
  set +a
fi
TEAM_SSH=${SKIPPER_RELEASE_HOST:-${CONNECTOR_TEAM_SSH:-}}
TEAM_DIR=${SKIPPER_RELEASE_DIR:-${CONNECTOR_TEAM_DIR:-}}
TEAM_DIR=${TEAM_DIR#\~/} # relative to the remote home: the remote commands quote it, so ~ would not expand
[[ -n "$TEAM_SSH" && -n "$TEAM_DIR" ]] || fail "servono SKIPPER_RELEASE_HOST (es. deploy@team-server) e SKIPPER_RELEASE_DIR (es. skipper-shared), nell'ambiente o in .env.apple: vedi .env.apple.example"

# The apps up to 1.46 accept only files named Skipper-…dmg (or Connector-…dmg).
NAME="Skipper-$VERSION-macOS.dmg"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
if [[ -n "${2:-}" ]]; then
  cp "$2" "$WORK/$NAME"
else
  step "Download della release $TAG da GitHub"
  command -v gh >/dev/null || fail "serve gh (brew install gh, poi gh auth login)"
  gh release download "$TAG" --pattern '*.dmg' --dir "$WORK/gh"
  DMGS=("$WORK"/gh/*.dmg)
  [[ ${#DMGS[@]} == 1 ]] || fail "la release $TAG ha ${#DMGS[@]} file .dmg, ne serve uno"
  mv "${DMGS[0]}" "$WORK/$NAME"
fi

step "Pubblicazione nell'archivio del team ($TEAM_SSH:$TEAM_DIR/releases)"
node scripts/release-manifest.mjs "$VERSION" "$WORK/$NAME" > "$WORK/latest.json"
# shellcheck disable=SC2029
ssh "$TEAM_SSH" "mkdir -p '$TEAM_DIR/releases'"
scp -q "$WORK/$NAME" "$TEAM_SSH:$TEAM_DIR/releases/.$NAME.tmp"
# dmg first, then the manifest that points at it; keep the last 3 dmg.
# shellcheck disable=SC2029
ssh "$TEAM_SSH" "cd '$TEAM_DIR/releases' && mv -f '.$NAME.tmp' '$NAME' && cat > .latest.json.tmp && mv -f .latest.json.tmp latest.json && ls -t Connector-*-macOS.dmg Skipper-*-macOS.dmg 2>/dev/null | tail -n +4 | xargs -r rm -f" < "$WORK/latest.json"
echo "✓ le app fino alla 1.46 segnaleranno la v$VERSION"
