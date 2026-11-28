# syntax=docker/dockerfile:1
# Self-hosted dive planner (crates/dive-server). Build: docker build -t dive-planner .
# Run:   docker run -d -p 8080:8080 -v dive-data:/data dive-planner
#
# Needs BuildKit (the default builder since Docker 23; also Podman/Buildah).
# The cargo registry and target directory are cache mounts, so a rebuild after
# a source change only recompiles the workspace crates, not the dependencies.

# The builder and runtime must use the same Debian release (glibc version).
FROM rust:1-slim-trixie AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN --mount=type=cache,id=dive-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=dive-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=dive-target,target=/src/target,sharing=locked \
    cargo build --release --locked -p dive-server -p dive-cli \
 && cp target/release/dive-planner target/release/dive /usr/local/bin/ \
 && mkdir -p /out/data

# Distroless: glibc + libgcc only, no shell or package manager (a fraction of
# debian-slim's size and attack surface).
# Health checks use the binary itself (`dive-planner healthcheck`).
FROM gcr.io/distroless/cc-debian13
COPY --from=builder /usr/local/bin/dive-planner /usr/local/bin/dive /usr/local/bin/
# Same uid/gid as earlier (debian-slim based) images, so existing volumes keep working.
COPY --from=builder --chown=10001:10001 /out/data /data
ENV DIVE_PLANNER_ADDR=0.0.0.0:8080 \
    DIVE_PLANNER_DATA=/data \
    RUST_LOG=info
VOLUME /data
EXPOSE 8080
USER 10001:10001
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
  CMD ["/usr/local/bin/dive-planner", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/dive-planner"]
