import { agentMessageEventPayloadSchema, type OfficeInteraction } from '@marketing-agent/shared'

/** Fail closed for malformed or cross-company event data; never infer a peer exchange. */
export function parseOfficeInteractionEvent(raw: string, companyId: string): OfficeInteraction | null {
  try {
    const event = JSON.parse(raw)
    if (event?.type !== 'agent.message' || event.companyId !== companyId) return null
    const parsed = agentMessageEventPayloadSchema.safeParse(event.payload)
    return parsed.success ? parsed.data : null
  } catch { return null }
}
