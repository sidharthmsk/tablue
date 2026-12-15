FROM node:24-slim AS web
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY index.html vite.config.ts vite.runtime.config.ts tsconfig.json tsconfig.web.json ./
COPY shared shared
COPY src src
COPY public public
RUN npm run build

# Rust: cargo-chef splits "build the dependencies" (cached until Cargo.toml /
# Cargo.lock change) from "build our crates". BuildKit cache mounts keep the
# cargo registry and target/ between builds, so even a dependency bump only
# recompiles what changed. The binary is copied out of the cache-mounted
# target/ into the layer, because mounts are not part of the image.
FROM lukemathwalker/cargo-chef:latest-rust-1.98-slim AS chef
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS server
COPY --from=planner /app/recipe.json recipe.json
RUN --mount=type=cache,id=tablue-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=tablue-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=tablue-target,target=/app/target \
    cargo chef cook --release -p tabula-server --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY crates crates
# The app templates are compiled into the binary with include_str!.
COPY templates templates
COPY --from=web /app/dist dist
RUN --mount=type=cache,id=tablue-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=tablue-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=tablue-target,target=/app/target \
    find crates -name '*.rs' -exec touch {} + \
    && cargo build --release -p tabula-server \
    && cp target/release/tabula-server /usr/local/bin/tabula-server

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates poppler-utils \
    && rm -rf /var/lib/apt/lists/*
# A fixed uid, so deploy-prod.sh can hand the files folder on the host to it.
RUN useradd --system --uid 999 --no-create-home tabula \
    && mkdir -p /data/files && chown tabula:tabula /data/files
COPY --from=server /usr/local/bin/tabula-server /usr/local/bin/tabula-server
USER tabula
ENV PORT=8787 FILES_DIR=/data/files
EXPOSE 8787
CMD ["tabula-server"]
