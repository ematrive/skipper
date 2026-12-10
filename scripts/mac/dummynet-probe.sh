#!/bin/sh
# Prova della limitazione di banda (dummynet) per Connector. Non cambia niente in modo permanente:
# crea due limiti di prova (download 2 Mbit/s, upload 1 Mbit/s) solo verso speed.cloudflare.com,
# misura la velocità prima e durante, poi toglie tutto e riporta pf com'era (anche se lo
# interrompi). Scarica circa 6 MB e ne invia circa 2 MB a speed.cloudflare.com.
#
# Uso (dalla cartella del repository):
#   sudo sh scripts/mac/dummynet-probe.sh > ~/Desktop/dummynet-probe.txt 2>&1
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
A=com.apple/250.ConnectorProbe
P_DOWN=51001
P_UP=51002
TOKEN=
D=

cleanup() {
  echo "## pulizia"
  pfctl -a "$A" -F all 2>&1 | grep -v ALTQ
  dnctl pipe delete "$P_DOWN" 2>&1
  dnctl pipe delete "$P_UP" 2>&1
  if [ -n "$TOKEN" ]; then pfctl -X "$TOKEN" 2>&1 | grep -v ALTQ; fi
  [ -n "$D" ] && rm -rf "$D"
  echo "## stato finale"
  pfctl -s info 2>&1 | grep Status
  dnctl list 2>&1 | head -5
}

if [ "$(id -u)" != 0 ]; then
  echo "Va lanciato con sudo: sudo sh scripts/mac/dummynet-probe.sh > ~/Desktop/dummynet-probe.txt 2>&1"
  exit 1
fi
trap cleanup EXIT
trap 'exit 1' INT TERM
D=$(mktemp -d /var/root/connector-probe.XXXXXX) || exit 1

H=speed.cloudflare.com
IP=$(dig +short "$H" A | grep -E '^[0-9.]+$' | head -1)
down() { curl -s -o /dev/null -m 40 --resolve "$H:443:$IP" -w "download: %{speed_download} B/s, %{size_download} byte in %{time_total}s\n" "https://$H/__down?bytes=3000000"; echo "curl exit=$?"; }
up() { head -c 1000000 /dev/zero | curl -s -o /dev/null -m 40 --resolve "$H:443:$IP" -X POST --data-binary @- -w "upload: %{speed_upload} B/s, %{size_upload} byte in %{time_total}s\n" "https://$H/__up"; echo "curl exit=$?"; }

echo "## sistema"
sw_vers
echo "## stato iniziale"
pfctl -s info 2>&1 | grep Status
echo "dummynet:"
pfctl -s dummynet 2>&1 | grep -v ALTQ
echo "pipe esistenti:"
dnctl list 2>&1 | head -10

echo "## sintassi: le forme di regola che Connector genererebbe"
cat > "$D/sample.rules" <<'EOF'
dummynet in quick on ! lo0 proto tcp from 203.0.113.7 to any pipe 51001
dummynet out quick on ! lo0 proto tcp from any to 203.0.113.7 pipe 51002
dummynet in quick on ! lo0 proto { tcp udp } from 198.51.100.0/24 port 443 to any pipe 51001
dummynet out quick on ! lo0 from any to { 203.0.113.8 2001:db8::8 } pipe 51002
dummynet in quick on ! lo0 proto tcp from any to any port 8080 pipe 51001
block return out quick on ! lo0 from any to 203.0.113.9
EOF
OUT=$(pfctl -a "$A" -n -v -f "$D/sample.rules" 2>&1)
RC=$?
echo "$OUT" | grep -v ALTQ
echo "pfctl exit=$RC"

echo "## velocità senza limiti ($H = $IP)"
down
up

echo "## limiti: download 2 Mbit/s, upload 1 Mbit/s"
dnctl pipe "$P_DOWN" config bw 2Mbit/s
echo "pipe download exit=$?"
dnctl pipe "$P_UP" config bw 1Mbit/s
echo "pipe upload exit=$?"
cat > "$D/probe.rules" <<EOF
dummynet in quick on ! lo0 proto tcp from $IP to any pipe $P_DOWN
dummynet out quick on ! lo0 proto tcp from any to $IP pipe $P_UP
EOF
OUT=$(pfctl -a "$A" -f "$D/probe.rules" 2>&1)
RC=$?
echo "$OUT" | grep -v ALTQ
echo "caricamento exit=$RC"
OUT=$(pfctl -E 2>&1)
echo "$OUT" | grep -v ALTQ
TOKEN=$(echo "$OUT" | sed -n 's/^Token : //p')
echo "token=$TOKEN"

echo "## velocità con i limiti (attese: download ~250000 B/s, upload ~125000 B/s)"
down
up

echo "## contatori"
pfctl -a "$A" -v -s dummynet 2>&1 | grep -v ALTQ
dnctl show pipe "$P_DOWN" 2>&1 | head -5
dnctl show pipe "$P_UP" 2>&1 | head -5
