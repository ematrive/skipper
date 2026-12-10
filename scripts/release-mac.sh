#!/usr/bin/env bash
# Builds the macOS release of Skipper on this Mac: universal .app + .dmg (Apple Silicon and
# Intel), signed with the certificate in .env.apple (see .env.apple.example), otherwise ad-hoc.
# The published releases are built by the CI instead (.github/workflows/release.yml, at the push
# of a tag vX.Y.Z): this is for trying a build locally.
#
#   pnpm release:mac            build into release/
#   pnpm release:mac --team     build and publish it in the team archive (scripts/publish-team.sh),
#                               where the apps up to 1.46 look for updates
#
# Details: docs/tecnico/rilascio-macos.md
set -euo pipefail

cd "$(dirname "$0")/.."
TEAM=0
for a in "$@"; do
  case "$a" in
    --team) TEAM=1 ;;
    *) echo "opzione sconosciuta: $a" >&2; exit 1 ;;
  esac
done
red() { printf '\033[31m%s\033[0m\n' "$*"; }
step() { printf '\n\033[1;34m▸ %s\033[0m\n' "$*"; }
fail() { red "✗ $*"; exit 1; }

[[ "$(uname -s)" == "Darwin" ]] || fail "va eseguito su macOS"

VERSION=$(node -p "require('./package.json').version")
TAG="v$VERSION"
step "Skipper $VERSION"

# --- the release must match a clean, tagged commit
if [[ -n "$(git status --porcelain --untracked-files=no)" && "${ALLOW_DIRTY:-0}" != 1 ]]; then
  fail "ci sono modifiche non committate (ALLOW_DIRTY=1 per ignorare)"
fi
if [[ "$(git describe --exact-match --tags HEAD 2>/dev/null || true)" != "$TAG" ]]; then
  [[ "${ALLOW_UNTAGGED:-0}" == 1 ]] || fail "il commit corrente non ha il tag $TAG (git pull --tags, oppure ALLOW_UNTAGGED=1 per una build di prova)"
  red "! build di prova: il commit non ha il tag $TAG"
fi

step "Dipendenze e controlli"
pnpm install --frozen-lockfile
pnpm docs:check
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null

# --- signing: Developer ID + notarization if configured, ad-hoc otherwise
if [[ -f .env.apple ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env.apple
  set +a
fi

SIGNED=0
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" && "${APPLE_SIGNING_IDENTITY}" != "-" ]]; then
  SIGNED=1
  echo "Firma: $APPLE_SIGNING_IDENTITY"
  # Developer ID or a self-signed «Firma del codice» certificate: it must be in the keychain and trusted.
  # Into a variable first: `grep -q` in a pipe under pipefail can kill `security` with SIGPIPE.
  IDENTITIES=$(security find-identity -v -p codesigning || true)
  grep -qF "\"$APPLE_SIGNING_IDENTITY\"" <<<"$IDENTITIES" \
    || fail "certificato «$APPLE_SIGNING_IDENTITY» non trovato tra le identità di firma valide (security find-identity -v -p codesigning): vedi docs/tecnico/rilascio-macos.md"
  if [[ -n "${APPLE_ID:-}" && -n "${APPLE_PASSWORD:-}" && -n "${APPLE_TEAM_ID:-}" ]] || [[ -n "${APPLE_API_KEY:-}" && -n "${APPLE_API_ISSUER:-}" && -n "${APPLE_API_KEY_PATH:-}" ]]; then
    echo "Notarizzazione: sì"
  else
    red "! credenziali di notarizzazione mancanti: l'app sarà firmata ma non notarizzata"
  fi
else
  export APPLE_SIGNING_IDENTITY="-"
  red "! nessun certificato Developer ID: firma ad-hoc. I colleghi dovranno sbloccare l'app al primo avvio (vedi il manuale, «Installare Skipper»)."
  red "! con la firma ad-hoc macOS richiederà di nuovo l'accesso a Documenti, Scrivania e Download dopo l'aggiornamento: usa un certificato self-signed (docs/tecnico/rilascio-macos.md)."
fi

# --- Google client of «Da Gmail…» (built into the app; kept out of the repo, see .env.google.example)
if [[ -f .env.google ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env.google
  set +a
fi
if [[ -n "${CONNECTOR_GOOGLE_CLIENT_ID:-}" && -n "${CONNECTOR_GOOGLE_CLIENT_SECRET:-}" ]]; then
  echo "Client Google: incluso"
else
  red "! .env.google mancante: «Da Gmail…» richiederà il client OAuth in Impostazioni → Google"
fi

step "Build universale (Apple Silicon + Intel)"
pnpm tauri build --target universal-apple-darwin

BUNDLE=src-tauri/target/universal-apple-darwin/release/bundle
APP="$BUNDLE/macos/Skipper.app"
DMG=$(ls -t "$BUNDLE"/dmg/*.dmg | head -1)
[[ -d "$APP" && -f "$DMG" ]] || fail "pacchetto non trovato in $BUNDLE"

step "Verifiche"
EXE=$(/usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" "$APP/Contents/Info.plist")
ARCHS=$(lipo -archs "$APP/Contents/MacOS/$EXE")
[[ "$ARCHS" == *arm64* && "$ARCHS" == *x86_64* ]] || fail "l'eseguibile non è universale ($ARCHS)"
echo "architetture: $ARCHS"
codesign --verify --deep --strict "$APP" && echo "firma valida"
if [[ $SIGNED == 1 ]]; then
  spctl --assess --type execute -vv "$APP" || red "! Gatekeeper non accetta ancora l'app (notarizzazione mancante o in corso?)"
fi
hdiutil verify "$DMG" >/dev/null && echo "dmg integro"

# The app is called Skipper (it was Connector). Copies up to 1.26 accept only updates named
# Connector-…dmg; from 1.27 they accept both. Published as Connector-…dmg up to 1.32.1.
DMG_PREFIX=Skipper
mkdir -p release
NAME="$DMG_PREFIX-$VERSION-macOS.dmg"
OUT="release/$NAME"
cp "$DMG" "$OUT"
(cd release && shasum -a 256 "$NAME" > "$NAME.sha256")
echo "✓ $OUT ($(du -h "$OUT" | cut -f1))"

if [[ $TEAM == 1 ]]; then
  scripts/publish-team.sh "$TAG" "$OUT"
fi
