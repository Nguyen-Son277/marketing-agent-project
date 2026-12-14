import { useEffect, useRef, useState } from 'react'
import type { AgentOfficeState, OfficeInteraction, OfficeRoom } from '@marketing-agent/shared'
import { OfficeMotionController, type OfficeMotionFrame } from './office-motion.ts'

export function useReducedOfficeMotion(): boolean {
  const [reduced, setReduced] = useState(() => typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches)
  useEffect(() => {
    const query = matchMedia('(prefers-reduced-motion: reduce)')
    const change = () => setReduced(query.matches)
    query.addEventListener('change', change)
    return () => query.removeEventListener('change', change)
  }, [])
  return reduced
}

export function useOfficeMotion(companyId: string, agents: readonly AgentOfficeState[], rooms: readonly OfficeRoom[], interactions: readonly OfficeInteraction[], loaded: boolean, reducedMotion: boolean): OfficeMotionFrame {
  const controller = useRef({ companyId, motion: new OfficeMotionController() })
  const inputs = useRef({ agents, rooms, reducedMotion })
  inputs.current = { agents, rooms, reducedMotion }
  if (controller.current.companyId !== companyId) controller.current = { companyId, motion: new OfficeMotionController() }
  const [frame, setFrame] = useState<OfficeMotionFrame>({ poses: {}, meetings: [] })
  useEffect(() => {
    if (!loaded) return
    controller.current.motion.ingest(interactions, Date.now())
    setFrame(controller.current.motion.frame(Date.now(), agents, rooms, reducedMotion))
  }, [companyId, interactions, loaded, agents, rooms, reducedMotion])
  useEffect(() => {
    const timer = setInterval(() => {
      if (document.hidden || !controller.current.motion.active) return
      const current = inputs.current
      setFrame(controller.current.motion.frame(Date.now(), current.agents, current.rooms, current.reducedMotion))
    }, 80)
    return () => clearInterval(timer)
  }, [companyId])
  return frame
}
