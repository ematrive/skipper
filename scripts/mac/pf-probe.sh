#!/bin/sh
# Prova di pf per i «Blocchi» di Connector (Questo Mac > Connessioni). Non cambia niente in modo
# permanente: carica una regola di prova in un'anchor separata, blocca per qualche secondo
# example.com sulla porta 443, poi toglie tutto e riporta pf com'era (anche se lo interrompi).
#
# Uso (dalla cartella del repository):
#   sudo sh scripts/mac/pf-probe.sh > ~/Desktop/pf-probe.txt 2>&1
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
A=com.apple/250.ConnectorProbe
TOKEN=
D=

cleanup() {
  echo "## pulizia"
  pfctl -a "$A" -F all 2>&1 | grep -v ALTQ
  if [ -n "$TOKEN" ]; then pfctl -X "$TOKEN" 2>&1 | grep -v ALTQ; fi
  [ -n "$D" ] && rm -rf "$D"
  echo "## stato finale"
  pfctl -s info 2>&1 | grep Status
}

if [ "$(id -u)" != 0 ]; then
  echo "Va lanciato con sudo: sudo sh scripts/mac/pf-probe.sh > ~/Desktop/pf-probe.txt 2>&1"
  exit 1
fi
trap cleanup EXIT
trap 'exit 1' INT TERM
D=$(mktemp -d /var/root/connector-probe.XXXXXX) || exit 1

echo "## sistema"
sw_vers
echo "## stato iniziale"
pfctl -s info 2>&1 | grep Status
pfctl -sA 2>&1 | grep -v ALTQ

echo "## sintassi: le forme di regola che Connector genera"
cat > "$D/sample.rules" <<'EOF'
# Connector: regole generate dall'app (Questo Mac > Connessioni > Blocchi), non modificare
block return out quick on ! lo0 from any to 203.0.113.7
block return out quick on ! lo0 proto tcp from any to { 203.0.113.8 2001:db8::8 } port 443
block return out quick on ! lo0 proto udp from any to 198.51.100.0/24 port 5000:5100
block drop in quick on ! lo0 proto udp from 198.51.100.0/24 to any port 5000:5100
block drop in quick on ! lo0 proto { tcp udp } from any to any port 8080
block drop in quick on ! lo0 from 2001:db8:1::/48 to any
EOF
OUT=$(pfctl -a "$A" -n -v -f "$D/sample.rules" 2>&1)
RC=$?
echo "$OUT" | grep -v ALTQ
echo "pfctl exit=$RC"

echo "## prova di blocco: example.com, porta 443"
IP=$(dig +short example.com A | grep -E '^[0-9.]+$' | head -1)
echo "ip=$IP"
curl -s -o /dev/null -m 8 --resolve "example.com:443:$IP" -w 'prima: http %{http_code} in %{time_total}s\n' https://example.com/
echo "curl exit=$?"
echo "block return out quick on ! lo0 proto tcp from any to $IP port 443" > "$D/probe.rules"
OUT=$(pfctl -a "$A" -f "$D/probe.rules" 2>&1)
RC=$?
echo "$OUT" | grep -v ALTQ
echo "caricamento exit=$RC"
OUT=$(pfctl -E 2>&1)
echo "$OUT" | grep -v ALTQ
TOKEN=$(echo "$OUT" | sed -n 's/^Token : //p')
echo "token=$TOKEN"
pfctl -s info 2>&1 | grep Status
curl -s -o /dev/null -m 8 --resolve "example.com:443:$IP" -w 'durante: http %{http_code} in %{time_total}s\n' https://example.com/
echo "curl exit=$?"
echo "## contatori dell'anchor (Evaluations/Packets > 0 = l'anchor viene valutata)"
pfctl -a "$A" -v -s rules 2>&1 | grep -v ALTQ

echo "## firewall delle applicazioni"
/usr/libexec/ApplicationFirewall/socketfilterfw --getglobalstate
/usr/libexec/ApplicationFirewall/socketfilterfw --listapps 2>&1 | head -20
echo "## cartella di Connector"
ls -ld "/Library/Application Support/Connector" 2>&1
