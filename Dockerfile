# Self-hosted dive planner (crates/dive-server). Build: docker build -t dive-planner .
# Run:   docker run -d -p 8080:8080 -v dive-data:/data dive-planner

FROM rust:1-slim AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p dive-server -p dive-cli \
 && cp target/release/dive-planner target/release/dive /usr/local/bin/

FROM debian:stable-slim
RUN groupadd --system --gid 10001 dive \
 && useradd --system --uid 10001 --gid dive --home-dir /data --shell /usr/sbin/nologin dive \
 && mkdir -p /data && chown dive:dive /data
COPY --from=builder /usr/local/bin/dive-planner /usr/local/bin/dive /usr/local/bin/
ENV DIVE_PLANNER_ADDR=0.0.0.0:8080 \
    DIVE_PLANNER_DATA=/data \
    RUST_LOG=info
VOLUME /data
EXPOSE 8080
USER dive:dive
ENTRYPOINT ["/usr/local/bin/dive-planner"]
