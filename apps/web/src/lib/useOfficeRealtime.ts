/**
 * Real-time SSE (Server-Sent Events) connection hook for the 3D AI Office.
 * Automatically synchronizes office state on incoming events and falls back to
 * periodic polling with exponential backoff reconnect when the stream drops.
 */
import { useEffect, useRef, useState, useCallback } from 'react'
import type { OfficeInteraction } from '@marketing-agent/shared'
import { parseOfficeInteractionEvent } from './office-events.ts'

/** Configuration options for {@link useOfficeRealtime}. */
export interface UseOfficeRealtimeOptions {
  readonly companyId: string | null
  readonly onRefresh: () => void
  readonly onInteraction?: (interaction: OfficeInteraction) => void
  readonly pollIntervalMs?: number
}

/** Live transport status for the AI Office event stream. */
export type ConnectionStatus = 'connected' | 'connecting' | 'reconnecting' | 'polling'

/** Subscribe to company office SSE updates with automatic polling fallback. */
export function useOfficeRealtime({
  companyId,
  onRefresh,
  onInteraction,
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

  const manualRefresh = useCallback(() => {
    refreshRef.current()
  }, [])

  useEffect(() => {
    if (!companyId) return

    let isMounted = true
    let source: EventSource | null = null
    let pollTimer: ReturnType<typeof setInterval> | null = null
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null
    let reconnectAttempts = 0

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
            // Ignore initial heartbeat connection event
            if (data?.type === 'office.connected') {
              setConnectionStatus('connected')
              return
            }
          } catch {
            // Plain text heartbeat ping
          }
          refreshRef.current()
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
    }
  }, [companyId, pollIntervalMs])

  return { connectionStatus, lastEventAt, manualRefresh }
}
