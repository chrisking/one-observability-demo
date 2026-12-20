# Builds petstatusupdater-rs and runs it as a custom-runtime Lambda (provided.al2023).
# The builder is Amazon Linux 2023 itself, so the binary links against the same glibc (2.34)
# as the provided.al2023 runtime; aws-lc-sys (TLS) needs a C toolchain and cmake.
#   docker build -t petstatusupdater-rs .
#   docker run -p 9000:8080 -e TABLE_NAME=petadoptions ... petstatusupdater-rs
# For the production zip: `docker build --target build`, then copy
# /src/target/release/petstatusupdater-rs out as `bootstrap`.
FROM public.ecr.aws/amazonlinux/amazonlinux:2023 AS build
ARG RUST_VERSION=1.100.1
RUN dnf install -y --setopt=install_weak_deps=False gcc gcc-c++ make cmake perl tar gzip \
    && dnf clean all \
    && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
       | sh -s -- -y --profile minimal --default-toolchain "${RUST_VERSION}"
ENV PATH="/root/.cargo/bin:${PATH}"
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked --bin petstatusupdater-rs

FROM public.ecr.aws/lambda/provided:al2023
COPY --from=build /src/target/release/petstatusupdater-rs /var/runtime/bootstrap
# The base image's entrypoint (/lambda-entrypoint.sh) starts /var/runtime/bootstrap, under the
# Runtime Interface Emulator when run outside Lambda.
CMD ["petstatusupdater"]
