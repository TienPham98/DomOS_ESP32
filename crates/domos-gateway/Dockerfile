FROM rust:1.85-slim-bookworm AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY crates/domos-protocol ./crates/domos-protocol
COPY crates/domos-gateway ./crates/domos-gateway
RUN cargo build --release --manifest-path crates/domos-gateway/Cargo.toml

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates mosquitto mosquitto-clients && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/domos-gateway /usr/local/bin/domos-gateway
COPY backend-python/mosquitto-cloud.conf /app/mosquitto-cloud.conf
EXPOSE 8000 1883 9001
CMD ["domos-gateway"]
