FROM rust:1.88-bookworm AS builder
WORKDIR /build
COPY Cargo.lock Cargo.toml ./
COPY src ./src
RUN cargo build --release --locked --bin y-orac-self-host-relay

FROM debian:bookworm-slim
COPY --from=builder /build/target/release/y-orac-self-host-relay /usr/local/bin/y-orac-self-host-relay
RUN install -d -m 0700 -o 10001 -g 10001 /srv/data
USER 10001:10001
WORKDIR /srv
ENTRYPOINT ["/usr/local/bin/y-orac-self-host-relay", "/srv/relay.toml"]