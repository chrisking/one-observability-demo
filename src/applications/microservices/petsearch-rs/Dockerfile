# Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
# SPDX-License-Identifier: Apache-2.0
#
# Pet Search Service (Rust port of petsearch-java).

# ---- Build stage ----
FROM public.ecr.aws/docker/library/rust:1-slim-bookworm AS builder

WORKDIR /build

# Build dependencies first so they are cached across source changes.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src target/release/petsearch-rs target/release/deps/petsearch_rs-*

COPY src ./src
# Source mtimes may predate the placeholder build; force a rebuild of the package.
RUN rm -rf target/release/.fingerprint/petsearch-rs-* \
    && touch src/main.rs \
    && cargo build --release --locked \
    && strip target/release/petsearch-rs

# ---- Runtime stage ----
FROM public.ecr.aws/docker/library/debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --no-create-home --uid 1000 appuser

COPY --from=builder /build/target/release/petsearch-rs /usr/local/bin/petsearch-rs

ENV PORT=8080

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -f http://localhost:8080/health/status || exit 1

EXPOSE 8080

USER appuser

ENTRYPOINT ["petsearch-rs"]
