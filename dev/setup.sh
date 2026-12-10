#!/usr/bin/env bash
# Generates the dev SSH key and starts the test environment.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p ssh
if [ ! -f ssh/id_ed25519 ]; then
  ssh-keygen -t ed25519 -N '' -C connector-dev -f ssh/id_ed25519 >/dev/null
fi
cp ssh/id_ed25519.pub ssh/authorized_keys
chmod 644 ssh/authorized_keys
docker compose up -d --build --wait
echo "SSH: dev@127.0.0.1:2222  key: $(pwd)/ssh/id_ed25519"
echo "From sshd: mysql:3306 (sinlog/sinlogpw), postgres:5432 (sinlog/sinlogpw), redis:6379 (pw redispw)"
echo "Optional (docker compose --profile extra up -d --wait sshd mssql): mssql:1433 (sa/Connector-Dev1, also 127.0.0.1:14330), oracle:1521/XEPDB1 (conn/ConnectorDev1, also 127.0.0.1:15210)"
echo "Node-RED (docker compose --profile extra up -d --wait sshd nodered nodered-auth): nodered:1880 (no login), nodered-auth:1880 (admin/connector-dev)"
