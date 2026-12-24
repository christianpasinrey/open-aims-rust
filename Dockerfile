# syntax=docker/dockerfile:1

# The browser's files.
FROM node:24-bookworm-slim AS assets
WORKDIR /app
COPY package.json package-lock.json ./
# Not `npm ci`: the lockfile was written on Windows and leaves out Linux's optional packages.
RUN npm install --no-audit --no-fund
COPY . .
ARG APP_VERSION=docker
ARG APP_VERSION_DATE=
ENV VITE_APP_VERSION=$APP_VERSION VITE_APP_VERSION_DATE=$APP_VERSION_DATE
RUN npm run build

# The binary, with the migrations inside. Same Debian as the last stage: it must not ask for a newer glibc.
FROM rust:1.100.1-slim-bookworm AS binary
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends build-essential pkg-config && rm -rf /var/lib/apt/lists/*
COPY . .
# How many compilers at a time. Less is slower and asks for less memory.
ARG BUILD_JOBS=2
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked --jobs "$BUILD_JOBS" \
    && cp target/release/open-aims-rust /open-aims-rust

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --create-home aims
WORKDIR /app
COPY --from=binary /open-aims-rust /usr/local/bin/open-aims-rust
COPY public ./public
COPY --from=assets /app/public/build ./public/build
COPY resources/views ./resources/views
COPY lang ./lang
RUN mkdir -p storage/app/private storage/app/public storage/logs storage/keys && chown -R aims:aims storage
USER aims
ENV APP_BASE_PATH=/app APP_ENV=production APP_DEBUG=false LOG_CHANNEL=stderr SERVER_HOST=0.0.0.0 SERVER_PORT=8000
VOLUME /app/storage
EXPOSE 8000
CMD ["open-aims-rust"]
