#!/usr/bin/env bash
#
# Container entrypoint for the Rust Marketing Agent server.
#
# Commands:
#   start       (default) ensure built-in agent/skill catalog is seeded, then start HTTP server
#   seed        run the catalog/company seed subcommand and exit
#   grant-admin promote an existing user email to approved system admin
#   index       index Markdown knowledge directories for all companies under KB_ROOT
#   shell       launch an interactive bash shell for troubleshooting
set -euo pipefail

BIN="/usr/local/bin/marketing-agent"

log() {
  printf '[entrypoint] %s\n' "$*"
}

require_env() {
  local name="$1"
  if [ -z "${!name:-}" ]; then
    log "ERROR: missing required environment variable ${name}. See .env.example."
    exit 1
  fi
}

ensure_catalog_seeded() {
  log "Ensuring built-in agent and skill catalog is up to date..."
  "${BIN}" seed
}

index_all_companies() {
  log "Indexing company knowledge base directories under ${KB_ROOT:-/data/companies}..."
  "${BIN}" kb-index --all "$@"
}

case "${1:-start}" in
  start)
    require_env APP_SECRET
    ensure_catalog_seeded
    log "Starting Marketing Agent server on ${HOST:-0.0.0.0}:${PORT:-3000}"
    exec "${BIN}" serve
    ;;
  seed)
    require_env APP_SECRET
    exec "${BIN}" seed "${@:2}"
    ;;
  grant-admin)
    require_env APP_SECRET
    exec "${BIN}" grant-admin "${@:2}"
    ;;
  index)
    require_env APP_SECRET
    index_all_companies "${@:2}"
    ;;
  shell)
    exec bash
    ;;
  *)
    log "Unknown command: $1"
    log "Usage: start | seed | grant-admin <email> | index | shell"
    exit 2
    ;;
esac
