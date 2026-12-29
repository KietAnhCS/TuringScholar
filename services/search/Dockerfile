# syntax=docker/dockerfile:1
# Build context: services/search/. Both stages use bookworm so the glibc versions match.
FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY resources ./resources
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin server \
 && mkdir /out && cp target/release/server /out/

# debian:bookworm-slim has bash, which the compose healthcheck uses.
FROM debian:bookworm-slim
WORKDIR /app
COPY --from=build /out/server ./
# The server listens on 127.0.0.1 unless told otherwise.
ENV SERVER_ADDRESS=0.0.0.0
EXPOSE 8080
ENTRYPOINT ["/app/server"]
