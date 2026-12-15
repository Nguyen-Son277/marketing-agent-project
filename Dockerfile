# syntax=docker/dockerfile:1
#
# Production multi-stage image for the Marketing Agent platform:
#   Stage 1 (web-builder): builds the React/Vite SPA bundle (`apps/web/dist`).
#   Stage 2 (rust-builder): compiles the statically linked SQLite Rust backend
#                           binary (`target/release/marketing-agent`).
#   Stage 3 (runtime): minimal Debian slim image containing only the binary,
#                      built static web assets, CA certificates, curl, and tini.

# ----------------------------------------------------------------- Stage 1: Web
FROM node:22-bookworm-slim AS web-builder

ENV PNPM_HOME=/pnpm \
    PATH=/pnpm:$PATH \
    CI=true

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && corepack enable

WORKDIR /app

COPY package.json pnpm-workspace.yaml tsconfig.json tsconfig.base.json ./
COPY packages/shared/package.json packages/shared/
COPY packages/i18n/package.json   packages/i18n/
COPY apps/web/package.json        apps/web/

RUN pnpm install --filter @marketing-agent/web... --store-dir /pnpm-store

COPY packages/shared packages/shared
COPY packages/i18n   packages/i18n
COPY apps/web        apps/web

RUN pnpm --filter @marketing-agent/web build

# ---------------------------------------------------------------- Stage 2: Rust
FROM rust:1-bookworm AS rust-builder

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY seed/seo-skills seed/seo-skills

RUN cargo build --release -p ma-server

# ------------------------------------------------------------- Stage 3: Runtime
FROM debian:bookworm-slim AS runtime

ENV NODE_ENV=production \
    PORT=3000 \
    HOST=0.0.0.0 \
    DATABASE_PATH=/data/marketing.db \
    KB_ROOT=/data/companies \
    COMPANIES_ROOT=/data/company-files \
    WEB_DIST=/app/apps/web/dist \
    RUST_LOG=info

RUN apt-get update \
 && apt-get install -y --no-install-recommends curl tini ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --uid 10001 appuser

WORKDIR /app

COPY --from=rust-builder /app/target/release/marketing-agent /usr/local/bin/marketing-agent
COPY --from=web-builder  /app/apps/web/dist                  /app/apps/web/dist
COPY docker/entrypoint.sh                                    /usr/local/bin/entrypoint.sh

RUN chmod 0755 /usr/local/bin/marketing-agent /usr/local/bin/entrypoint.sh \
 && mkdir -p /data/companies /data/company-files \
 && chown -R appuser:appuser /app /data

USER appuser

VOLUME ["/data"]

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD curl -fsS "http://127.0.0.1:${PORT}/readyz" || exit 1

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["start"]
