
FROM ubuntu:26.04

ENV DEBIAN_FRONTEND=noninteractive
ENV CARGO_HOME=/usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup
ENV PATH="/usr/local/cargo/bin:${PATH}"

# Install native build dependencies.
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    ca-certificates \
    curl \
    git \
    pkg-config \
    libgtk-4-dev \
    libgtksourceview-5-dev \
    libglib2.0-dev \
    && rm -rf /var/lib/apt/lists/*

# Install Rust stable, rustfmt and Clippy.
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y \
        --profile minimal \
        --default-toolchain stable \
        --component rustfmt \
        --component clippy

# Verify the installed environment.
RUN rustc --version \
    && cargo --version \
    && cargo fmt --version \
    && cargo clippy --version \
    && pkg-config --modversion gtk4 \
    && pkg-config --modversion gtksourceview-5

WORKDIR /workspace
