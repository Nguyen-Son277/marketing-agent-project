/** Role → emoji used by the personnel dock and the desk drawer.
 * Kept apart from the avatar component so deleting an unused visual does not
 * drag the icon map (and its consumers) along with it. */
export const ROLE_ICONS: Record<string, string> = {
  'marketing-leader': '👔',
  'market-research': '🔭',
  'content-writer': '✍️',
  'seo-technical': '⚙️',
  'web-technical': '💻',
  'social-media': '📱',
  'paid-media': '🎯',
  'email-crm': '💌',
  'design-video': '🎨',
  analytics: '📊',
  'community-care': '🤝',
}

export const DEFAULT_ROLE_ICON = '🤖'

/** Every status the office can show, in the order the filter offers them. */
export const OFFICE_FILTER_STATUSES = ['working', 'reviewing', 'blocked', 'idle', 'offline'] as const
export type OfficeFilterStatus = 'all' | (typeof OFFICE_FILTER_STATUSES)[number]
