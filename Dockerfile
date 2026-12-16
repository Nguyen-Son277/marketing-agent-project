# syntax=docker/dockerfile:1.7

# ---------------------------------------------------------------------------
# Stage 1: Build the React/Vite SPA (`apps/web/dist`)
# ---------------------------------------------------------------------------
FROM node:22-bookworm-slim AS web-builder

ENV PNPM_HOME="/pnpm"
ENV PATH="$PNPM_HOME:$PATH"

WORKDIR /src

RUN corepack enable && corepack prepare pnpm@11.28.5 --activate

# Copy workspace manifests first for deterministic dependency layer caching.
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml tsconfig.json tsconfig.base.json ./
COPY packages/shared/package.json ./packages/shared/
COPY packages/i18n/package.json ./packages/i18n/
COPY apps/web/package.json ./apps/web/
COPY apps/browser-worker/package.json ./apps/browser-worker/

RUN pnpm install --frozen-lockfile

COPY packages ./packages
COPY apps/web ./apps/web

RUN pnpm --filter @marketing-agent/web build

# ---------------------------------------------------------------------------
# Stage 2: Compile the Rust Axum API + CLI binary (`marketing-agent`)
# ---------------------------------------------------------------------------
FROM rust:1-bookworm AS rust-builder

WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# `ma-seed` embeds `seed/seo-skills/*/SKILL.md` and `ma-server` embeds `skills/marketing-agent-mcp/*` at compile time.
COPY seed ./seed
COPY skills ./skills

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p ma-server --bin marketing-agent \
    && mkdir -p /out \
    && cp /src/target/release/marketing-agent /out/marketing-agent \
    && strip /out/marketing-agent

# ---------------------------------------------------------------------------
# Stage 3: Minimal Debian runtime image for Coolify VPS
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        sqlite3 \
        tini \
        tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 app \
    && useradd --uid 10001 --gid 10001 --create-home --shell /usr/sbin/nologin app \
    && mkdir -p /app/web-dist /data/company-files /data/companies \
    && chown -R 10001:10001 /app /data

COPY --from=rust-builder --chown=10001:10001 /out/marketing-agent /usr/local/bin/marketing-agent
COPY --from=web-builder --chown=10001:10001 /src/apps/web/dist /app/web-dist
COPY --chmod=0755 docker/entrypoint.sh /usr/local/bin/entrypoint.sh

ENV NODE_ENV=production \
    HOST=0.0.0.0 \
    PORT=3000 \
    TRUST_PROXY_HEADERS=true \
    WEB_DIST=/app/web-dist \
    DATABASE_PATH=/data/marketing.db \
    COMPANIES_ROOT=/data/company-files \
    KB_ROOT=/data/companies \
    EMBEDDING_PROVIDER=hash \
    RUST_LOG=info

WORKDIR /app
USER app

EXPOSE 3000
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${PORT:-3000}/readyz" || exit 1

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["start"]
