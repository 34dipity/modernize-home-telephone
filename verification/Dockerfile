FROM rust:1.101.0-trixie@sha256:5acc77a1b13f4770295cabb9bec92ad15fea1f773af2e468a26af954b2fb31be

ENV CARGO_BUILD_JOBS=2
RUN cargo install --locked cargo-mutants --version 27.1.0 && cargo install --locked kani-verifier --version 0.68.0
RUN cargo kani setup
RUN rustup toolchain install nightly-2026-10-01 --profile minimal --component miri,rust-src && cargo install --locked cargo-fuzz --version 0.13.2
WORKDIR /workspace
