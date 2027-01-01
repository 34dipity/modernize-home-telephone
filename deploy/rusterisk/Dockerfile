FROM rust:1.101.0-bookworm@sha256:2c873f08f668851095c2df73442a1a3097ba696d5a3ad46b05b52b69cf6b2e19 AS gateway
ADD --checksum=sha256:b95eacea1db1066dc1071c652266cf962a28a880940520cc422ef7a96fb61057 https://codeload.github.com/34dipity/Rusterisk/tar.gz/27458a916db4d1d6e18acbdd4244eb73c7a748ad /tmp/rusterisk.tar.gz
ADD --checksum=sha256:0c8447e7bba9701467b5ac6155d157aa9e309e71af4981f78bd4b9176107f553 https://github.com/Kitware/CMake/releases/download/v4.5.0/cmake-4.5.0-linux-aarch64.tar.gz /tmp/cmake.tar.gz
RUN mkdir /opt/cmake && tar -xzf /tmp/cmake.tar.gz --strip-components=1 -C /opt/cmake
ENV PATH="/opt/cmake/bin:${PATH}"
WORKDIR /src
RUN tar -xzf /tmp/rusterisk.tar.gz --strip-components=1 -C /src
ENV CARGO_BUILD_JOBS=2
RUN --mount=type=cache,id=homephone-rusterisk-registry,target=/usr/local/cargo/registry,sharing=locked CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=s cargo build --locked --release -p rusterisk-server --bin rusterisk && cp target/release/rusterisk /usr/local/bin/rusterisk

FROM rust:1.101.0-trixie@sha256:5acc77a1b13f4770295cabb9bec92ad15fea1f773af2e468a26af954b2fb31be AS assets
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY xtask ./xtask
ENV CARGO_BUILD_JOBS=2
RUN --mount=type=cache,id=homephone-cargo-registry,sharing=locked,target=/usr/local/cargo/registry cargo run --locked -p xtask -- assets --output /assets

FROM scratch AS corresponding-source
COPY --from=gateway /tmp/rusterisk.tar.gz /rusterisk.tar.gz

FROM debian:trixie-slim@sha256:a72b4433de1cf7d6bae0c4cee74d0547f58601a643b3375f070c51600d63b6b2 AS runtime
COPY --from=gateway /usr/local/bin/rusterisk /usr/local/bin/rusterisk
COPY --from=gateway /src/LICENSE-MIT /src/LICENSE-APACHE /usr/share/licenses/rusterisk/
COPY --from=assets /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=assets /assets/hold.wav /usr/share/homephone/
COPY --chmod=755 deploy/rusterisk/start /usr/local/bin/homephone-gateway
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/homephone-gateway"]
