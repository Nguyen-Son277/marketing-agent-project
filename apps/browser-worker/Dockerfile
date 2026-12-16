# syntax=docker/dockerfile:1.7

# Optional Playwright sidecar image for Social Browser automation (`apps/browser-worker`).
# Build from the repository root:
#   docker build -f apps/browser-worker/Dockerfile -t marketing-agent-browser-worker .
FROM node:22-bookworm-slim

ENV PNPM_HOME="/pnpm"
ENV PATH="$PNPM_HOME:$PATH"

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        chromium \
        fonts-noto-color-emoji \
        fonts-noto-core \
        imagemagick \
        openbox \
        x11-utils \
        xclip \
        xdotool \
        xvfb \
    && rm -rf /var/lib/apt/lists/* \
    && corepack enable \
    && corepack prepare pnpm@11.28.5 --activate \
    && mkdir -p /opt/marketing-agent /home/node/profile /tmp/browser-uploads \
    && chown -R node:node /opt/marketing-agent /home/node/profile /tmp/browser-uploads

WORKDIR /opt/marketing-agent

COPY --chown=node:node package.json pnpm-workspace.yaml pnpm-lock.yaml tsconfig.json tsconfig.base.json ./
COPY --chown=node:node packages/shared ./packages/shared
COPY --chown=node:node apps/browser-worker ./apps/browser-worker

USER node
RUN pnpm --filter @marketing-agent/browser-worker... install --frozen-lockfile

ENV DISPLAY=:99 \
    BROWSER_WORKER_HOST=0.0.0.0 \
    BROWSER_WORKER_PORT=4090 \
    BROWSER_EXECUTABLE=/usr/bin/chromium \
    BROWSER_PROFILE_DIR=/home/node/profile \
    BROWSER_UPLOAD_DIR=/tmp/browser-uploads

EXPOSE 4090
VOLUME ["/home/node/profile"]

ENTRYPOINT ["bash", "apps/browser-worker/entrypoint.sh"]
