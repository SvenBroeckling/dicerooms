# syntax=docker/dockerfile:1

# ===== Builder stage =====
FROM rust:1-bookworm AS builder
WORKDIR /app

# Cache dependencies
COPY Cargo.toml Cargo.lock ./
# Create a dummy src to cache dependency compilation
RUN mkdir -p src && echo "fn main() {}" > src/main.rs
RUN cargo build --release --locked && rm -rf src

COPY src ./src
COPY templates ./templates
COPY static ./static

# The copied sources keep the time of the checkout, which is older than the dummy build above.
# Without a new time stamp cargo keeps the dummy binary.
RUN touch src/main.rs && cargo build --release --locked

# ===== Runtime stage =====
FROM debian:bookworm-slim AS runtime
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    htop \
    strace \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

RUN useradd -m -u 10001 appuser

COPY --from=builder /app/target/release/rooms /app/rooms
COPY --from=builder /app/templates /app/templates
COPY --from=builder /app/static /app/static

RUN chown -R appuser:appuser /app && chmod +x /app/rooms
USER appuser

EXPOSE 8000

ENV ROOMS_LISTEN_ADDR=0.0.0.0:8000

CMD ["/app/rooms"]
