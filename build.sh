#!/usr/bin/env sh
set -e
cd "$(dirname "$0")"

cargo build --release

if [ -f .omarproxy.pid ]; then
    pid=$(cat .omarproxy.pid)
    if kill -0 "$pid" 2>/dev/null && ps -p "$pid" -o args= | grep -q omarproxy; then
        kill "$pid"
        while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
    fi
fi

export OMAR_LISTEN="${OMAR_LISTEN:-0.0.0.0:25565}"
echo "OmarProxy: $OMAR_LISTEN"
echo $$ > .omarproxy.pid
exec ./target/release/omarproxy
