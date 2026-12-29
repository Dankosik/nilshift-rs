FROM rust:1.100.0-slim-trixie AS toolchain
RUN apt-get update && apt-get install -y --no-install-recommends cmake make g++ && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install --no-self-update && rustc --version

FROM toolchain AS build
COPY . .
RUN cargo fetch --locked --target host-tuple
ARG PACKAGE=probe-producer
ARG FEATURES=""
RUN --network=none --mount=type=cache,target=/target,sharing=locked \
    find . -type f -exec touch {} + && \
    cargo build --frozen --release --target-dir /target -p "$PACKAGE" --bin "$PACKAGE" --features "$FEATURES" && \
    cp "/target/release/$PACKAGE" /app

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /app /app
USER 65532:65532
ENTRYPOINT ["/app"]
