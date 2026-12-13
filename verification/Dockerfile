FROM rust:1.99.1-trixie@sha256:8a4e90c7946b74626488b1446f712c0fe0ed1a596cbd3d871684bc9c5433ae07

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
