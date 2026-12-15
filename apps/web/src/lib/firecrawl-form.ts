/** Form helpers that assemble Firecrawl integration configuration without exposing raw JSON. */
import { firecrawlConfigSchema } from '@marketing-agent/shared'

/** Validate and build a normalized Firecrawl configuration payload. */
export function buildFirecrawlConfig(apiKey: string, baseUrl: string) {
  const config = { apiKey: apiKey.trim(), ...(baseUrl.trim() ? { baseUrl: baseUrl.trim().replace(/\/+$/, '') } : {}) }
  return firecrawlConfigSchema.safeParse(config)
}

/** Return a locale-independent connection name so upserts never duplicate rows across locales. */
export function firecrawlConnectionName(name: string): string {
  return name.trim() || 'Firecrawl'
}
