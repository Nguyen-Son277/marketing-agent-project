/**
 * Real-time SSE (Server-Sent Events) connection hook for the AI Office.
 * Automatically synchronizes office state on incoming events, forwards
 * zero-latency metadata telemetry for the live workflow canvas, and falls back
 * to periodic polling with exponential backoff reconnect when the stream drops.
 */
import { useEffect, useRef, useState, useCallback } from 'react'
import type { OfficeInteraction } from '@marketing-agent/shared'
import { parseOfficeInteractionEvent } from './office-events.ts'

/** Metadata-only real-time telemetry frame extracted from `/office/stream`. */
export interface OfficeLiveTelemetryEvent {
  readonly id: string
  readonly type: string
  readonly at: string
  readonly runId?: string
  readonly role?: string
  readonly toolName?: string
  readonly toolOk?: boolean
  readonly model?: string
  readonly taskId?: string
  readonly taskTitle?: string
  readonly status?: string
  readonly from?: string
  readonly to?: string
  readonly kind?: string
}

/** Allowed SSE event types surfaced on the live AI Office workflow canvas. */
const TELEMETRY_EVENT_TYPES = new Set([
  'run.started',
  'run.finished',
  'run.retrying',
  'model.started',
  'model.finished',
  'tool.started',
  'tool.finished',
  'agent.started',
  'agent.message',
  'task.updated',
  'plan.created',
  'review.completed',
  'report.created',
  'leader.thinking',
  'leader.replied',
  'office.ping',
])

function readStr(obj: Record<string, unknown>, ...keys: string[]): string | undefined {
  for (const key of keys) {
    const val = obj[key]
    if (typeof val === 'string' && val.trim().length > 0) return val.trim()
  }
  return undefined
}

/**
 * Parses a metadata-only telemetry event from `/office/stream`.
 * Enforces strict `companyId` scoping and never forwards message bodies (`contentMd`).
 */
export function parseOfficeTelemetryEvent(raw: string, companyId: string): OfficeLiveTelemetryEvent | null {
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>
    const type = typeof parsed?.type === 'string' ? parsed.type : ''
    if (!TELEMETRY_EVENT_TYPES.has(type)) return null
    if (parsed.companyId !== companyId) return null
    const payload =
      typeof parsed.payload === 'object' && parsed.payload !== null
        ? (parsed.payload as Record<string, unknown>)
        : {}
    const at = typeof parsed.at === 'string' && parsed.at.length > 0 ? parsed.at : new Date().toISOString()
    const runId = readStr(payload, 'runId')
    const role =
      readStr(payload, 'agentRole', 'role', 'assigneeRole') ??
      (type === 'leader.thinking' || type === 'leader.replied' ? 'marketing-leader' : undefined)
    const toolName = readStr(payload, 'toolName', 'tool')
    const toolOk = typeof payload.ok === 'boolean' ? payload.ok : undefined
    const model = readStr(payload, 'model', 'modelId')
    const taskId = readStr(payload, 'taskId')
    const taskTitle = readStr(payload, 'title')
    const status = readStr(payload, 'status', 'verdict')
    const from = readStr(payload, 'from')
    const to = readStr(payload, 'to')
    const kind = readStr(payload, 'kind')
    const msgId = readStr(payload, 'messageId', 'toolInvocationId', 'callId')
    const id = `${type}:${msgId ?? runId ?? taskId ?? role ?? ''}:${at}`
    return {
      id,
      type,
      at,
      ...(runId ? { runId } : {}),
      ...(role ? { role } : {}),
      ...(toolName ? { toolName } : {}),
      ...(toolOk !== undefined ? { toolOk } : {}),
      ...(model ? { model } : {}),
      ...(taskId ? { taskId } : {}),
      ...(taskTitle ? { taskTitle } : {}),
      ...(status ? { status } : {}),
      ...(from ? { from } : {}),
      ...(to ? { to } : {}),
      ...(kind ? { kind } : {}),
    }
  } catch {
    return null
  }
}

/** Configuration options for {@link useOfficeRealtime}. */
export interface UseOfficeRealtimeOptions {
  readonly companyId: string | null
  readonly onRefresh: () => void
  readonly onInteraction?: (interaction: OfficeInteraction) => void
  readonly onTelemetry?: (event: OfficeLiveTelemetryEvent) => void
  readonly pollIntervalMs?: number
}

/** Live transport status for the AI Office event stream. */
export type ConnectionStatus = 'connected' | 'connecting' | 'reconnecting' | 'polling'

/** Subscribe to company office SSE updates with automatic polling fallback. */
export function useOfficeRealtime({
  companyId,
  onRefresh,
  onInteraction,
  onTelemetry,
  pollIntervalMs = 8000,
}: UseOfficeRealtimeOptions): {
  connectionStatus: ConnectionStatus
  lastEventAt: Date | null
  manualRefresh: () => void
} {
  const [connectionStatus, setConnectionStatus] = useState<ConnectionStatus>('connecting')
  const [lastEventAt, setLastEventAt] = useState<Date | null>(null)
  const refreshRef = useRef(onRefresh)
  refreshRef.current = onRefresh
  const interactionRef = useRef(onInteraction)
  interactionRef.current = onInteraction
  const telemetryRef = useRef(onTelemetry)
  telemetryRef.current = onTelemetry

  const manualRefresh = useCallback(() => {
    refreshRef.current()
  }, [])

  useEffect(() => {
    if (!companyId) return

    let isMounted = true
    let source: EventSource | null = null
    let pollTimer: ReturnType<typeof setInterval> | null = null
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null
    let refreshDebounce: ReturnType<typeof setTimeout> | null = null
    let reconnectAttempts = 0

    const scheduleRefresh = () => {
      if (refreshDebounce) clearTimeout(refreshDebounce)
      refreshDebounce = setTimeout(() => {
        refreshDebounce = null
        if (isMounted) refreshRef.current()
      }, 220)
    }

    const startPolling = () => {
      if (pollTimer) return
      setConnectionStatus('polling')
      pollTimer = setInterval(() => {
        if (isMounted) refreshRef.current()
      }, pollIntervalMs)
    }

    const stopPolling = () => {
      if (pollTimer) {
        clearInterval(pollTimer)
        pollTimer = null
      }
    }

    const connectSSE = () => {
      if (!isMounted) return
      setConnectionStatus(reconnectAttempts > 0 ? 'reconnecting' : 'connecting')

      try {
        source = new EventSource(`/api/companies/${encodeURIComponent(companyId)}/office/stream`, {
          withCredentials: true,
        })

        source.onopen = () => {
          if (!isMounted) return
          reconnectAttempts = 0
          stopPolling()
          setConnectionStatus('connected')
          setLastEventAt(new Date())
          refreshRef.current()
        }

        source.onmessage = (event) => {
          if (!isMounted) return
          setLastEventAt(new Date())
          try {
            const data = JSON.parse(event.data)
            if (data?.companyId && data.companyId !== companyId) return
            const interaction = parseOfficeInteractionEvent(event.data, companyId)
            if (interaction) interactionRef.current?.(interaction)
            const telemetry = parseOfficeTelemetryEvent(event.data, companyId)
            if (telemetry) telemetryRef.current?.(telemetry)
            // Ignore initial heartbeat connection event
            if (data?.type === 'office.connected') {
              setConnectionStatus('connected')
              return
            }
          } catch {
            // Plain text heartbeat ping
          }
          scheduleRefresh()
        }

        source.onerror = () => {
          if (!isMounted) return
          source?.close()
          source = null
          startPolling()

          // Schedule reconnect with exponential backoff
          reconnectAttempts++
          const delay = Math.min(3000 * Math.pow(1.5, reconnectAttempts), 20000)
          reconnectTimer = setTimeout(() => {
            if (isMounted) connectSSE()
          }, delay)
        }
      } catch {
        startPolling()
      }
    }

    connectSSE()

    return () => {
      isMounted = false
      if (source) source.close()
      if (pollTimer) clearInterval(pollTimer)
      if (reconnectTimer) clearTimeout(reconnectTimer)
      if (refreshDebounce) clearTimeout(refreshDebounce)
    }
  }, [companyId, pollIntervalMs])

  return { connectionStatus, lastEventAt, manualRefresh }
}
