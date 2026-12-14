import { memo, useMemo, useRef } from 'react'
import { useFrame, type ThreeEvent } from '@react-three/fiber'
import { Group, MathUtils, Vector3 } from 'three'
import type { AgentOfficeState } from '@marketing-agent/shared'
import type { OfficeActorPose } from '../office-motion.ts'

interface Look { skin: string; hair: string; shirt: string; trousers: string; shoes: string; style: 'crop' | 'bob' | 'bun' | 'waves' | 'swept' | 'curls' | 'ponytail'; glasses?: boolean; jacket?: boolean; skirt?: boolean; hoodie?: boolean; lanyard?: boolean; bandana?: boolean; headset?: boolean; accent: string }
const LOOKS: Record<string, Look> = {
  'marketing-leader': { skin: '#e2ad88', hair: '#2d252b', shirt: '#404769', trousers: '#34384f', shoes: '#242936', style: 'swept', jacket: true, accent: '#e4c890' },
  'market-research': { skin: '#bc855e', hair: '#332821', shirt: '#b6d6cb', trousers: '#546a73', shoes: '#ece3d5', style: 'crop', glasses: true, accent: '#4f8f87' },
  'content-writer': { skin: '#f0c3a2', hair: '#754b35', shirt: '#ebbb71', trousers: '#78728a', shoes: '#f8efdc', style: 'bun', accent: '#b96d57' },
  'seo-technical': { skin: '#d0a17d', hair: '#282d31', shirt: '#5e9b8c', trousers: '#344b59', shoes: '#d7e2da', style: 'curls', hoodie: true, accent: '#9ad6b6' },
  'web-technical': { skin: '#e7b798', hair: '#483528', shirt: '#6e9cbe', trousers: '#34435e', shoes: '#eeece2', style: 'swept', glasses: true, accent: '#d7ecf1' },
  'social-media': { skin: '#c48e71', hair: '#3f293b', shirt: '#e997ad', trousers: '#76678d', shoes: '#f3e9e9', style: 'ponytail', accent: '#f2c48d' },
  'paid-media': { skin: '#e4b590', hair: '#5a392b', shirt: '#dc8962', trousers: '#555d74', shoes: '#392f32', style: 'swept', lanyard: true, accent: '#f9d39b' },
  'email-crm': { skin: '#f0c3a3', hair: '#846249', shirt: '#84b9ca', trousers: '#5a738b', shoes: '#f7efe2', style: 'waves', skirt: true, accent: '#dbefec' },
  'design-video': { skin: '#b98163', hair: '#272c37', shirt: '#b89373', trousers: '#746d83', shoes: '#f2d8a1', style: 'swept', bandana: true, accent: '#edb877' },
  'analytics': { skin: '#e8be9c', hair: '#5b493e', shirt: '#7c88b4', trousers: '#536778', shoes: '#eae8d6', style: 'crop', glasses: true, accent: '#d0d7f0' },
  'community-care': { skin: '#d59a79', hair: '#59392e', shirt: '#d49db9', trousers: '#7a728e', shoes: '#f5e7df', style: 'bob', jacket: true, headset: true, accent: '#f2d6db' },
}
const DEFAULT_LOOK = LOOKS['marketing-leader']!

function Ellipsoid({ position = [0, 0, 0], scale, color, roughness = 0.76 }: { position?: [number, number, number]; scale: [number, number, number]; color: string; roughness?: number }) {
  return <mesh position={position} scale={scale} castShadow><sphereGeometry args={[1, 16, 12]} /><meshStandardMaterial color={color} roughness={roughness} /></mesh>
}
function Limb({ length, radius, color }: { length: number; radius: number; color: string }) {
  return <group><mesh position={[0, -length / 2, 0]} castShadow><capsuleGeometry args={[radius, Math.max(0.01, length - radius * 2), 4, 10]} /><meshStandardMaterial color={color} roughness={0.86} /></mesh></group>
}

/** A jointed, clothed miniature person. Forward is -Z, matching office-motion. */
export const OfficeHuman = memo(function OfficeHuman({ agent, pose, selected, reducedMotion, onSelect, canSelect, labelElements }: {
  agent: AgentOfficeState; pose: OfficeActorPose; selected: boolean; reducedMotion: boolean; onSelect: () => void; canSelect: () => boolean; labelElements: Map<string, HTMLDivElement>
}) {
  const root = useRef<Group>(null)
  const body = useRef<Group>(null)
  const leftArm = useRef<Group>(null)
  const rightArm = useRef<Group>(null)
  const leftElbow = useRef<Group>(null)
  const rightElbow = useRef<Group>(null)
  const leftLeg = useRef<Group>(null)
  const rightLeg = useRef<Group>(null)
  const leftKnee = useRef<Group>(null)
  const rightKnee = useRef<Group>(null)
  const head = useRef<Group>(null)
  const initialized = useRef(false)
  const look = LOOKS[agent.role] ?? DEFAULT_LOOK
  const offline = pose.mode === 'offline' || agent.status === 'offline'
  const labelPoint = useMemo(() => new Vector3(), [])
  const phase = agent.role.length * 1.31
  useFrame(({ clock, camera, size }, delta) => {
    if (!root.current) return
    const smooth = reducedMotion ? 1 : 1 - Math.exp(-delta * 10)
    if (!initialized.current) { root.current.position.set(...pose.position); root.current.rotation.y = pose.heading; initialized.current = true }
    root.current.position.x = MathUtils.lerp(root.current.position.x, pose.position[0], smooth)
    root.current.position.y = MathUtils.lerp(root.current.position.y, pose.position[1], smooth)
    root.current.position.z = MathUtils.lerp(root.current.position.z, pose.position[2], smooth)
    const angle = Math.atan2(Math.sin(pose.heading - root.current.rotation.y), Math.cos(pose.heading - root.current.rotation.y))
    root.current.rotation.y += angle * smooth
    const label = labelElements.get(agent.role)
    if (label) {
      camera.updateMatrixWorld()
      labelPoint.copy(root.current.position)
      labelPoint.y += 1.9
      labelPoint.project(camera)
      const x = (labelPoint.x * 0.5 + 0.5) * size.width
      const y = (-labelPoint.y * 0.5 + 0.5) * size.height
      label.style.transform = `translate3d(${x.toFixed(2)}px,${y.toFixed(2)}px,0) translate(-50%,-100%)`
      label.style.visibility = labelPoint.z >= -1 && labelPoint.z <= 1 ? 'visible' : 'hidden'
      label.style.zIndex = String(30 + Math.round((1 - labelPoint.z) * 5))
    }
    const t = reducedMotion ? 0 : clock.elapsedTime
    const walk = pose.mode === 'walking' && !reducedMotion
    const work = pose.mode === 'working'
    const talk = pose.mode === 'talking' && !reducedMotion
    const stride = walk ? Math.sin(t * 8 + phase) * 0.58 : 0
    const breathe = offline || reducedMotion ? 0 : Math.sin(t * 1.9 + phase) * 0.008
    if (body.current) body.current.position.y = MathUtils.lerp(body.current.position.y, (work ? -0.14 : -0.03) + (walk ? Math.abs(Math.sin(t * 8 + phase)) * 0.023 : breathe), smooth)
    const joint = (ref: React.RefObject<Group | null>, x: number, z = 0) => { if (ref.current) { ref.current.rotation.x = MathUtils.lerp(ref.current.rotation.x, x, smooth); ref.current.rotation.z = MathUtils.lerp(ref.current.rotation.z, z, smooth) } }
    joint(leftLeg, work ? 1.1 : stride)
    joint(rightLeg, work ? 1.1 : -stride)
    joint(leftKnee, work ? -1.1 : Math.min(0, -stride * 0.6))
    joint(rightKnee, work ? -1.1 : Math.min(0, stride * 0.6))
    joint(leftArm, work ? 1.02 : -stride * 0.65, talk ? 0.17 : 0.055)
    joint(rightArm, work ? 1.02 : talk ? 0.35 + Math.sin(t * 3) * 0.12 : stride * 0.65, talk ? -0.37 : -0.055)
    joint(leftElbow, work ? 0.82 + Math.sin(t * 7) * (reducedMotion ? 0 : 0.045) : 0.12)
    joint(rightElbow, work ? 0.82 + Math.cos(t * 7) * (reducedMotion ? 0 : 0.045) : talk ? 1.1 : 0.12)
    if (head.current) { head.current.rotation.y = talk ? Math.sin(t * 1.8) * 0.12 : 0; head.current.rotation.x = work ? 0.13 : offline ? 0.15 : Math.sin(t * 1.1 + phase) * (reducedMotion ? 0 : 0.025) }
  })
  const select = (event: ThreeEvent<MouseEvent>) => { event.stopPropagation(); if (event.delta < 6 && canSelect()) onSelect() }
  return <group ref={root} onClick={select}>
    <mesh rotation={[-Math.PI / 2, 0, 0]} position={[0, 0.018, 0]}><ringGeometry args={[0.23, selected ? 0.28 : 0.245, 40]} /><meshBasicMaterial color={selected ? '#548bed' : '#aeb9b4'} transparent opacity={selected ? 0.9 : 0.32} depthWrite={false} /></mesh>
    <group ref={body} scale={1.3}>
      {/* Tailored rounded torso with collar, seam and clothing details. */}
      <mesh position={[0, 0.79, 0]} castShadow><cylinderGeometry args={[0.155, 0.125, 0.34, 16]} /><meshStandardMaterial color={look.shirt} roughness={0.9} /></mesh>
      <Ellipsoid position={[0, 0.945, 0]} scale={[0.153, 0.07, 0.105]} color={look.shirt} />
      <mesh position={[0, 0.96, -0.082]} rotation={[0.2, 0, 0]}><coneGeometry args={[0.055, 0.1, 3]} /><meshStandardMaterial color={look.accent} /></mesh>
      {agent.isLeader && <><mesh position={[0, 0.862, -0.142]}><cylinderGeometry args={[0.012, 0.026, 0.145, 4]} /><meshStandardMaterial color={look.accent} /></mesh><Ellipsoid position={[0, 0.944, -0.127]} scale={[0.022, 0.025, 0.015]} color={look.accent} /></>}
      {look.jacket && <><mesh position={[-0.065, 0.85, -0.13]} rotation={[0, 0, -0.22]}><boxGeometry args={[0.028, 0.19, 0.015]} /><meshStandardMaterial color={look.accent} /></mesh><mesh position={[0.065, 0.85, -0.13]} rotation={[0, 0, 0.22]}><boxGeometry args={[0.028, 0.19, 0.015]} /><meshStandardMaterial color={look.accent} /></mesh></>}
      {look.hoodie && <><Ellipsoid position={[0, 0.944, 0.055]} scale={[0.125, 0.075, 0.11]} color={look.shirt} />{[-1, 1].map(side => <mesh key={side} position={[side * 0.037, 0.882, -0.132]}><capsuleGeometry args={[0.004, 0.09, 3, 6]} /><meshStandardMaterial color={look.accent} /></mesh>)}<Ellipsoid position={[0, 0.72, -0.122]} scale={[0.09, 0.043, 0.015]} color={look.accent} /></>}
      {look.lanyard && <><mesh position={[-0.036, 0.859, -0.132]} rotation={[0, 0, 0.26]}><boxGeometry args={[0.013, 0.2, 0.008]} /><meshStandardMaterial color="#59687d" /></mesh><mesh position={[0.036, 0.859, -0.132]} rotation={[0, 0, -0.26]}><boxGeometry args={[0.013, 0.2, 0.008]} /><meshStandardMaterial color="#59687d" /></mesh><mesh position={[0, 0.752, -0.142]}><boxGeometry args={[0.065, 0.083, 0.012]} /><meshStandardMaterial color="#f7eee0" /></mesh></>}
      {[0.76, 0.83, 0.9].map(y => <Ellipsoid key={y} position={[0, y, -0.132]} scale={[0.009, 0.009, 0.006]} color={look.accent} />)}
      <mesh position={[0, 0.615, 0]}><cylinderGeometry args={[0.13, 0.13, 0.045, 16]} /><meshStandardMaterial color={look.trousers} /></mesh>
      {look.skirt && <mesh position={[0, 0.55, 0]} castShadow><cylinderGeometry args={[0.13, 0.18, 0.18, 16]} /><meshStandardMaterial color={look.trousers} /></mesh>}
      <mesh position={[0, 1.005, 0]} castShadow><cylinderGeometry args={[0.052, 0.055, 0.11, 12]} /><meshStandardMaterial color={look.skin} /></mesh>
      {([-1, 1] as const).map(side => <group key={side} ref={side === -1 ? leftArm : rightArm} position={[side * 0.17, 0.915, 0]}>
        <Ellipsoid scale={[0.065, 0.07, 0.07]} color={look.shirt} />
        <Limb length={0.205} radius={0.045} color={look.shirt} />
        <group ref={side === -1 ? leftElbow : rightElbow} position={[0, -0.205, 0]}>
          <Ellipsoid scale={[0.039, 0.039, 0.039]} color={look.skin} /><Limb length={0.18} radius={0.033} color={look.skin} />
          <Ellipsoid position={[0, -0.19, -0.006]} scale={[0.04, 0.05, 0.027]} color={look.skin} />
          {side === 1 && <mesh position={[0, -0.13, 0]} rotation={[Math.PI / 2, 0, 0]}><torusGeometry args={[0.034, 0.008, 6, 12]} /><meshStandardMaterial color={look.accent} metalness={0.25} roughness={0.5} /></mesh>}
        </group>
      </group>)}
      {([-1, 1] as const).map(side => <group key={side} ref={side === -1 ? leftLeg : rightLeg} position={[side * 0.075, 0.605, 0]}>
        <Limb length={0.255} radius={0.059} color={look.trousers} />
        <group ref={side === -1 ? leftKnee : rightKnee} position={[0, -0.255, 0]}>
          <Ellipsoid scale={[0.052, 0.055, 0.052]} color={look.trousers} /><Limb length={0.25} radius={0.046} color={look.trousers} />
          <Ellipsoid position={[0, -0.275, -0.035]} scale={[0.062, 0.046, 0.11]} color={look.shoes} />
          <mesh position={[0, -0.306, -0.035]}><boxGeometry args={[0.11, 0.018, 0.17]} /><meshStandardMaterial color="#e5e2d9" /></mesh>
        </group>
      </group>)}
      <group ref={head} position={[0, 1.15, 0]}>
        <Ellipsoid scale={[0.135, 0.165, 0.125]} color={look.skin} />
        <Ellipsoid position={[-0.132, -0.004, 0]} scale={[0.027, 0.044, 0.022]} color={look.skin} /><Ellipsoid position={[0.132, -0.004, 0]} scale={[0.027, 0.044, 0.022]} color={look.skin} />
        <Ellipsoid position={[0, 0.09, 0.014]} scale={[0.141, 0.104, 0.126]} color={look.hair} />
        <Ellipsoid position={[0.07, 0.115, -0.075]} scale={[0.095, 0.055, 0.069]} color={look.hair} />
        {look.style === 'swept' && <Ellipsoid position={[-0.065, 0.13, -0.06]} scale={[0.105, 0.065, 0.093]} color={look.hair} />}
        {(look.style === 'bob' || look.style === 'waves') && <><Ellipsoid position={[-0.115, -0.01, 0.015]} scale={[0.052, look.style === 'waves' ? 0.19 : 0.125, 0.105]} color={look.hair} /><Ellipsoid position={[0.115, -0.01, 0.015]} scale={[0.052, look.style === 'waves' ? 0.19 : 0.125, 0.105]} color={look.hair} /><Ellipsoid position={[0, 0.005, 0.084]} scale={[0.12, 0.14, 0.066]} color={look.hair} /></>}
        {look.style === 'bun' && <Ellipsoid position={[0, 0.12, 0.13]} scale={[0.083, 0.083, 0.077]} color={look.hair} />}
        {look.style === 'ponytail' && <><Ellipsoid position={[0, 0.045, 0.14]} scale={[0.06, 0.07, 0.065]} color={look.accent} /><Ellipsoid position={[0, -0.055, 0.17]} scale={[0.073, 0.145, 0.074]} color={look.hair} /></>}
        {look.style === 'curls' && Array.from({ length: 9 }, (_, i) => <Ellipsoid key={i} position={[Math.cos(i * 2.4) * 0.092, 0.095 + (i % 3) * 0.027, Math.sin(i * 2.4) * 0.09]} scale={[0.06, 0.056, 0.057]} color={look.hair} />)}
        {look.bandana && <><mesh position={[0, 0.081, 0]}><cylinderGeometry args={[0.139, 0.139, 0.046, 18]} /><meshStandardMaterial color={look.accent} /></mesh><Ellipsoid position={[0.13, 0.07, 0.05]} scale={[0.052, 0.025, 0.028]} color={look.accent} /></>}
        {look.headset && <><mesh position={[0, 0.02, 0.012]}><torusGeometry args={[0.15, 0.014, 6, 24, Math.PI]} /><meshStandardMaterial color="#556379" /></mesh>{[-1, 1].map(side => <Ellipsoid key={side} position={[side * 0.151, -0.02, 0.005]} scale={[0.026, 0.045, 0.045]} color="#556379" />)}<mesh position={[0.125, -0.064, -0.05]} rotation={[0.7, 0, 0.3]}><capsuleGeometry args={[0.006, 0.095, 3, 6]} /><meshStandardMaterial color="#556379" /></mesh><Ellipsoid position={[0.105, -0.105, -0.082]} scale={[0.015, 0.012, 0.02]} color="#556379" /></>}
        {/* Eyes sit on the front of the head, not painted flat on a cube. */}
        {([-1, 1] as const).map(side => <group key={side}>
          <Ellipsoid position={[side * 0.05, 0.012, -0.115]} scale={[0.029, 0.022, 0.013]} color="#fff9ed" />
          <Ellipsoid position={[side * 0.05, 0.01, -0.126]} scale={[0.013, 0.016, 0.008]} color="#302b32" />
          <Ellipsoid position={[side * 0.047, 0.016, -0.133]} scale={[0.004, 0.005, 0.003]} color="#ffffff" />
          <mesh position={[side * 0.05, 0.053, -0.116]} rotation={[0, 0, Math.PI / 2 + side * 0.09]}><capsuleGeometry args={[0.006, 0.033, 3, 8]} /><meshStandardMaterial color={look.hair} /></mesh>
          <Ellipsoid position={[side * 0.077, -0.045, -0.104]} scale={[0.023, 0.012, 0.006]} color="#d58d7f" />
          {look.glasses && <mesh position={[side * 0.051, 0.012, -0.139]}><torusGeometry args={[0.036, 0.0055, 6, 16]} /><meshStandardMaterial color="#434550" metalness={0.35} roughness={0.45} /></mesh>}
        </group>)}
        {look.glasses && <mesh position={[0, 0.014, -0.14]}><boxGeometry args={[0.03, 0.007, 0.007]} /><meshStandardMaterial color="#434550" /></mesh>}
        <Ellipsoid position={[0, -0.018, -0.129]} scale={[0.022, 0.028, 0.028]} color={look.skin} />
        <mesh position={[0, -0.069, -0.108]} rotation={[0, 0, Math.PI / 2]}><capsuleGeometry args={[0.005, 0.027, 3, 8]} /><meshStandardMaterial color="#9a5e56" /></mesh>
        {look.style === 'bun' && <><Ellipsoid position={[-0.147, -0.025, 0]} scale={[0.009, 0.018, 0.012]} color={look.accent} /><Ellipsoid position={[0.147, -0.025, 0]} scale={[0.009, 0.018, 0.012]} color={look.accent} /></>}
      </group>
    </group>
  </group>
})
