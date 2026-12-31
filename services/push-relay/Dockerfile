# Build from the top folder of the repository:
#   docker build -f services/push-relay/Dockerfile -t zooslick-push-relay .
FROM rust:1.100-slim-bookworm AS build
# aws-lc, which signs and encrypts, is partly C
RUN apt-get update && apt-get install -y --no-install-recommends cmake make gcc g++
WORKDIR /src
# rust-toolchain.toml asks for the targets of phones; this image has what is needed here
ENV RUSTUP_TOOLCHAIN=1.100.0
COPY . .
RUN cargo build --locked --release -p zooslick-push-relay

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --no-create-home relay \
    && install -d -o relay -g relay -m 700 /data
COPY --from=build /src/target/release/zooslick-push-relay /usr/local/bin/
USER relay
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD curl -fsS http://127.0.0.1:8080/health || exit 1
ENTRYPOINT ["zooslick-push-relay"]
CMD ["/config/relay.json"]
