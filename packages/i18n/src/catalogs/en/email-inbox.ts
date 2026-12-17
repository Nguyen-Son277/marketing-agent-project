/**
 * Namespace `emailInbox` for the English catalog — IMAP customer reply inbox & AI analysis.
 */
export const en_emailInbox = {
  'nav.emailInbox': 'Email Inbox',

  'emailInbox.title': 'Customer Email Replies (IMAP)',
  'emailInbox.subtitle':
    'Safely sync customer replies from your IMAP mailbox in read-only mode, analyze sentiment and intent with AI, and send SMTP replies only when you confirm.',

  'emailInbox.status.imapConnected': 'IMAP connected',
  'emailInbox.status.imapDisconnected': 'IMAP not connected',
  'emailInbox.status.smtpConnected': 'SMTP ready to send',
  'emailInbox.status.smtpDisconnected': 'SMTP not configured',
  'emailInbox.status.lastSynced': 'Last synced: {{time}}',
  'emailInbox.status.neverSynced': 'Never synced yet',

  'emailInbox.kpi.total': 'Total synced',
  'emailInbox.kpi.unread': 'Unread',
  'emailInbox.kpi.new': 'New to triage',
  'emailInbox.kpi.highPriority': 'High priority',
  'emailInbox.kpi.replied': 'Replied',

  'emailInbox.actions.sync': 'Sync now',
  'emailInbox.actions.syncing': 'Syncing…',
  'emailInbox.actions.openSettings': 'Configure IMAP / SMTP →',
  'emailInbox.actions.analyze': 'Analyze with AI',
  'emailInbox.actions.analyzing': 'Analyzing…',
  'emailInbox.actions.reanalyze': 'Re-analyze',
  'emailInbox.actions.markRead': 'Mark read',
  'emailInbox.actions.markUnread': 'Mark unread',
  'emailInbox.actions.markReviewed': 'Mark reviewed',
  'emailInbox.actions.archive': 'Archive',
  'emailInbox.actions.restoreNew': 'Move back to New',
  'emailInbox.actions.handoffLeader': 'Send to Leader',
  'emailInbox.actions.dispatchCare': 'Assign Community Care',
  'emailInbox.actions.dispatchCrm': 'Assign Email & CRM',
  'emailInbox.actions.dispatched': 'Dispatched customer reply task to {{role}} in AI Office.',
  'emailInbox.actions.sendReply': 'Send reply via SMTP',
  'emailInbox.actions.sendingReply': 'Sending…',
  'emailInbox.actions.useSuggestedReply': 'Insert AI suggestion',
  'emailInbox.actions.copyDraft': 'Copy draft',

  'emailInbox.sync.done': 'Sync finished: {{count}} new emails.',
  'emailInbox.sync.partialError': 'Sync finished ({{count}} new emails) with errors: {{error}}',

  'emailInbox.filter.searchPlaceholder': 'Search sender, email, subject, body…',
  'emailInbox.filter.allStatuses': 'All statuses',
  'emailInbox.filter.unreadOnly': 'Unread only',
  'emailInbox.filter.hideAutoReply': 'Hide auto-replies',
  'emailInbox.filter.allSentiments': 'All sentiments',
  'emailInbox.filter.allIntents': 'All intents',

  'emailInbox.status.new': 'New',
  'emailInbox.status.reviewed': 'Reviewed',
  'emailInbox.status.replied': 'Replied',
  'emailInbox.status.archived': 'Archived',

  'emailInbox.sentiment.positive': 'Positive',
  'emailInbox.sentiment.neutral': 'Neutral',
  'emailInbox.sentiment.negative': 'Negative',
  'emailInbox.sentiment.urgent': 'Urgent',

  'emailInbox.intent.interested': 'Interested / Sales',
  'emailInbox.intent.question': 'Question',
  'emailInbox.intent.pricing': 'Pricing inquiry',
  'emailInbox.intent.complaint': 'Complaint',
  'emailInbox.intent.unsubscribe': 'Unsubscribe',
  'emailInbox.intent.out_of_office': 'Out of office',
  'emailInbox.intent.other': 'Other',

  'emailInbox.priority.high': 'High priority',
  'emailInbox.priority.medium': 'Medium priority',
  'emailInbox.priority.low': 'Low priority',

  'emailInbox.badge.autoReply': 'Auto-reply',
  'emailInbox.badge.campaignContact': 'CampaignLoop contact',
  'emailInbox.badge.unread': 'Unread',
  'emailInbox.badge.attachments': '{{n}} attachments',

  'emailInbox.empty.notConfigured':
    'No Email IMAP connection is configured for this company yet. Add an Email IMAP integration under Settings → Integrations to receive and analyze customer replies.',
  'emailInbox.empty.noMessages':
    'No emails match the current filters. Click "Sync now" to fetch recent emails from your IMAP mailbox.',
  'emailInbox.empty.selectMessage': 'Select an email on the left to inspect its full content and AI analysis.',

  'emailInbox.detail.from': 'From',
  'emailInbox.detail.to': 'To',
  'emailInbox.detail.receivedAt': 'Received',
  'emailInbox.detail.folder': 'Folder',
  'emailInbox.detail.attachments': 'Attachments (metadata only, never auto-opened)',
  'emailInbox.detail.bodyTitle': 'Email body (safe plain text)',
  'emailInbox.detail.emptyBody': '(This email has no plain-text body.)',
  'emailInbox.detail.threadTitle': 'Other messages in this thread ({{n}})',
  'emailInbox.detail.contactMatched': 'Matched CampaignLoop contact: {{name}} ({{consent}})',

  'emailInbox.analysis.title': 'AI Reply Analysis',
  'emailInbox.analysis.empty':
    'No AI analysis yet for this email. Click "Analyze with AI" to summarize, classify sentiment/intent, and draft an on-brand reply.',
  'emailInbox.analysis.summary': 'Summary',
  'emailInbox.analysis.suggestedReply': 'AI suggested reply',
  'emailInbox.analysis.meta': 'Analyzed by {{by}} at {{time}}',

  'emailInbox.reply.title': 'Compose & send customer reply',
  'emailInbox.reply.subjectLabel': 'Reply subject',
  'emailInbox.reply.bodyLabel': 'Reply message',
  'emailInbox.reply.bodyPlaceholder': 'Write your reply or click "Analyze with AI" to draft a suggested response…',
  'emailInbox.reply.needSmtp':
    'Configure an Email SMTP integration under Settings → Integrations to send replies directly. You can still copy the draft to send externally.',
  'emailInbox.reply.sentBanner': 'Reply sent via SMTP at {{time}}.',
  'emailInbox.reply.confirmTitle': 'Confirm sending customer email',
  'emailInbox.reply.confirmBody':
    'Are you sure you want to send this reply to "{{to}}" with subject "{{subject}}" via SMTP right now?',
  'emailInbox.reply.sentSuccess': 'Reply sent to {{to}} successfully.',
  'emailInbox.reply.readOnlyHint': 'Only company owners, admins, or members can sync, analyze, or send email replies.',
} as const
