# --- 1. Client web (TypeScript + PixiJS) -------------------------------------
FROM node:22-bookworm-slim AS client
WORKDIR /client
COPY client/package.json client/package-lock.json ./
RUN npm ci
COPY client/ ./
RUN npm run build

# --- 2. Serveur de simulation (Rust) -----------------------------------------
FROM rust:1-bookworm AS server
WORKDIR /server
COPY server/Cargo.toml server/Cargo.lock ./
# Pré-compile les dépendances pour profiter du cache Docker.
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src
COPY server/src ./src
RUN touch src/main.rs && cargo build --release

# --- 3. Image finale, légère ------------------------------------------------------
FROM debian:bookworm-slim
WORKDIR /app
COPY --from=server /server/target/release/genesis-server /app/genesis-server
COPY --from=client /client/dist /app/public
ENV PORT=8080 DATA_DIR=/data STATIC_DIR=/app/public RUST_LOG=info
VOLUME /data
EXPOSE 8080
# SIGTERM laisse au serveur le temps de sauvegarder tous les mondes.
STOPSIGNAL SIGTERM
CMD ["/app/genesis-server"]
