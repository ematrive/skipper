#!/bin/bash
# Dati di prova per InfluxDB (dev): oeeDataPoint e piecesDeclaration come li scrive Node-RED
# di SinLog (tag sezione, tipologia, macchina), un punto ogni 5 minuti sugli ultimi 3 giorni,
# più un campo stringa (nota) e un bucket vuoto. Eseguito una volta da influxdb al primo avvio.
set -euo pipefail
now=$(date +%s)
from=$((now - 3 * 86400))
file=/tmp/seed.lp
: > "$file"
for t in $(seq "$from" 300 "$now"); do
  i=$(( (t - from) / 300 ))
  for m in M1 M2 M3; do
    case $m in M1) sez=presse; base=80;; M2) sez=presse; base=65;; M3) sez=torni; base=90;; esac
    oee=$(( base + (i * 7 + ${#m} * 13 + ${m:1} * 5) % 15 - 7 ))
    pezzi=$(( i * (${m:1} + 1) ))
    echo "oeeDataPoint,sezione=$sez,tipologia=rpm,macchina=$m oee=$oee.5,oee_availability=0.9$(( i % 10 )),pezzi_tot=${pezzi}i $t" >> "$file"
  done
  if (( i % 12 == 0 )); then
    echo "piecesDeclaration,sezione=presse,tipologia=rpm,macchina=M1,lotto=L$(( i / 100 )),articolo=ABC\\ 1 pezzi_tot=$(( i * 3 ))i,pezzi_scarto=$(( i % 7 ))i,nota=\"turno \\\"A\\\", ok\" $t" >> "$file"
  fi
done
influx write --bucket sinlog --precision s --file "$file"
influx bucket create --name archivio --retention 0
