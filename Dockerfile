FROM rust:1.100.1-slim AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY schemas ./schemas
COPY examples/codex-local ./examples/codex-local
RUN cargo build -j 1 --release --locked -p gateway-daemon --bin cg --bin cg-registry --bin cg-local --bin cg-mcp --example local-model-proposal

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
COPY --from=builder /build/target/release/cg /build/target/release/cg-registry /usr/local/bin/
COPY --from=builder /build/target/release/cg-local /build/target/release/cg-mcp /usr/local/bin/
COPY --from=builder /build/target/release/examples/local-model-proposal /usr/local/bin/
COPY catalog /app/catalog
WORKDIR /app
ENTRYPOINT ["cg"]
CMD ["--help"]
