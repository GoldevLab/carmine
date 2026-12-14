# syntax=docker/dockerfile:1
# Build context = carmine/. Clones the Astral Clash motor for the wgpu client.

FROM rust:1-bookworm AS builder

WORKDIR /build

RUN rustup target add wasm32-unknown-unknown \
    && cargo install wasm-bindgen-cli --version 0.2.130 --locked

# Pin the published motor. A shallow clone of main breaks as soon as HEAD moves.
RUN git clone https://github.com/GoldevLab/astral-clash-arena.git /build/motor \
    && git -C /build/motor checkout --detach d0a6a588dd29a9df8f48e50f6047eaecd9b2e75d \
    && test "$(git -C /build/motor rev-parse HEAD)" = "d0a6a588dd29a9df8f48e50f6047eaecd9b2e75d"

COPY . /build/carmine

WORKDIR /build/carmine/client

RUN cargo build --release --target wasm32-unknown-unknown -p carmine --lib \
    && mkdir -p /out/pkg \
    && wasm-bindgen --target web --no-typescript --out-dir /out/pkg \
        target/wasm32-unknown-unknown/release/carmine.wasm

FROM nginx:1.27-alpine

COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY client/web /usr/share/nginx/html
COPY --from=builder /out/pkg /usr/share/nginx/html/pkg

EXPOSE 8080
CMD ["nginx", "-g", "daemon off;"]
