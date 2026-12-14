FROM rust:1.85-slim-bookworm AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY crates/domos-protocol ./crates/domos-protocol
COPY crates/domos-core ./crates/domos-core
RUN cargo build --release --manifest-path crates/domos-core/Cargo.toml

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/domos-core /usr/local/bin/domos-core
RUN mkdir -p /app/uploads
EXPOSE 8081
CMD ["domos-core"]
