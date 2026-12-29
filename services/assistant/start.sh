#!/bin/bash
# Starts the programs of the image. When one stops, all stop, and Docker starts the container again.
set -e
if [ "${#ASSISTANT_KEY}" -lt 32 ]; then
  echo "Set ASSISTANT_KEY to a random text of 32 characters or more: everyone who knows it can use this GPU." >&2
  exit 1
fi
if [ "$(id -u)" = 0 ]; then
  # A disk from a cloud provider belongs to root. Make room on it, then go on as an ordinary user.
  mkdir -p /models/weights /models/huggingface /models/caddy
  chown app /models /models/weights /models/huggingface /models/caddy /data
  export HOME=/home/app
  exec setpriv --reuid=app --regid=app --init-groups bash "$0"
fi
cd /app/services/assistant
python laptop/fetch_server.py
python /app/ml/semantic/serve.py &
(cd /app/services/search && SERVER_ADDRESS=127.0.0.1 APP_SEMANTIC_URL=http://127.0.0.1:8091 exec ./server) &
python laptop/search_server.py &
caddy run --config /app/services/assistant/Caddyfile &
wait -n
exit 1
