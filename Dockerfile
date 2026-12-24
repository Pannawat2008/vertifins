FROM rust:1-bookworm AS builder
WORKDIR /app

RUN rustup target add wasm32-unknown-unknown && \
    curl -fsSL "https://github.com/trunk-rs/trunk/releases/download/v0.22.3/trunk-x86_64-unknown-linux-gnu.tar.gz" | tar -xz -C /usr/local/bin trunk && \
    chmod +x /usr/local/bin/trunk

COPY . .
RUN trunk build --release --public-url "./" && touch dist/.nojekyll

FROM nginxinc/nginx-unprivileged:1.27-alpine
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=builder /app/dist /usr/share/nginx/html
EXPOSE 8080
