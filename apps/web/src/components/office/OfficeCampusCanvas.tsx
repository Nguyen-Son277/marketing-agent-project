import { Component, Suspense, lazy, useEffect, useRef, useState, type ReactNode } from 'react'
import type { OfficeRoom, AgentOfficeState } from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import type { OfficeActorPose } from './office-motion.ts'

const OfficeScene3D = lazy(() => import('./OfficeScene3D.tsx'))
interface OfficeCampusCanvasProps {
  readonly rooms: readonly OfficeRoom[]
  readonly agents: readonly AgentOfficeState[]
  readonly poses: Readonly<Record<string, OfficeActorPose>>
  readonly selectedRole: string | null
  readonly onSelectRoom: (role: string) => void
  readonly zoom: number
  readonly pan: { readonly x: number; readonly y: number }
  readonly viewMode: 'campus' | 'floorplan'
  readonly onPanChange: (pan: { x: number; y: number }) => void
  readonly onZoomChange: (zoom: number) => void
  readonly reducedMotion?: boolean
  readonly dimmedRoles?: readonly string[]
}
class SceneBoundary extends Component<{ children: ReactNode; fallback: ReactNode }, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() { return { failed: true } }
  render() { return this.state.failed ? this.props.fallback : this.props.children }
}
function supportsWebGL(): boolean {
  try { const canvas = document.createElement('canvas'); const gl = canvas.getContext('webgl2'); if (!gl) return false; gl.getExtension('WEBGL_lose_context')?.loseContext(); return true } catch { return false }
}
export function OfficeCampusCanvas(props: OfficeCampusCanvasProps): ReactNode {
  const { t } = useI18n()
  const surface = useRef<HTMLDivElement>(null)
  const [available, setAvailable] = useState(supportsWebGL)
  const [attempt, setAttempt] = useState(0)
  const [contextLost, setContextLost] = useState(false)
  useEffect(() => {
    const lost = (event: Event) => { event.preventDefault(); setContextLost(true) }
    const container = surface.current
    container?.addEventListener('webglcontextlost', lost, true)
    return () => container?.removeEventListener('webglcontextlost', lost, true)
  }, [])
  const retry = () => {
    setAvailable(supportsWebGL())
    setContextLost(false)
    setAttempt(value => value + 1)
  }
  const fallback = <div className="office-flat-fallback">
    <div className="office-flat-notice">
      <span key={attempt} role="status">{t('office.scene.unavailable')}</span>
      <button type="button" onClick={retry}>{t('office.scene.retry')}</button>
    </div>
    <div className="office-flat-grid">{props.agents.map(agent => <button type="button" key={agent.agentDefId} onClick={() => props.onSelectRoom(agent.role)}>
      <img src={`/office/desks/${encodeURIComponent(agent.role)}.webp`} alt="" width="300" height="240" />
      <strong>{agent.personaName || agent.displayName}</strong><span>{agent.name}</span><small>{t(`office.status.${agent.status}` as never)}</small>
    </button>)}</div>
  </div>
  const software = !available || contextLost
  return <div ref={surface} className="office-render-surface">
    <SceneBoundary key={attempt} fallback={fallback}><Suspense fallback={<div className="office-scene-loading" role="status">{t('office.scene.preparing')}</div>}><OfficeScene3D key={String(software)} {...props} software={software} onRetry={retry} /></Suspense></SceneBoundary>
  </div>
}
