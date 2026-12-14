import { memo, useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react'
import { Canvas, useFrame, useThree } from '@react-three/fiber'
import { Color, MathUtils, Object3D, OrthographicCamera, SRGBColorSpace, Vector3 } from 'three'
import type { OfficeRoom, AgentOfficeState } from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import { getOfficeHome, type OfficeActorPose } from './office-motion.ts'
import { OfficeHuman } from './scene/OfficeHuman.tsx'
import { OfficeActorLabel } from './scene/OfficeActorLabel.tsx'
import { Line } from '@react-three/drei'
import { CampusEnvironment, RoomPlatform, Workstation } from './scene/OfficeFurnishings.tsx'
import { createOfficeRenderer } from './scene/office-cpu-renderer.ts'
import './office-scene.css'

export interface OfficeScene3DProps {
  readonly software?: boolean
  readonly onRetry?: () => void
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
interface Bounds { minX: number; maxX: number; minZ: number; maxZ: number }
function sceneBounds(rooms: readonly OfficeRoom[]): Bounds {
  if (rooms.length === 0) return { minX: 1, maxX: 12, minZ: 1, maxZ: 11 }
  return { minX: Math.min(...rooms.map(room => room.gridX / 100)), maxX: Math.max(...rooms.map(room => (room.gridX + room.width) / 100)), minZ: Math.min(...rooms.map(room => room.gridY / 100)), maxZ: Math.max(...rooms.map(room => (room.gridY + room.height) / 100)) }
}

/** Pixels-per-world-unit fit. Pan remains in screen pixels, like the toolbar contract. */
function CameraRig({ bounds, zoom, pan, viewMode, reducedMotion }: { bounds: Bounds; zoom: number; pan: { readonly x: number; readonly y: number }; viewMode: 'campus' | 'floorplan'; reducedMotion: boolean }) {
  const { camera, size, invalidate } = useThree()
  const initialized = useRef(false)
  const target = useMemo(() => new Vector3(), [])
  const offset = useMemo(() => new Vector3(), [])
  const right = useMemo(() => new Vector3(), [])
  const up = useMemo(() => new Vector3(), [])
  const desiredPosition = useMemo(() => new Vector3(), [])
  const forward = useMemo(() => new Vector3(), [])
  const worldUp = useMemo(() => new Vector3(0, 1, 0), [])
  const currentDirection = useMemo(() => new Vector3(), [])
  const desiredDirection = useMemo(() => new Vector3(), [])
  const aim = useMemo(() => new Vector3(), [])
  useEffect(() => { invalidate() }, [bounds, zoom, pan, viewMode, invalidate])
  useFrame((_, delta) => {
    if (!(camera instanceof OrthographicCamera)) return
    const centerX = (bounds.minX + bounds.maxX) / 2
    const centerZ = (bounds.minZ + bounds.maxZ) / 2
    const isPlan = viewMode === 'floorplan'
    forward.set(isPlan ? 0 : 10, isPlan ? 24 : 18, isPlan ? 0.001 : -14).normalize()
    if (isPlan) { right.set(1, 0, 0); up.set(0, 0, -1) }
    else { right.crossVectors(worldUp, forward).normalize(); up.crossVectors(forward, right).normalize() }
    const width = bounds.maxX - bounds.minX + 1.5
    const depth = bounds.maxZ - bounds.minZ + 1.5
    const projectedWidth = Math.abs(right.x) * width + Math.abs(right.z) * depth
    const projectedHeight = Math.abs(up.x) * width + Math.abs(up.z) * depth + (isPlan ? 0.8 : 2.3)
    const fit = Math.min(size.width / projectedWidth, size.height / projectedHeight) * 0.92
    const nextZoom = Math.max(1, fit * MathUtils.clamp(zoom, 0.45, 2.2))
    offset.copy(right).multiplyScalar(-pan.x / nextZoom).addScaledVector(up, pan.y / nextZoom)
    target.set(centerX, 0.25, centerZ).add(offset)
    desiredPosition.copy(target).addScaledVector(forward, 27)
    const smoothing = reducedMotion || !initialized.current ? 1 : 1 - Math.exp(-delta * 9)
    camera.position.lerp(desiredPosition, smoothing)
    camera.zoom = MathUtils.lerp(camera.zoom, nextZoom, smoothing)
    // Smooth camera tilt without an orbit control competing with controlled pan/zoom.
    camera.getWorldDirection(currentDirection)
    desiredDirection.copy(target).sub(camera.position).normalize()
    currentDirection.lerp(desiredDirection, smoothing).normalize()
    aim.copy(camera.position).add(currentDirection)
    camera.lookAt(aim)
    camera.updateProjectionMatrix()
    initialized.current = true
  })
  return null
}

function OfficeWorld({ rooms, agents, poses, selectedRole, onSelectRoom, zoom, pan, viewMode, reducedMotion, dimmedRoles, canSelect, dark, labelElements }: OfficeScene3DProps & { reducedMotion: boolean; canSelect: () => boolean; dark: boolean; labelElements: Map<string, HTMLDivElement> }) {
  const bounds = useMemo(() => sceneBounds(rooms), [rooms])
  const agentByRole = useMemo(() => new Map(agents.map(agent => [agent.role, agent])), [agents])
  const sunTarget = useMemo(() => { const target = new Object3D(); target.position.set((bounds.minX + bounds.maxX) / 2, 0, (bounds.minZ + bounds.maxZ) / 2); return target }, [bounds])
  const staticConnections = useMemo(() => {
    if (!reducedMotion) return []
    const seen = new Set<string>()
    return Object.entries(poses).flatMap(([role, pose]) => {
      const partner = pose.partnerRole ? poses[pose.partnerRole] : undefined
      if (!partner || !pose.partnerRole) return []
      const key = [role, pose.partnerRole].sort().join(':')
      if (seen.has(key)) return []
      seen.add(key)
      return [{ key, points: [[pose.position[0], 0.16, pose.position[2]], [partner.position[0], 0.16, partner.position[2]]] as [number, number, number][] }]
    })
  }, [poses, reducedMotion])
  return <>
    <color attach="background" args={[dark ? '#151e2b' : '#edf2f1']} />
    <ambientLight intensity={dark ? 0.95 : 1.25} color={dark ? '#bacce8' : '#e6eef6'} />
    <hemisphereLight args={[dark ? '#d5def4' : '#fff9e9', dark ? '#394b60' : '#b1bdb1', dark ? 1.15 : 1.6]} />
    <primitive object={sunTarget} />
    <directionalLight target={sunTarget} position={[bounds.minX - 5, 18, bounds.minZ + 5]} intensity={2.5} color="#fff5e1" castShadow shadow-mapSize={[2048, 2048]} shadow-camera-left={-18} shadow-camera-right={18} shadow-camera-top={18} shadow-camera-bottom={-18} shadow-camera-near={0.1} shadow-camera-far={60} shadow-bias={-0.0004} shadow-normalBias={0.025} shadow-radius={4} />
    <directionalLight target={sunTarget} position={[bounds.maxX + 8, 10, bounds.maxZ]} intensity={0.7} color="#cddff7" />
    <CameraRig bounds={bounds} zoom={zoom} pan={pan} viewMode={viewMode} reducedMotion={reducedMotion} />
    <CampusEnvironment bounds={bounds} dark={dark} />
    {staticConnections.map(connection => <Line key={connection.key} points={connection.points} color={dark ? '#9ebff0' : '#648dbb'} lineWidth={1.5} transparent opacity={0.65} dashed dashSize={0.13} gapSize={0.09} />)}
    {rooms.map(room => {
      const agent = agentByRole.get(room.role)
      const selected = room.role === selectedRole
      const dimmed = dimmedRoles?.includes(room.role) ?? false
      return <group key={room.id}>
        <RoomPlatform room={room} selected={selected} dark={dark} dimmed={dimmed} onSelect={() => onSelectRoom(room.role)} canSelect={canSelect} />
        <Workstation room={room} agent={agent} />
        {agent && <OfficeHuman agent={agent} pose={poses[agent.role] ?? { position: getOfficeHome(room), heading: 0, mode: agent.status === 'offline' ? 'offline' : agent.status === 'working' ? 'working' : 'idle' }} selected={selected} labelElements={labelElements} reducedMotion={reducedMotion} onSelect={() => onSelectRoom(room.role)} canSelect={canSelect} />}
      </group>
    })}
  </>
}

function SoftwareFrames() {
  const invalidate = useThree(state => state.invalidate)
  useEffect(() => {
    const timer = window.setInterval(() => invalidate(), 80)
    return () => window.clearInterval(timer)
  }, [invalidate])
  return null
}

/** Lazy-loaded WebGL campus. The parent owns its error/fallback boundary. */
const OfficeScene3D = memo(function OfficeScene3D(props: OfficeScene3DProps) {
  const { t } = useI18n()
  const { software } = props
  const viewport = useRef<HTMLDivElement>(null)
  const labelElements = useMemo(() => new Map<string, HTMLDivElement>(), [])
  const roomByRole = useMemo(() => new Map(props.rooms.map(room => [room.role, room])), [props.rooms])
  const [dark, setDark] = useState(() => typeof document !== 'undefined' && document.documentElement.dataset.theme === 'dark')
  const [visible, setVisible] = useState(() => typeof document === 'undefined' || document.visibilityState !== 'hidden')
  useEffect(() => {
    const root = document.documentElement
    const readTheme = () => setDark(root.dataset.theme === 'dark')
    const readVisibility = () => setVisible(document.visibilityState !== 'hidden')
    const observer = new MutationObserver(readTheme)
    observer.observe(root, { attributes: true, attributeFilter: ['data-theme'] })
    document.addEventListener('visibilitychange', readVisibility)
    readTheme()
    readVisibility()
    return () => { observer.disconnect(); document.removeEventListener('visibilitychange', readVisibility) }
  }, [])
  const pointers = useRef(new Map<number, { x: number; y: number }>())
  const gesture = useRef({ x: 0, y: 0, panX: 0, panY: 0, distance: 0, zoom: 1, dragged: false })
  const latestProps = useRef(props)
  latestProps.current = props
  const canSelect = useCallback(() => !gesture.current.dragged, [])
  useEffect(() => {
    const element = viewport.current
    if (!element) return
    const wheel = (event: WheelEvent) => {
      event.preventDefault()
      const current = latestProps.current
      current.onZoomChange(MathUtils.clamp(current.zoom * Math.exp(-event.deltaY * 0.0015), 0.45, 2.2))
    }
    element.addEventListener('wheel', wheel, { passive: false })
    return () => element.removeEventListener('wheel', wheel)
  }, [])
  const pointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if ((event.target as HTMLElement).closest('button') || (event.pointerType === 'mouse' && event.button !== 0)) return
    pointers.current.set(event.pointerId, { x: event.clientX, y: event.clientY })
    const points = [...pointers.current.values()]
    gesture.current = { x: event.clientX, y: event.clientY, panX: props.pan.x, panY: props.pan.y, distance: points.length === 2 ? Math.hypot(points[0]!.x - points[1]!.x, points[0]!.y - points[1]!.y) : 0, zoom: props.zoom, dragged: points.length > 1 }
  }
  const pointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!pointers.current.has(event.pointerId)) return
    pointers.current.set(event.pointerId, { x: event.clientX, y: event.clientY })
    const start = gesture.current
    if (pointers.current.size === 2 && start.distance > 0) {
      const points = [...pointers.current.values()]
      const distance = Math.hypot(points[0]!.x - points[1]!.x, points[0]!.y - points[1]!.y)
      start.dragged = true
      if (!event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.setPointerCapture(event.pointerId)
      props.onZoomChange(MathUtils.clamp(start.zoom * distance / start.distance, 0.45, 2.2))
      return
    }
    const dx = event.clientX - start.x
    const dy = event.clientY - start.y
    if (Math.hypot(dx, dy) > 5) start.dragged = true
    if (start.dragged) {
      if (!event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.setPointerCapture(event.pointerId)
      props.onPanChange({ x: start.panX + dx, y: start.panY + dy })
    }
  }
  const pointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    pointers.current.delete(event.pointerId)
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId)
    const remaining = [...pointers.current.values()][0]
    if (remaining) { gesture.current.x = remaining.x; gesture.current.y = remaining.y; gesture.current.panX = latestProps.current.pan.x; gesture.current.panY = latestProps.current.pan.y; gesture.current.distance = 0 }
  }
  return <div ref={viewport} className={`office-scene-viewport${dark ? ' office-scene-viewport--dark' : ''}`} aria-label={t('office.scene.a11yLabel')} onPointerDownCapture={pointerDown} onPointerMoveCapture={pointerMove} onPointerUpCapture={pointerUp} onPointerCancelCapture={pointerUp} onPointerLeave={event => { if (!event.currentTarget.hasPointerCapture(event.pointerId)) pointers.current.delete(event.pointerId) }}>
    <Canvas orthographic shadows={software ? false : 'percentage'} frameloop={!visible ? 'never' : props.reducedMotion || software ? 'demand' : 'always'} dpr={software ? 1 : [1, 1.75]} camera={{ position: [16, 18, -9], zoom: 45, near: 0.1, far: 100 }} gl={software ? createOfficeRenderer : { antialias: true, alpha: false, powerPreference: 'high-performance' }} onCreated={({ gl }) => { if (software) return; gl.outputColorSpace = SRGBColorSpace; gl.setClearColor(new Color('#edf2f1')); }}>
      {software && !props.reducedMotion && visible && <SoftwareFrames />}
      <OfficeWorld {...props} reducedMotion={props.reducedMotion ?? false} canSelect={canSelect} dark={dark} labelElements={labelElements} />
    </Canvas>
    <div className="office-scene-label-layer">
      {props.agents.map(agent => <OfficeActorLabel key={agent.role} agent={agent} room={roomByRole.get(agent.role)} pose={props.poses[agent.role]} selected={props.selectedRole === agent.role} dimmed={props.dimmedRoles?.includes(agent.role) ?? false} elements={labelElements} onSelect={props.onSelectRoom} />)}
    </div>
    <div className="office-scene-map-key"><span className="office-scene-map-key__dot" />{props.viewMode === 'floorplan' ? t('office.scene.floorPlan') : t('office.scene.liveOffice')}<span className="office-scene-map-key__separator" />3D{software && <button type="button" className="office-retry-gpu" onClick={props.onRetry}>{t('office.scene.noWebGL')}</button>}</div>
  </div>
})
export default OfficeScene3D
