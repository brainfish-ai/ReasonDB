#!/bin/bash
set -euo pipefail

# ── Install Docker ────────────────────────────────────────────────────────────
apt-get update -y
apt-get install -y ca-certificates curl gnupg lsb-release

install -m 0755 -d /etc/apt/keyrings
curl -fsSL https://download.docker.com/linux/debian/gpg \
  | gpg --dearmor -o /etc/apt/keyrings/docker.gpg
chmod a+r /etc/apt/keyrings/docker.gpg

echo \
  "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.gpg] \
  https://download.docker.com/linux/debian $(lsb_release -cs) stable" \
  > /etc/apt/sources.list.d/docker.list

apt-get update -y
apt-get install -y docker-ce docker-ce-cli containerd.io
systemctl enable --now docker

# ── Format and mount the persistent data disk ─────────────────────────────────
# GCE attaches additional disks as /dev/disk/by-id/google-<device-name>
DATA_DISK="/dev/disk/by-id/google-reasondb-data"

for i in $(seq 1 12); do
  [ -b "$DATA_DISK" ] && break
  sleep 5
done

if ! blkid "$DATA_DISK" | grep -q ext4; then
  mkfs.ext4 "$DATA_DISK"
fi

mkdir -p /data
mount "$DATA_DISK" /data

BLKID=$(blkid -s UUID -o value "$DATA_DISK")
echo "UUID=$BLKID /data ext4 defaults,nofail 0 2" >> /etc/fstab

# ── Start ReasonDB ────────────────────────────────────────────────────────────
# Write secrets to a root-only env file instead of docker CLI argv.
# For internet-facing traffic, terminate TLS 1.3 with hybrid PQ key exchange
# (X25519MLKEM768) and HSTS via Caddy, Nginx + OpenSSL 3.5, or Cloudflare.
umask 077
cat > /etc/reasondb.env <<'__REASONDB_ENV__'
REASONDB_HOST=0.0.0.0
REASONDB_PORT=4444
REASONDB_PATH=/data/reasondb.redb
REASONDB_LLM_PROVIDER=${llm_provider}
REASONDB_LLM_API_KEY=${llm_api_key}
REASONDB_MODEL=${llm_model}
REASONDB_LLM_BASE_URL=${llm_base_url}
REASONDB_RATE_LIMIT_RPM=300
REASONDB_RATE_LIMIT_RPH=5000
REASONDB_RATE_LIMIT_BURST=30
REASONDB_WORKER_COUNT=4
REASONDB_AUTH_ENABLED=${auth_enabled}
REASONDB_MASTER_KEY=${master_key}
__REASONDB_ENV__
chmod 600 /etc/reasondb.env

docker pull '${reasondb_image}'

docker run -d \
  --name reasondb \
  --restart unless-stopped \
  -p 4444:4444 \
  -v /data:/data \
  --env-file /etc/reasondb.env \
  '${reasondb_image}'
