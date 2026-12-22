# Build on the same glibc family as the runtime image (provided:al2023 ships glibc 2.34),
# so the binary links against a glibc no newer than the one it runs on.
FROM public.ecr.aws/amazonlinux/amazonlinux:2023 AS build
RUN dnf install -y gcc gcc-c++ make tar gzip && dnf clean all \
 && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
ENV PATH=/root/.cargo/bin:$PATH
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM public.ecr.aws/lambda/provided:al2023
COPY --from=build /src/target/release/pipeline-retry-rs /var/runtime/bootstrap
CMD ["handler"]
