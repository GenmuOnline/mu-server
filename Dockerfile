# syntax=docker/dockerfile:1
FROM rust:1.97.1-bookworm AS build
# The image already has this toolchain; building needs neither rustfmt nor clippy.
ENV RUSTUP_TOOLCHAIN=1.97.1
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/src/target \
    --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --release --locked -p mu-login -p mu-world \
    && cp target/release/mu-login target/release/mu-world /usr/local/bin/

FROM gcr.io/distroless/cc-debian12:nonroot AS mu-world
COPY --from=build /usr/local/bin/mu-world /usr/local/bin/mu-world
EXPOSE 55901
ENTRYPOINT ["/usr/local/bin/mu-world"]

FROM gcr.io/distroless/cc-debian12:nonroot AS mu-login
COPY --from=build /usr/local/bin/mu-login /usr/local/bin/mu-login
EXPOSE 44405
ENTRYPOINT ["/usr/local/bin/mu-login"]
