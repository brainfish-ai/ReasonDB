FROM rust:1.97-alpine AS chef

RUN apk add --no-cache musl-dev pkgconfig openssl-dev openssl-libs-static perl make curl
RUN cargo install cargo-chef --locked

WORKDIR /usr/src/reasondb

# ---------- Plan: extract dependency info (cached unless Cargo.toml/lock change) ----------

FROM chef AS planner

COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/

# Strip the Tauri desktop app (excluded via .dockerignore)
RUN sed -i '/"apps\/reasondb-client\/src-tauri"/d' Cargo.toml

RUN cargo chef prepare --recipe-path recipe.json

# ---------- Cook: build only dependencies (cached Docker layer) ----------

FROM chef AS builder

COPY --from=planner /usr/src/reasondb/recipe.json recipe.json

# Cook deps for both the API server and Cluster Console web UI
RUN cargo chef cook --release --recipe-path recipe.json \
    -p reasondb-server \
    -p reasondb-webui

# ---------- Build: compile source (only this re-runs on code changes) ----------

COPY Cargo.toml Cargo.lock ./
RUN sed -i '/"apps\/reasondb-client\/src-tauri"/d' Cargo.toml
COPY crates/ crates/

RUN cargo build --release -p reasondb-server -p reasondb-webui

# ---------------------------------------------------------------------------

FROM alpine:3.21

# Supported plugin runtimes: python3, node, bash/sh, compiled binaries
RUN apk add --no-cache \
    ca-certificates \
    curl \
    su-exec \
    bash \
    python3 \
    py3-pip \
    nodejs \
    npm \
    && pip3 install --no-cache-dir --break-system-packages 'markitdown[all]' \
    && rm -rf /root/.cache

RUN addgroup -S reasondb && adduser -S -G reasondb reasondb

RUN mkdir -p /data /plugins && chown -R reasondb:reasondb /data /plugins

COPY --from=builder /usr/src/reasondb/target/release/reasondb-server /usr/local/bin/reasondb-server
COPY --from=builder /usr/src/reasondb/target/release/reasondb-webui /usr/local/bin/reasondb-webui
COPY docker-entrypoint.sh /usr/local/bin/

# Copy built-in plugins
COPY plugins/ /plugins/

ENV REASONDB_HOST=0.0.0.0
ENV REASONDB_PORT=4444
ENV REASONDB_PATH=/data/reasondb.redb
ENV REASONDB_PLUGINS_DIR=/plugins
ENV REASONDB_UI_HOST=0.0.0.0
ENV REASONDB_UI_PORT=5173
ENV REASONDB_URL=http://127.0.0.1:4444

# API (4444) and Cluster Console (5173). Raft (4445) is optional for clustering.
EXPOSE 4444 5173

VOLUME /data

# Pass when either the API or Cluster Console is listening (same image, two roles).
HEALTHCHECK --interval=10s --timeout=5s --retries=3 --start-period=5s \
    CMD curl -f http://localhost:4444/health || curl -fsS http://127.0.0.1:5173/ >/dev/null || exit 1

ENTRYPOINT ["docker-entrypoint.sh"]
# Default: API server only. Cloud deploys typically run a second container from
# the same image with CMD ["reasondb-webui"] for the Cluster Console.
CMD ["reasondb-server"]
