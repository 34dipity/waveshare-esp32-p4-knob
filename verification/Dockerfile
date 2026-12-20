FROM rust:1.100.0-trixie@sha256:e84068000361bf3d4a5ba2b7647f62893528b1eb9f847d7a23b493f5ce8ea254

ARG NIGHTLY
ARG KANI_VERSION
ARG CARGO_MUTANTS_VERSION
ARG CARGO_FUZZ_VERSION

ENV CARGO_BUILD_JOBS=2
RUN cargo install --locked kani-verifier --version "$KANI_VERSION" \
    && cargo kani setup \
    && cargo install --locked cargo-mutants --version "$CARGO_MUTANTS_VERSION" \
    && cargo install --locked cargo-fuzz --version "$CARGO_FUZZ_VERSION" \
    && rustup toolchain install "$NIGHTLY" --profile minimal --component miri,rust-src

RUN rustup component add --toolchain 1.99.1 clippy rustfmt \
    && cargo kani --version \
    && cargo mutants --version \
    && cargo fuzz --version \
    && cargo "+$NIGHTLY" miri --version

WORKDIR /work
