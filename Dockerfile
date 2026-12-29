FROM rust:1.100-alpine AS build
RUN apk add --no-cache musl-dev gcc g++ make cmake
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
# Dependencies on their own, so that a change to the source does not rebuild them.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked -j 4
COPY src src
RUN touch src/main.rs && cargo build --release --locked -j 4

# The binary is static and brings its own TLS root certificates.
FROM scratch
LABEL org.opencontainers.image.source=https://github.com/iam4x/benchmark-hyperliquid-providers
COPY --from=build /app/target/release/hl-bench /hl-bench
USER 65534:65534
ENTRYPOINT ["/hl-bench"]
