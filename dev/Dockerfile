FROM rust:1.100.0-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake make g++ && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY probes ./probes
COPY platform ./platform
COPY examples ./examples
COPY tests ./tests
RUN cargo fetch --locked
ARG PACKAGE=probe-producer
RUN --network=none cargo build --frozen --release -p "$PACKAGE" && cp "target/release/$PACKAGE" /probe

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /probe /probe
ENTRYPOINT ["/probe"]
