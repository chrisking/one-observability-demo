# Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
# SPDX-License-Identifier: Apache-2.0
#
# Pet List Adoptions Service (Rust port of petlistadoptions-py).

# ---- Build stage ----
FROM public.ecr.aws/docker/library/rust:1-slim-bookworm AS builder

WORKDIR /build

# Build dependencies first so they are cached across source changes.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src target/release/petlistadoptions-rs target/release/deps/petlistadoptions_rs-*

COPY src ./src
# Source mtimes may predate the placeholder build; force a rebuild of the package.
RUN rm -rf target/release/.fingerprint/petlistadoptions-rs-* \
    && touch src/main.rs \
    && cargo build --release --locked \
    && strip target/release/petlistadoptions-rs

# ---- Runtime stage ----
FROM public.ecr.aws/docker/library/debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl jq postgresql-client python3 python3-pip \
    && pip3 install --no-cache-dir --break-system-packages awscli \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 1000 appuser

WORKDIR /app
COPY --from=builder /build/target/release/petlistadoptions-rs /usr/local/bin/petlistadoptions-rs

COPY dbload-simulation-scripts ./dbload-simulation-scripts
RUN chmod +x ./dbload-simulation-scripts/*.sh \
    && chown -R appuser:appuser /app

ENV PORT=8080 \
    HOST=0.0.0.0

HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:8080/health/status || exit 1

EXPOSE 8080

USER appuser

CMD ["petlistadoptions-rs"]
