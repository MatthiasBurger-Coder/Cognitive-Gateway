FROM node:24.14.0-trixie-slim@sha256:8c8f12cedb96c3b59642cf30d713943c2b223990c9919b96a141681f62e6e292 AS pi
RUN --mount=type=cache,target=/root/.npm npm install --fetch-retries=5 --maxsockets=4 --no-audit -g @earendil-works/pi-coding-agent@1.10.0 && pi --version

FROM rust:1.98.0-trixie@sha256:620dbcd124499c59e2406d3741574b5c5838cf9eb9656f0c3a03948f79b02959 AS build
WORKDIR /workspace
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY schemas schemas
COPY models/suites models/suites
COPY examples/codex-local examples/codex-local
RUN --mount=type=cache,target=/workspace/target cargo build --locked -j 6 -p gateway-daemon --bin cg --bin cg-mcp --bin cg-local --bin cg-registry --bin cg-prompt --bin cg-verify && \
    install -s target/debug/cg target/debug/cg-local target/debug/cg-mcp target/debug/cg-prompt target/debug/cg-registry target/debug/cg-verify /usr/local/bin/

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS base
RUN apt-get update && apt-get install -y --no-install-recommends git python3 curl ca-certificates && rm -rf /var/lib/apt/lists/*

FROM base AS client
COPY --from=build /usr/local/bin/cg* /usr/local/bin/
RUN install -d -m 700 -o 1000 -g 1000 /decisions && git config --system safe.directory /workspace
COPY operations/desktop/*.py /opt/desktop/
WORKDIR /workspace
ENV HOME=/home/cg
USER 1000:1000
ENTRYPOINT ["python3", "-IB", "/opt/desktop/entry.py"]

FROM client AS assistant
COPY --from=pi /usr/local /usr/local

FROM build AS verifier
COPY tests/contracts/requirements.txt /opt/requirements.txt
RUN apt-get update && apt-get install -y --no-install-recommends python3-venv && rm -rf /var/lib/apt/lists/* && \
    python3 -m venv /opt/tests && /opt/tests/bin/pip install --no-cache-dir -r /opt/requirements.txt && \
    git config --system safe.directory /workspace
COPY operations/desktop/*.py /opt/desktop/
ENV HOME=/home/cg PATH=/opt/tests/bin:$PATH CARGO_BUILD_JOBS=2 CARGO_PROFILE_TEST_DEBUG=0
USER 1000:1000
ENTRYPOINT ["python3", "-IB", "/opt/desktop/entry.py"]
