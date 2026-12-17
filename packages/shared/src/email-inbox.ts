/**
 * Shared domain constants and API contracts for IMAP Customer Email Inbox.
 */

export const INBOUND_EMAIL_STATUSES = ['new', 'reviewed', 'replied', 'archived'] as const
export type InboundEmailStatus = (typeof INBOUND_EMAIL_STATUSES)[number]

export const INBOUND_EMAIL_SENTIMENTS = ['positive', 'neutral', 'negative', 'urgent'] as const
export type InboundEmailSentiment = (typeof INBOUND_EMAIL_SENTIMENTS)[number]

export const INBOUND_EMAIL_INTENTS = [
  'interested',
  'question',
  'pricing',
  'complaint',
  'unsubscribe',
  'out_of_office',
  'other',
] as const
export type InboundEmailIntent = (typeof INBOUND_EMAIL_INTENTS)[number]

export const INBOUND_EMAIL_PRIORITIES = ['high', 'medium', 'low'] as const
export type InboundEmailPriority = (typeof INBOUND_EMAIL_PRIORITIES)[number]

export interface InboundEmailAttachmentMeta {
  readonly filename: string
  readonly mimeType: string
  readonly sizeBytes?: number | null
}

export interface InboundEmailView {
  readonly id: string
  readonly companyId: string
  readonly integrationId: string
  readonly folder: string
  readonly imapUid: number
  readonly messageId: string | null
  readonly inReplyTo: string | null
  readonly threadKey: string
  readonly fromName: string | null
  readonly fromEmail: string
  readonly toEmails: readonly string[]
  readonly subject: string
  readonly snippet: string
  readonly attachments: readonly InboundEmailAttachmentMeta[]
  readonly receivedAt: string
  readonly syncedAt: string
  readonly isRead: boolean
  readonly isAutoReply: boolean
  readonly status: InboundEmailStatus
  readonly matchedContactId: string | null
  readonly sentiment: InboundEmailSentiment | null
  readonly intent: InboundEmailIntent | null
  readonly priority: InboundEmailPriority | null
  readonly analysisSummary: string | null
  readonly suggestedReply: string | null
  readonly analyzedAt: string | null
  readonly analyzedBy: string | null
  readonly repliedAt: string | null
}

export interface InboundEmailDetail extends InboundEmailView {
  readonly bodyText: string
  readonly references: readonly string[]
  readonly lastReplyBody: string | null
  readonly matchedContactName: string | null
  readonly matchedContactConsent: string | null
  readonly thread: readonly InboundEmailView[]
}

export interface EmailImapCursorView {
  readonly integrationId: string
  readonly integrationName: string
  readonly folder: string
  readonly lastUid: number
  readonly lastSyncedAt: string | null
  readonly lastError: string | null
  readonly totalSynced: number
}

export interface EmailInboxCounts {
  readonly total: number
  readonly unread: number
  readonly newCount: number
  readonly highPriority: number
  readonly analyzed: number
  readonly replied: number
}

export interface EmailInboxStatusResponse {
  readonly imapConnected: boolean
  readonly smtpConnected: boolean
  readonly cursors: readonly EmailImapCursorView[]
  readonly counts: EmailInboxCounts
}

export interface EmailInboxListResponse {
  readonly items: readonly InboundEmailView[]
  readonly total: number
}

export interface EmailInboxDetailResponse {
  readonly email: InboundEmailDetail
}

export interface EmailInboxSyncResponse {
  readonly syncedAccounts: number
  readonly newCount: number
  readonly lastSyncedAt: string
  readonly errors: readonly string[]
}

export interface EmailInboxAnalyzeResponse {
  readonly email: InboundEmailDetail
  readonly costUsd: number
  readonly agentRole: string
}

export interface EmailInboxReplyResponse {
  readonly email: InboundEmailDetail
  readonly sent: boolean
}
