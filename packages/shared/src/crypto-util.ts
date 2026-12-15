/**
 * Utilities that depend on `node:crypto`.
 *
 * Kept separate from `util.ts` because `util.ts` is imported by the web client
 * (token estimates, string truncation), while `node:crypto` is unavailable in
 * browsers. Everything here is server-only.
 */
import { createHash, randomBytes, randomUUID } from 'node:crypto'

/** Generate a random UUID v4 identifier. */
export const newId = (): string => randomUUID()

/** Generate a human-readable prefixed ID (e.g. `task_1f2c…`) to make logs easier to scan. */
export function prefixedId(prefix: string): string {
  return `${prefix}_${randomUUID().replaceAll('-', '').slice(0, 24)}`
}

/** Content checksum used to detect unchanged documents in the knowledge index. */
export const sha256 = (input: string | Buffer): string =>
  createHash('sha256').update(input).digest('hex')

/** Cryptographically secure random token for session authentication. */
export const randomToken = (bytes = 32): string => randomBytes(bytes).toString('base64url')
