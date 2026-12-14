import { memo } from 'react'
import { RoundedBox } from '@react-three/drei'
import type { OfficeRoom, AgentOfficeState } from '@marketing-agent/shared'
import type { ThreeEvent } from '@react-three/fiber'

function Box({ at, size, color, radius = 0.025, metalness = 0 }: { at: [number, number, number]; size: [number, number, number]; color: string; radius?: number; metalness?: number }) {
  return <RoundedBox position={at} args={size} radius={radius} smoothness={2} castShadow receiveShadow><meshStandardMaterial color={color} roughness={0.7} metalness={metalness} /></RoundedBox>
}
export const Plant = memo(function Plant({ position, scale = 1 }: { position: [number, number, number]; scale?: number }) {
  return <group position={position} scale={scale}>
    <mesh position={[0, 0.13, 0]} castShadow><cylinderGeometry args={[0.14, 0.105, 0.26, 12]} /><meshStandardMaterial color="#e6d8c5" roughness={0.9} /></mesh>
    <mesh position={[0, 0.266, 0]}><cylinderGeometry args={[0.128, 0.128, 0.012, 12]} /><meshStandardMaterial color="#6c6353" /></mesh>
    {[0, 1, 2, 3, 4, 5].map(i => <group key={i} rotation={[0, i * 2.4, 0]}>
      <mesh position={[0.055, 0.4 + (i % 3) * 0.055, 0]} rotation={[0, 0, -0.5 - (i % 2) * 0.3]} scale={[0.07, 0.21, 0.035]} castShadow><sphereGeometry args={[1, 10, 8]} /><meshStandardMaterial color={i % 2 ? '#80ad8c' : '#4b8b72'} roughness={0.9} /></mesh>
    </group>)}
  </group>
})
function Monitor({ x, active, accent }: { x: number; active: boolean; accent: string }) {
  return <group position={[x, 0.72, -0.15]}>
    <Box at={[0, -0.027, 0.02]} size={[0.23, 0.018, 0.14]} color="#77838a" radius={0.007} metalness={0.25} />
    <Box at={[0, 0.075, 0.02]} size={[0.025, 0.2, 0.025]} color="#77838a" radius={0.005} metalness={0.25} />
    <Box at={[0, 0.22, 0]} size={[0.5, 0.31, 0.034]} color="#384853" radius={0.018} />
    <mesh position={[0, 0.22, 0.019]}><planeGeometry args={[0.456, 0.264]} /><meshStandardMaterial color={active ? '#d7edf0' : '#7e9297'} emissive={active ? '#83bac6' : '#233b47'} emissiveIntensity={active ? 0.25 : 0.06} /></mesh>
    {active && <>
      <Box at={[-0.16, 0.22, 0.024]} size={[0.052, 0.22, 0.003]} color={accent} radius={0.001} />
      {[0, 1, 2].map(i => <Box key={i} at={[0.025, 0.29 - i * 0.065, 0.024]} size={[0.25 - i * 0.04, 0.015, 0.003]} color={i === 0 ? '#6d8f9d' : '#a1c4cb'} radius={0.001} />)}
    </>}
  </group>
}
export const Workstation = memo(function Workstation({ room, agent }: { room: OfficeRoom; agent?: AgentOfficeState }) {
  const x = (room.gridX + room.width / 2) / 100
  const z = (room.gridY + room.height / 2) / 100
  const dual = ['web-technical', 'analytics', 'seo-technical', 'paid-media'].includes(room.role)
  const active = agent?.status !== 'offline' && agent?.enabled !== false
  return <group position={[x, 0, z - 0.25]}>
    {/* Slim wood desk, generously clear on all sides for actor navigation. */}
    <Box at={[0, 0.67, 0]} size={[1.42, 0.075, 0.61]} color="#e6cdae" radius={0.035} />
    <Box at={[0, 0.625, -0.02]} size={[1.32, 0.025, 0.49]} color="#bfaa91" radius={0.007} />
    {[-0.59, 0.59].map(side => <group key={side}>
      <Box at={[side, 0.32, -0.19]} size={[0.035, 0.62, 0.035]} color="#7c8b8c" radius={0.009} metalness={0.3} />
      <Box at={[side, 0.32, 0.2]} size={[0.035, 0.62, 0.035]} color="#7c8b8c" radius={0.009} metalness={0.3} />
      <Box at={[side, 0.025, 0]} size={[0.13, 0.035, 0.48]} color="#7c8b8c" radius={0.012} />
    </group>)}
    <Box at={[0.43, 0.38, -0.06]} size={[0.32, 0.46, 0.42]} color="#c9d4cf" />
    {[0.3, 0.47].map(y => <Box key={y} at={[0.43, y, 0.157]} size={[0.1, 0.014, 0.013]} color="#879b99" radius={0.004} />)}
    {dual ? <><Monitor x={-0.26} active={active} accent={room.themeColor} /><Monitor x={0.28} active={active} accent={room.themeColor} /></> : <Monitor x={0} active={active} accent={room.themeColor} />}
    <Box at={[-0.06, 0.717, 0.17]} size={[0.39, 0.018, 0.13]} color="#edf0e9" radius={0.01} />
    {[0, 1, 2].map(i => <Box key={i} at={[-0.06, 0.728, 0.13 + i * 0.035]} size={[0.33, 0.003, 0.008]} color="#b1bdb9" radius={0.001} />)}
    <mesh position={[0.26, 0.727, 0.19]} scale={[0.043, 0.018, 0.06]}><sphereGeometry args={[1, 12, 8]} /><meshStandardMaterial color="#f1f0e8" /></mesh>
    <group position={[-0.57, 0.714, 0.14]}>
      <mesh position={[0, 0.06, 0]} castShadow><cylinderGeometry args={[0.046, 0.04, 0.115, 14]} /><meshStandardMaterial color={room.themeColor} roughness={0.45} /></mesh>
      <mesh position={[0.045, 0.065, 0]} rotation={[0, Math.PI / 2, 0]}><torusGeometry args={[0.027, 0.007, 6, 12]} /><meshStandardMaterial color={room.themeColor} /></mesh>
      <mesh position={[0, 0.12, 0]} rotation={[-Math.PI / 2, 0, 0]}><circleGeometry args={[0.036, 14]} /><meshStandardMaterial color="#76604a" /></mesh>
    </group>
    {room.role === 'design-video' && <group position={[0.38, 0.733, 0.16]} rotation={[-0.12, 0, 0]}><Box at={[0, 0, 0]} size={[0.32, 0.025, 0.22]} color="#465765" radius={0.012} /><Box at={[0, 0.015, 0]} size={[0.26, 0.003, 0.17]} color="#b8c9c7" radius={0.002} /><mesh position={[0.08, 0.025, 0]} rotation={[0, 0.4, Math.PI / 2]}><capsuleGeometry args={[0.006, 0.18, 3, 6]} /><meshStandardMaterial color="#eee2c7" /></mesh></group>}
    {room.role === 'social-media' && <group position={[0.55, 0.72, -0.13]}><mesh position={[0, 0.24, 0]}><cylinderGeometry args={[0.008, 0.01, 0.48, 8]} /><meshStandardMaterial color="#7e8588" /></mesh><mesh position={[0, 0.5, 0]}><torusGeometry args={[0.135, 0.018, 8, 24]} /><meshStandardMaterial color="#fff1d9" emissive="#ffe2ac" emissiveIntensity={0.25} /></mesh><Box at={[0, 0.43, 0.01]} size={[0.055, 0.1, 0.017]} color="#4e5b66" radius={0.007} /></group>}
    {['market-research', 'content-writer', 'email-crm', 'community-care'].includes(room.role) && <group position={[0.43, 0.72, 0.07]} rotation={[0, -0.2, 0]}><Box at={[0, 0, 0]} size={[0.23, 0.02, 0.2]} color={room.themeColor} radius={0.004} /><Box at={[0, 0.015, 0]} size={[0.21, 0.012, 0.18]} color="#faf8ed" radius={0.003} />{[0, 1, 2].map(i => <Box key={i} at={[0, 0.022, -0.05 + i * 0.04]} size={[0.14, 0.002, 0.006]} color="#a0b8bb" radius={0.001} />)}</group>}
    <group position={[0, 0, 0.66]}>
      <mesh position={[0, 0.21, 0]} castShadow><cylinderGeometry args={[0.024, 0.035, 0.34, 10]} /><meshStandardMaterial color="#7a8589" metalness={0.4} roughness={0.45} /></mesh>
      <Box at={[0, 0.4, 0]} size={[0.39, 0.085, 0.38]} color="#6f8c93" radius={0.035} />
      <Box at={[0, 0.66, 0.18]} size={[0.38, 0.42, 0.065]} color="#8aa4a6" radius={0.032} />
      <Box at={[0, 0.66, 0.142]} size={[0.29, 0.28, 0.012]} color="#a4b9b4" radius={0.02} />
      {[0, 1, 2, 3, 4].map(i => <group key={i} rotation={[0, i * Math.PI * 2 / 5, 0]}><Box at={[0.11, 0.06, 0]} size={[0.24, 0.026, 0.035]} color="#7a8589" radius={0.008} /><mesh position={[0.22, 0.036, 0]} rotation={[Math.PI / 2, 0, 0]}><cylinderGeometry args={[0.033, 0.033, 0.033, 8]} /><meshStandardMaterial color="#55656c" /></mesh></group>)}
    </group>
  </group>
})

export const RoomPlatform = memo(function RoomPlatform({ room, selected, onSelect, canSelect, dark = false, dimmed = false }: { room: OfficeRoom; selected: boolean; onSelect: () => void; canSelect: () => boolean; dark?: boolean; dimmed?: boolean }) {
  const width = room.width / 100
  const depth = room.height / 100
  const select = (event: ThreeEvent<MouseEvent>) => { event.stopPropagation(); if (event.delta < 6 && canSelect()) onSelect() }
  return <group position={[(room.gridX + room.width / 2) / 100, 0, (room.gridY + room.height / 2) / 100]}>
    <RoundedBox args={[width, 0.105, depth]} radius={0.065} smoothness={3} position={[0, -0.065, 0]} receiveShadow onClick={select}><meshStandardMaterial color={dark ? dimmed ? '#2b3946' : selected ? '#45566f' : '#344454' : dimmed ? '#e1e5df' : selected ? '#edf2fc' : '#f3f0e7'} roughness={0.92} /></RoundedBox>
    <Box at={[0, -0.11, 0]} size={[width + 0.035, 0.055, depth + 0.035]} color={dark ? selected ? '#7da0d6' : '#4b5b68' : selected ? '#8baee3' : '#d0d9d3'} radius={0.04} />
    {/* Low rear credenza instead of opaque walls: every person stays visible. */}
    <Box at={[-width / 2 + 0.42, 0.22, -depth / 2 + 0.22]} size={[0.62, 0.44, 0.34]} color="#d6dfd5" radius={0.03} />
    <Box at={[-width / 2 + 0.42, 0.45, -depth / 2 + 0.22]} size={[0.67, 0.035, 0.37]} color="#e7d5b9" radius={0.016} />
    {[0, 1, 2].map(i => <Box key={i} at={[-width / 2 + 0.24 + i * 0.12, 0.535, -depth / 2 + 0.22]} size={[0.075, 0.15 + i * 0.025, 0.14]} color={['#9bacbb', room.themeColor, '#e8bb89'][i]!} radius={0.005} />)}
    <Plant position={[width / 2 - 0.3, 0, -depth / 2 + 0.32]} scale={0.8} />
    <mesh position={[-width / 2 + 0.07, 0.005, 0]} rotation={[-Math.PI / 2, 0, 0]}><planeGeometry args={[0.035, depth - 0.3]} /><meshStandardMaterial color={room.themeColor} /></mesh>
  </group>
})

export const CampusEnvironment = memo(function CampusEnvironment({ bounds, dark = false }: { bounds: { minX: number; maxX: number; minZ: number; maxZ: number }; dark?: boolean }) {
  const width = bounds.maxX - bounds.minX + 1.2
  const depth = bounds.maxZ - bounds.minZ + 1.2
  const centerX = (bounds.maxX + bounds.minX) / 2
  const centerZ = (bounds.maxZ + bounds.minZ) / 2
  return <group>
    <Box at={[centerX, -0.205, centerZ]} size={[width, 0.18, depth]} color={dark ? '#293747' : '#dce5df'} radius={0.18} />
    <mesh position={[centerX, -0.103, centerZ]} rotation={[-Math.PI / 2, 0, 0]} receiveShadow><planeGeometry args={[width - 0.14, depth - 0.14]} /><meshStandardMaterial color={dark ? '#263747' : '#e6e9df'} roughness={1} /></mesh>
    {/* Subtle tile joints help ground the miniature architecture. */}
    {Array.from({ length: Math.ceil(width) }, (_, i) => <mesh key={`x${i}`} position={[bounds.minX - 0.4 + i, -0.099, centerZ]} rotation={[-Math.PI / 2, 0, 0]}><planeGeometry args={[0.012, depth - 0.2]} /><meshStandardMaterial color={dark ? '#35495a' : '#d5ddd4'} /></mesh>)}
    {Array.from({ length: Math.ceil(depth) }, (_, i) => <mesh key={`z${i}`} position={[centerX, -0.098, bounds.minZ - 0.4 + i]} rotation={[-Math.PI / 2, 0, 0]}><planeGeometry args={[width - 0.2, 0.012]} /><meshStandardMaterial color={dark ? '#35495a' : '#d5ddd4'} /></mesh>)}
    {[bounds.minX - 0.28, bounds.maxX + 0.28].map(x => [bounds.minZ - 0.28, bounds.maxZ + 0.28].map(z => <Plant key={`${x}-${z}`} position={[x, -0.09, z]} scale={1.05} />))}
  </group>
})
