import { memo, useCallback } from 'react'
import type { AgentOfficeState, OfficeRoom } from '@marketing-agent/shared'
import type { OfficeActorPose } from '../office-motion.ts'
import { useI18n } from '../../../lib/i18n.tsx'

/** Normal React DOM, not an independent portal root: every actor always has a label. */
export const OfficeActorLabel = memo(function OfficeActorLabel({ agent, room, pose, selected, dimmed, elements, onSelect }: {
  agent: AgentOfficeState
  room?: OfficeRoom
  pose?: OfficeActorPose
  selected: boolean
  dimmed: boolean
  elements: Map<string, HTMLDivElement>
  onSelect: (role: string) => void
}) {
  const { t, locale } = useI18n()
  const register = useCallback((element: HTMLDivElement | null) => {
    if (element) elements.set(agent.role, element)
    else elements.delete(agent.role)
  }, [elements, agent.role])
  const name = agent.personaName || agent.displayName
  const offline = pose?.mode === 'offline' || agent.status === 'offline'
  const roomName = room ? (locale === 'en' ? room.nameEn : room.nameVi) : null
  return <div ref={register} className="office-scene-label-anchor" data-actor-role={agent.role}>
    <button type="button" className={`office-scene-person-label${selected ? ' is-selected' : ''}${offline ? ' is-offline' : ''}${dimmed ? ' is-dimmed' : ''}`} onPointerDown={event => event.stopPropagation()} onClick={event => { event.stopPropagation(); onSelect(agent.role) }} title={[`${name} · ${agent.displayName}`, roomName].filter(Boolean).join(' · ')}>
      <span className={`office-scene-presence office-scene-presence--${offline ? 'offline' : agent.status}`} /><span>{name}</span>{pose?.mode === 'talking' && <span className="office-scene-talk-mark" aria-label={t('office.scene.talking')}>···</span>}
    </button>
{room && roomName && <span className="office-scene-room-label" aria-hidden="true" style={{ borderLeftColor: room.themeColor }}>{roomName}</span>}
  </div>
})
