#!/usr/bin/env bash
# Linux amd64. Diagnostic builds and model data never share a writable mount.
set -euo pipefail
if [[ ${1:-} == --help || ${1:-} == -h ]]; then
  cat <<'HELP'
Usage: tests/scripts/qualify-ollama-cancellation.sh
Run isolated CPU cancellation checks. Requires Docker, curl, tar, patch,
the pinned runtime and K0_VOLUME with Qwen3 1.7B. Set K2_IMAGE to include
the model service probe. No arguments. Exit 2 on usage errors.
HELP
  exit 0
fi
if [[ $# != 0 ]]; then
  echo 'Unexpected arguments. See --help.' >&2
  exit 2
fi
here=$(cd "$(dirname "$0")/ollama-k0" && pwd)
revision=5994e8e8fdaca3815d5a49f27d3fab33ac9ef51f
runtime=ollama/ollama:0.11.10@sha256:a5409cb903d30f9cd67e9f430dd336ddc9274e16fd78f75b675c42065991b4fd
builder=golang:1.24-bookworm@sha256:1a6d4452c65dea36aac2e2d606b01b4a029ec90cc1ae53890540ce6173ea77ac
volume=${K0_VOLUME:-cg-local-model_model_artifacts}
[[ $volume =~ ^[a-zA-Z0-9][a-zA-Z0-9_.-]*$ ]]
docker volume inspect "$volume" >/dev/null
docker image inspect "$runtime" >/dev/null

work=$(mktemp -d /tmp/cg-k0.XXXXXXXX)
trap '[[ $work == /tmp/cg-k0.???????? ]] && rm -rf -- "$work"' EXIT
cd "$work"
curl -fsSL --max-time 120 "https://codeload.github.com/ollama/ollama/tar.gz/$revision" -o source.tar.gz
echo '884dc7aec262aacaffcc29adac4e91c4fbc96a77955f3b9c2489ac7b9313c62e  source.tar.gz' | sha256sum -c -
tar -xzf source.tar.gz --strip-components=1
tr -d '\r' < "$here/trace.patch" | patch --batch --fuzz=0 -p1
echo 'e33d379aec164a1f983bb7252119dacd2ee38d1519b3e43d17eddb645914070b  runner/llamarunner/runner.go' | sha256sum -c -
mkdir k0
cp "$here/main.go" k0/
docker run --rm --user "$(id -u):$(id -g)" -v "$work:/src" -w /src \
  -e HOME=/src/.home -e GOPATH=/src/.go -e GOMAXPROCS=8 -e GOFLAGS=-modcacherw \
  "$builder" sh -ec '
    go build -trimpath -buildmode=pie -ldflags "-s -w -X github.com/ollama/ollama/version.Version=0.11.10" -o /src/ollama .
    go build -trimpath -o /src/probe ./k0
    go mod verify
  '
echo "source=$revision runtime=$runtime builder=$builder"
sha256sum ollama probe k0/main.go runner/llamarunner/runner.go
date -u +%FT%TZ
docker run --rm --pull=never --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --pids-limit 180 --memory 8g --cpus 4 \
  --tmpfs /tmp:rw,size=256m --tmpfs /root/.ollama:rw,size=8m \
  --mount "type=volume,source=$volume,target=/models,volume-subpath=models,readonly,volume-nocopy" \
  --mount "type=bind,source=$work/ollama,target=/bin/ollama,readonly" \
  --mount "type=bind,source=$work/probe,target=/probe,readonly" \
  -e OLLAMA_MODELS=/models -e OLLAMA_NOPRUNE=1 -e OLLAMA_HOST=127.0.0.1:11434 \
  -e OLLAMA_NUM_PARALLEL=1 -e OLLAMA_MAX_LOADED_MODELS=1 -e OLLAMA_DEBUG=1 \
  --entrypoint /bin/bash "$runtime" -euo pipefail -c '
    manifest=/models/manifests/registry.ollama.ai/library/qwen3/1.7b
    echo "8f68893c685c3ddff2aa3fffce2aa60a30bb2da65ca488b61fff134a4d1730e7  $manifest" | sha256sum -c -
    grep -oE "sha256:[0-9a-f]{64}" "$manifest" | while read -r digest; do
      hash=${digest#sha256:}
      echo "$hash  /models/blobs/sha256-$hash" | sha256sum -c -
    done
    /bin/ollama serve >/tmp/server.log 2>&1 &
    timeout 240 /probe | tee /tmp/results
    pid=$(sed -n "s/^verified_pid=\\([0-9]*\\) sequences=12$/\\1/p" /tmp/results)
    test -n "$pid"
    grep "finished setting up" /tmp/server.log | grep -F "runner.inference=cpu " | grep -F "runner.parallel=1 " | grep -F "runner.pid=$pid "
  '
date -u +%FT%TZ
echo "K0 PASS (instrumented CPU runner)"

# Optional second pass through the service. Only share loopback and the
# diagnostic events with the test client. No host ports or registry mounts.
if [[ -n ${K2_IMAGE:-} ]]; then
  service=$(docker image inspect "$K2_IMAGE" --format '{{.Id}}')
  echo "K2 image=$service"
  # Match runner UID without granting DAC_OVERRIDE or making the trace public.
  mkdir -m 733 "$work/trace"
  docker run --rm --pull=never --network none --read-only --cap-drop ALL \
    --mount "type=bind,source=$work/trace,target=/trace" \
    --entrypoint /bin/bash "$runtime" -ec 'umask 077; touch /trace/events'
  id=$(docker run -d --rm --pull=never --network none --read-only --cap-drop ALL \
    --security-opt no-new-privileges --pids-limit 180 --memory 8g --cpus 4 \
    --tmpfs /tmp:rw,size=256m --tmpfs /root/.ollama:rw,size=8m \
    --mount "type=volume,source=$volume,target=/models,volume-subpath=models,readonly,volume-nocopy" \
    --mount "type=bind,source=$work/ollama,target=/bin/ollama,readonly" \
    --mount "type=bind,source=$work/trace/events,target=/tmp/k0.events" \
    -e OLLAMA_MODELS=/models -e OLLAMA_NOPRUNE=1 -e OLLAMA_HOST=127.0.0.1:11434 \
    -e OLLAMA_NUM_PARALLEL=1 -e OLLAMA_MAX_LOADED_MODELS=1 -e OLLAMA_DEBUG=1 "$runtime" serve)
  trap 'docker stop -t 3 "$id" >/dev/null || true; [[ $work == /tmp/cg-k0.???????? ]] && rm -rf -- "$work"' EXIT
  docker run --rm --network "container:$id" --read-only --cap-drop ALL \
    --security-opt no-new-privileges --pids-limit 64 --memory 512m --tmpfs /tmp:rw,size=16m \
    --mount "type=bind,source=$work/trace/events,target=/events,readonly" \
    --mount "type=bind,source=$here/service_probe.py,target=/service/service_probe.py,readonly" \
    --entrypoint timeout "$service" 240 python -B -u /service/service_probe.py
  docker logs "$id" 2>&1 | grep "finished setting up" | grep -F 'runner.inference=cpu ' | grep -F 'runner.parallel=1 '
  echo 'K2 PASS (diagnostic CPU runner, synthetic registry)'
fi
