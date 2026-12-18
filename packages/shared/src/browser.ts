/**
 * Browser-safe entry point.
 *
 * Why this exists separately from `index.ts`: `index.ts` re-exports `crypto-util.ts`
 * (which imports `node:crypto`), so any value import from this package would pull
 * `node:crypto` into the browser bundle and break the web build. Only pure modules
 * are re-exported here:
 *
 *  - `domain.ts`  — dependency-free constants and union types
 *  - `api.ts`     — API contracts (types plus a route table)
 *  - `errors.ts`  — AppError, usable on both client and server
 *  - `schemas.ts` — Zod validation schemas (browser-compatible)
 *  - `types.ts`   — TypeScript types only (erased at compile time)
 *  - `util.ts`    — pure utilities with no `node:*` imports
 *
 * Never add `crypto-util.ts` here. The web UI does not generate IDs or hash content;
 * delegate those operations to the server when needed.
 */
export * from './domain.ts'
export * from './errors.ts'
export * from './schemas.ts'
export * from './types.ts'
export * from './util.ts'
export * from './api.ts'
export * from './workflow.ts'
export * from './notifications.ts'
export * from './chat-attachments.ts'
export * from './social-browser.ts'
export * from './wordpress.ts'
export * from './office.ts'

export * from './skills.ts'
export * from './content.ts'
export * from './gsc.ts'
export * from './email-inbox.ts'
export * from './ideas.ts'
export * from './deliverables.ts'
