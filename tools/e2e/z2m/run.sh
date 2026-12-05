#!/usr/bin/env bash
# End-to-end check of the bulb in a real Zigbee2MQTT: the bulb image runs in
# the emulator behind the deCONZ bridge (emulator/rs/scenarios/examples/
# deconz_bridge.rs, a ConBee II over TCP), Zigbee2MQTT (official image, its
# own deconz driver) and Mosquitto run in Docker, check.mjs pairs the bulb
# over MQTT and goes through every expose. Two runs, each with a fresh bulb
# and a fresh Zigbee2MQTT: "plain" (no converter: the generated definition)
# and "converter" (z2m/outglow.mjs installed over MQTT, as z2m/README.md says).
#
#   tools/e2e/z2m/run.sh [plain|converter ...] [--keep]
#
# Environment (defaults): IMAGE (target/tc32/bulb-tc32.bin), WORK
# (${TMPDIR:-/tmp}/outglow-z2m-e2e), BRIDGE_PORT (20010), MQTT_PORT (1890),
# FRONTEND_PORT (8090), NAME (outglow-z2m-e2e, the prefix of the containers),
# Z2M_IMAGE, MQTT_IMAGE (pinned below), NO_BUILD=1 (use
# the bridge as built). --keep leaves the last run's containers and bridge up.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
Z2M_IMAGE=${Z2M_IMAGE:-koenkk/zigbee2mqtt:2.14.4@sha256:c8148d9f81561af71078b4d74515911748366c32ca6e8a722923b6d2e53ec76a}
MQTT_IMAGE=${MQTT_IMAGE:-eclipse-mosquitto:2@sha256:fa12172a051310efe5bcb7a6a11b77bd5faacb82cbacd7742aa758bf024fd8e4}
IMAGE=$(realpath "${IMAGE:-$ROOT/target/tc32/bulb-tc32.bin}")
WORK=${WORK:-${TMPDIR:-/tmp}/outglow-z2m-e2e}
BRIDGE_PORT=${BRIDGE_PORT:-20010}
MQTT_PORT=${MQTT_PORT:-1890}
FRONTEND_PORT=${FRONTEND_PORT:-8090}
BASE=z2m-e2e
NAME=${NAME:-outglow-z2m-e2e}

RUNS=()
KEEP=0
for a in "$@"; do
    case $a in
        plain | converter) RUNS+=("$a") ;;
        --keep) KEEP=1 ;;
        *) echo "usage: $0 [plain|converter ...] [--keep]" >&2; exit 2 ;;
    esac
done
[ ${#RUNS[@]} -gt 0 ] || RUNS=(plain converter)

for p in "$BRIDGE_PORT" "$MQTT_PORT" "$FRONTEND_PORT"; do
    if ss -ltnH "sport = :$p" | grep -q .; then
        echo "port $p is in use (BRIDGE_PORT, MQTT_PORT, FRONTEND_PORT choose others)" >&2
        exit 2
    fi
done
[ -f "$IMAGE" ] || { echo "no bulb image $IMAGE (cargo xtask build)" >&2; exit 2; }

BRIDGE=$ROOT/emulator/rs/target/release/examples/deconz_bridge
MODEL=$ROOT/emulator/rs/target/release/examples/device_model
if [ "${NO_BUILD:-0}" != 1 ]; then
    (cd "$ROOT/emulator/rs" && cargo build --release -q -p scenarios --example deconz_bridge --example device_model)
fi

docker image inspect "$Z2M_IMAGE" >/dev/null 2>&1 || docker pull -q "$Z2M_IMAGE" >/dev/null
docker image inspect "$MQTT_IMAGE" >/dev/null 2>&1 || docker pull -q "$MQTT_IMAGE" >/dev/null

mkdir -p "$WORK"
WORK=$(realpath "$WORK")
BRIDGE_PID=

stop_run() {
    docker rm -f "$NAME-z2m" >/dev/null 2>&1 || true
    if [ -n "$BRIDGE_PID" ]; then
        kill "$BRIDGE_PID" 2>/dev/null || true
        wait "$BRIDGE_PID" 2>/dev/null || true
        BRIDGE_PID=
    fi
}
cleanup() {
    [ "$KEEP" = 1 ] && { echo "kept: containers $NAME-z2m, $NAME-mqtt; bridge pid $BRIDGE_PID"; return; }
    stop_run
    docker rm -f "$NAME-mqtt" >/dev/null 2>&1 || true
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# the oracle for the names: the bulb's own device model (Description attributes and so on)
"$MODEL" "rust=$IMAGE" >"$WORK/model.json"

# the broker, shared by the runs
mkdir -p "$WORK/mqtt"
printf 'listener %s 127.0.0.1\nallow_anonymous true\npersistence false\n' "$MQTT_PORT" >"$WORK/mqtt/mosquitto.conf"
docker rm -f "$NAME-mqtt" >/dev/null 2>&1 || true
docker run -d --name "$NAME-mqtt" --network host \
    -v "$WORK/mqtt/mosquitto.conf:/mosquitto/config/mosquitto.conf:ro" "$MQTT_IMAGE" >/dev/null

status=0
for run in "${RUNS[@]}"; do
    dir=$WORK/$run
    rm -rf "$dir"
    mkdir -p "$dir/data"
    # a fixed network, so that runs are alike
    cat >"$dir/data/configuration.yaml" <<EOF
version: 5
homeassistant:
  enabled: false
frontend:
  enabled: true
  host: 127.0.0.1
  port: $FRONTEND_PORT
mqtt:
  base_topic: $BASE
  server: mqtt://127.0.0.1:$MQTT_PORT
serial:
  port: tcp://127.0.0.1:$BRIDGE_PORT
  adapter: deconz
advanced:
  log_level: debug
  log_output: [file]
  channel: 11
  pan_id: 0x1a62
  ext_pan_id: [0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd]
  network_key: [1, 3, 5, 7, 9, 11, 13, 15, 0, 2, 4, 6, 8, 10, 12, 13]
  enable_external_js: true
EOF
    echo "== $run: bridge on tcp/$BRIDGE_PORT, Zigbee2MQTT $Z2M_IMAGE, work dir $dir"
    # a fresh bulb (the bridge keeps its state in memory)
    (cd "$ROOT" && exec "$BRIDGE" "$IMAGE" "$BRIDGE_PORT") >"$dir/bridge.log" 2>&1 &
    BRIDGE_PID=$!
    for _ in $(seq 50); do ss -ltnH "sport = :$BRIDGE_PORT" | grep -q . && break; sleep 0.1; done
    docker run -d --name "$NAME-z2m" --network host --user "$(id -u):$(id -g)" -e TZ=UTC \
        -v "$dir/data:/app/data" "$Z2M_IMAGE" >/dev/null
    rc=0
    docker run --rm --name "$NAME-check" --network host --user "$(id -u):$(id -g)" -w /app \
        -e MQTT_URL="mqtt://127.0.0.1:$MQTT_PORT" -e BASE=$BASE \
        -e BRIDGE_LOG=/work/bridge.log -e MODEL_JSON=/model.json -e CONVERTER=/outglow.mjs -e OUT=/work \
        -v "$dir:/work" -v "$WORK/model.json:/model.json:ro" -v "$ROOT/z2m/outglow.mjs:/outglow.mjs:ro" \
        -v "$HERE/check.mjs:/e2e/check.mjs:ro" \
        --entrypoint node "$Z2M_IMAGE" /e2e/check.mjs "$run" 2>&1 | tee "$dir/report.txt" || rc=$?
    [ "$rc" = 0 ] || status=1
    docker logs "$NAME-z2m" >"$dir/z2m-console.log" 2>&1 || true
    echo "== $run: $([ $rc = 0 ] && echo PASSED || echo FAILED); report $dir/report.txt, bridge log $dir/bridge.log, Zigbee2MQTT log $dir/data/log/"
    if [ "$KEEP" = 1 ] && [ "$run" = "${RUNS[-1]}" ]; then break; fi
    stop_run
done
exit $status
