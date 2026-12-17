# Coffee Friends 55 Solitaire — Linux build for the server.
#
# COPIED FROM SALT & PEPPER'S DOCKERFILE, deliberately. That one is proven, and
# its comments record two failures worth not repeating:
#   1. The Mac binary is macOS. The server is Linux. So it must be BUILT for Linux.
#   2. Without the `touch src/main.rs` step, cargo can reuse the cached stub build
#      and the image ships an empty `fn main() {}` — the container starts, exits 0
#      doing nothing, and nothing tells you why.
#
# The game is a standalone service. Coffee Friends 55 shows it in an iframe. It is
# NOT part of the Next.js app, so a game crash cannot take the app down.

FROM rust:1-slim AS build
WORKDIR /src

# Cache dependencies separately from the source so rebuilds are quick.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && \
    cargo build --release && \
    rm -rf src target/release/deps/cf55_solitaire*

COPY src ./src
# `touch` so cargo ALWAYS sees a newer source than the cached stub build above.
# Without this the image ships the empty stub — a silent failure where the
# container exits 0 doing nothing.
RUN touch src/main.rs && cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=build /src/target/release/cf55_solitaire /usr/local/bin/cf55_solitaire
# The static folder, served by ServeDir("static") — a RELATIVE path, so it must be
# beside the working directory. See the note in main.rs.
COPY static ./static

# Bind to all interfaces inside the container so the host/proxy can reach it.
# (On the Mac it is 127.0.0.1; in a container it must be 0.0.0.0.)
ENV SOLITAIRE_ADDR=0.0.0.0:8097
EXPOSE 8097

CMD ["cf55_solitaire"]
