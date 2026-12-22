FROM rust:1.100.0-trixie@sha256:e84068000361bf3d4a5ba2b7647f62893528b1eb9f847d7a23b493f5ce8ea254

ENV CARGO_BUILD_JOBS=2
RUN cargo install --locked cargo-mutants --version 27.1.0 && cargo install --locked kani-verifier --version 0.68.0
RUN cargo kani setup
RUN rustup toolchain install nightly-2026-10-01 --profile minimal --component miri,rust-src && cargo install --locked cargo-fuzz --version 0.13.2
WORKDIR /workspace
