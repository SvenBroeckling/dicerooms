# syntax=docker/dockerfile:1

# ===== Builder stage =====
FROM rust:1-bookworm AS builder
WORKDIR /app

# Install required build tools (optional, but useful if native deps appear later)
# RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

# Cache dependencies
COPY Cargo.toml Cargo.lock ./
# Create a dummy src to cache dependency compilation
RUN mkdir -p src && echo "fn main() {}" > src/main.rs
RUN cargo build --release && rm -rf src

# Copy the actual source and assets
COPY src ./src
COPY templates ./templates
COPY static ./static

# Build the real binary
RUN cargo build --release --locked

# ===== Runtime stage =====
FROM debian:bookworm-slim AS runtime
WORKDIR /app

# Create a non-root user
RUN useradd -m -u 10001 appuser

# Copy binary from builder
COPY --from=builder /app/target/release/rooms /app/rooms

# Copy runtime assets (templates and static)
COPY --from=builder /app/templates /app/templates
COPY --from=builder /app/static /app/static

# Ensure binary is executable and owned by non-root
RUN chown -R appuser:appuser /app && chmod +x /app/rooms
USER appuser

# The application listens on 8000 by default (ROOMS_LISTEN_ADDR)
EXPOSE 8000

# Set a sensible default; can be overridden at runtime
ENV ROOMS_LISTEN_ADDR=0.0.0.0:8000

CMD ["/app/rooms"]
