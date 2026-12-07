# syntax=docker/dockerfile:1
# Splendid server in Docker: remote debugging and control of Splendid TVs from a home server or NAS.
# Build from the repository root: docker build -f server/Dockerfile -t splendid-server .
# Run it with server/compose.yaml. Published as ghcr.io/scoty/splendid-server by
# .github/workflows/release-server.yml (amd64 and arm64).

ARG RUST_VERSION=1.100
ARG XX_VERSION=1.6.1

# ---- Build: one static (musl) binary, cross-compiled on the build machine's own platform with
# tonistiigi/xx, so arm64 images need no emulation. Its one C dependency, ring (TLS to an MQTT
# broker), is compiled for the target by xx's clang.
FROM --platform=$BUILDPLATFORM tonistiigi/xx:${XX_VERSION} AS xx
FROM --platform=$BUILDPLATFORM rust:${RUST_VERSION}-alpine AS build
COPY --from=xx / /
RUN apk add --no-cache clang lld
ARG TARGETPLATFORM
RUN xx-apk add --no-cache musl-dev gcc
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=cargo-registry \
    --mount=type=cache,target=/src/target,id=splendid-server-target-${TARGETPLATFORM} \
    xx-cargo build --release --locked -p splendid-server \
 && out="target/$(xx-cargo --print-target-triple)/release/splendid-server" \
 && xx-verify --static "$out" \
 && install -D -m 0755 "$out" /out/splendid-server \
 && mkdir -p /out/data

# ---- Runtime: nothing but the binary. No shell, no package manager.
FROM scratch
LABEL org.opencontainers.image.source=https://github.com/Scoty/Splendid \
      org.opencontainers.image.description="Splendid server: watch, debug and steer Splendid TVs from a home server or NAS" \
      org.opencontainers.image.licenses=MIT
ENV SPLENDID_DISTRIBUTION=docker \
    SPLENDID_DATA=/data \
    SPLENDID_LISTEN=0.0.0.0 \
    SPLENDID_PORT=5299
COPY --from=build /out/splendid-server /splendid-server
# Not root. /data (the admin token, the paired TVs and uploaded builds) is the only place it writes.
COPY --from=build --chown=10001:10001 /out/data /data
USER 10001:10001
VOLUME /data
EXPOSE 5299
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 CMD ["/splendid-server", "healthcheck"]
ENTRYPOINT ["/splendid-server"]
