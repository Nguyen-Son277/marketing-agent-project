/**
 * Cross-screen handoff helpers using company-scoped `sessionStorage`.
 *
 * Allows workflows such as SEO Content Plan -> Chat Leader and
 * SEO Content Plan -> WordPress to pass structured drafts without stuffing
 * long payloads into URL hash parameters or leaking data across companies.
 */

import type { ChatMode } from '@marketing-agent/shared'

const CHAT_PREFILL_KEY = 'ma.chatPrefill'
const CHAT_PREFILL_MODE_KEY = 'ma.chatPrefillMode'
const WORDPRESS_HANDOFF_KEY = 'ma.wpHandoff'

interface StoredChatPrefill {
  readonly companyId: string
  readonly text: string
}

interface StoredChatPrefillMode {
  readonly companyId: string
  readonly mode: ChatMode
}

export interface WordpressHandoffPayload {
  readonly resource: 'posts' | 'pages'
  readonly title: string
  readonly content: string
  readonly seoDescription?: string
  readonly canonical?: string
  readonly sourceLabel?: string
}

interface StoredWordpressHandoff {
  readonly companyId: string
  readonly payload: WordpressHandoffPayload
}

/** Store a one-shot chat prompt prefill (and optional chat mode) scoped to `companyId`. */
export function saveChatPrefill(companyId: string, text: string, mode?: ChatMode): void {
  try {
    const entry: StoredChatPrefill = { companyId, text }
    window.sessionStorage.setItem(CHAT_PREFILL_KEY, JSON.stringify(entry))
    if (mode) {
      const modeEntry: StoredChatPrefillMode = { companyId, mode }
      window.sessionStorage.setItem(CHAT_PREFILL_MODE_KEY, JSON.stringify(modeEntry))
    } else {
      window.sessionStorage.removeItem(CHAT_PREFILL_MODE_KEY)
    }
  } catch {
    // Ignore storage quota or privacy-mode errors gracefully.
  }
}

/** Read and clear a pending chat prefill if it belongs to `companyId`. */
export function consumeChatPrefill(companyId: string): string | null {
  try {
    const raw = window.sessionStorage.getItem(CHAT_PREFILL_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredChatPrefill>
    if (parsed.companyId !== companyId || typeof parsed.text !== 'string') return null
    window.sessionStorage.removeItem(CHAT_PREFILL_KEY)
    return parsed.text
  } catch {
    return null
  }
}

/** Read and clear a pending chat mode preference if it belongs to `companyId`. */
export function consumeChatPrefillMode(companyId: string): ChatMode | null {
  try {
    const raw = window.sessionStorage.getItem(CHAT_PREFILL_MODE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredChatPrefillMode>
    if (
      parsed.companyId !== companyId ||
      (parsed.mode !== 'campaign' && parsed.mode !== 'brainstorm')
    ) {
      return null
    }
    window.sessionStorage.removeItem(CHAT_PREFILL_MODE_KEY)
    return parsed.mode
  } catch {
    return null
  }
}

/** Store a one-shot WordPress draft handoff scoped to `companyId`. */
export function saveWordpressHandoff(companyId: string, payload: WordpressHandoffPayload): void {
  try {
    const entry: StoredWordpressHandoff = { companyId, payload }
    window.sessionStorage.setItem(WORDPRESS_HANDOFF_KEY, JSON.stringify(entry))
  } catch {
    // Ignore storage errors gracefully.
  }
}

/** Read and clear a pending WordPress handoff payload if it belongs to `companyId`. */
export function consumeWordpressHandoff(companyId: string): WordpressHandoffPayload | null {
  try {
    const raw = window.sessionStorage.getItem(WORDPRESS_HANDOFF_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredWordpressHandoff>
    if (parsed.companyId !== companyId || !parsed.payload || typeof parsed.payload.title !== 'string') {
      return null
    }
    window.sessionStorage.removeItem(WORDPRESS_HANDOFF_KEY)
    return parsed.payload
  } catch {
    return null
  }
}
