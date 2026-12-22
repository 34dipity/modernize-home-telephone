FROM node:26.15.1-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS web
RUN npm install --global pnpm@12.17.0
WORKDIR /build/web
COPY web/ ./
RUN pnpm install --frozen-lockfile --ignore-scripts && pnpm build

FROM mcr.microsoft.com/playwright:v1.64.1-noble@sha256:2f05f8a734509a7b3f26a912639488ee08f58a7b292d14d62271bcff9038768f AS browser-test
WORKDIR /project/web
COPY --from=web /usr/local/bin/node /usr/local/bin/node
COPY --from=web /build/web /project/web
ENTRYPOINT ["node", "node_modules/@playwright/test/cli.js", "test", "--output=test-results/artifacts"]

FROM web AS console
WORKDIR /build/console
COPY console/ ./
RUN pnpm install --frozen-lockfile --ignore-scripts && pnpm build

FROM rust:1.100.0-trixie@sha256:e84068000361bf3d4a5ba2b7647f62893528b1eb9f847d7a23b493f5ce8ea254 AS build
WORKDIR /build
ENV CARGO_BUILD_JOBS=2
COPY Cargo.toml Cargo.lock ./
COPY crates/ ./crates/
COPY xtask/ ./xtask/
COPY console/src/lib/parameters.json console/src/lib/settings.json console/src/lib/firmware-parameters.json ./console/src/lib/
RUN --mount=type=cache,id=homephone-cargo-registry,sharing=locked,target=/usr/local/cargo/registry cargo build --release --locked -p phone-server && cp target/release/phone-server /phone-server && cp target/release/ht813-console /ht813-console

FROM build AS admin
RUN rustup target add aarch64-unknown-linux-musl
RUN --mount=type=cache,id=homephone-cargo-registry,sharing=locked,target=/usr/local/cargo/registry cargo build --release --locked -p xtask --target aarch64-unknown-linux-musl && cp target/aarch64-unknown-linux-musl/release/xtask /homephone

FROM scratch AS artifacts
COPY --from=admin --chmod=755 /homephone /homephone

FROM debian:trixie-slim@sha256:a72b4433de1cf7d6bae0c4cee74d0547f58601a643b3375f070c51600d63b6b2 AS runtime
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY deploy/apt-trust.conf /etc/apt/apt.conf.d/90homephone-trust
COPY deploy/debian.sources /etc/apt/sources.list.d/debian.sources
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates=20250419+deb13u1 libssl3t64=3.5.7-1~deb13u3 smbclient=2:4.22.11+dfsg-0+deb13u1 util-linux=2.41.5-0+deb13u1 && rm -rf /var/lib/apt/lists/*
WORKDIR /opt/homephone
COPY --from=build /phone-server /usr/local/bin/phone-server
COPY --from=build /ht813-console /usr/local/bin/ht813-console
COPY --from=web /build/web/dist/ web/dist/
COPY --from=console /build/console/dist/ console/dist/
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/phone-server"]
