import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { OFFICE_ROOMS, AGENT_ROLES } from '@marketing-agent/shared'
import { vi } from '@marketing-agent/i18n'
import { en } from '@marketing-agent/i18n'
import { OFFICE_FILTER_STATUSES, ROLE_ICONS } from '../src/components/office/office-roles.ts'

const read = (path: string): string => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')
const shell = read('../src/Shell.tsx')
const officeScreen = read('../src/screens/VanPhongAI.tsx')
const officeCss = read('../src/components/office/office.css')
const sceneCss = read('../src/components/office/office-scene.css')
const apiCode = read('../src/lib/api.ts')

describe('Kiểm thử giao diện Văn phòng AI 3D (#/van-phong)', () => {
  it('đăng ký đúng route van-phong trong Shell và liên kết màn hình VanPhongAI', () => {
    expect(shell).toContain("id: 'van-phong'")
    expect(shell).toContain("nhan: 'nav.office'")
    expect(shell).toContain("bieuTuong: '🏢'")
    expect(shell).toContain("case 'van-phong':")
    expect(shell).toContain("<VanPhongAI")
  })

  it('định nghĩa đầy đủ 11 phòng ban tương ứng 11 vai trò Agent trong dự án', () => {
    expect(OFFICE_ROOMS).toHaveLength(11)
    const roomRoles = OFFICE_ROOMS.map((r) => r.role)
    for (const role of AGENT_ROLES) {
      expect(roomRoles).toContain(role)
    }

    // Kiểm tra các thuộc tính isometric grid
    for (const room of OFFICE_ROOMS) {
      expect(room.id).toBeTruthy()
      expect(room.nameVi).toBeTruthy()
      expect(room.nameEn).toBeTruthy()
      expect(room.themeColor).toMatch(/^#[0-9A-Fa-f]{6}$/)
      expect(room.gridX).toBeGreaterThanOrEqual(0)
      expect(room.gridY).toBeGreaterThanOrEqual(0)
      expect(room.width).toBeGreaterThan(0)
      expect(room.height).toBeGreaterThan(0)
    }
  })

  it('có ảnh bàn làm việc cho từng vai trò khi WebGL không khả dụng', () => {
    for (const role of AGENT_ROLES) {
      const path = new URL(`../public/office/desks/${role}.webp`, import.meta.url)
      expect(readFileSync(path).toString('ascii', 8, 12)).toBe('WEBP')
    }
    expect(vi['office.scene.retry']).toBe('Thử lại 3D')
    expect(en['office.scene.retry']).toBe('Retry 3D')
  })

  it('dùng CSS cảnh WebGL và các lớp HTML phủ, không còn plane CSS cũ', () => {
    expect(officeCss).toContain('.office-campus')
    expect(officeCss).toContain('.office-render-surface')
    expect(officeCss).toContain('.office-flat-fallback')
    expect(officeCss).toContain('.office-flat-grid')
    expect(officeCss).toContain('.office-dock-wrap')
    expect(officeCss).toContain('.office-drawer')
    expect(officeCss).toContain('.office-modal')
    expect(officeCss).toContain('.office-status-badge')
    expect(officeCss).toContain("[data-theme='dark'] .office-campus")
    // Nhãn nhân sự và nhãn phòng sống trong office-scene.css.
    expect(sceneCss).toContain('.office-scene-viewport')
    expect(sceneCss).toContain('.office-scene-label-layer')
    expect(sceneCss).toContain('.office-scene-person-label')
    expect(sceneCss).toContain('.office-scene-room-label')
    expect(sceneCss).toContain('.office-scene-presence--working')
    expect(sceneCss).toContain('.office-scene-viewport--dark')
    // Không còn mặt phẳng isometric giả bằng CSS đè lên cảnh 3D thật.
    expect(officeCss).not.toContain('rotateX(55deg)')
    expect(officeCss).not.toContain('.office-isometric-plane')
  })

  it('đã xoá component DOM cũ thay vì giữ mã chết song song với cảnh 3D', () => {
    for (const dead of ['OfficeRoomDecor', 'OfficeWorkstation', 'OfficeEmployee', 'OfficeAgentAvatar']) {
      expect(existsSync(fileURLToPath(new URL(`../src/components/office/${dead}.tsx`, import.meta.url)))).toBe(false)
    }
  })

  it('nhãn nhân sự hiển thị cả tên riêng và tên phòng ban theo ngôn ngữ', () => {
    const label = read('../src/components/office/scene/OfficeActorLabel.tsx')
    expect(label).toContain('room.nameEn')
    expect(label).toContain('room.nameVi')
    expect(label).toContain('office-scene-room-label')
  })

  it('bộ lọc trạng thái phủ đủ các trạng thái agent và được gõ kiểu', () => {
    expect(OFFICE_FILTER_STATUSES).toEqual(['working', 'reviewing', 'blocked', 'idle', 'offline'])
    expect(Object.keys(ROLE_ICONS)).toHaveLength(11)
    const controls = read('../src/components/office/OfficeViewportControls.tsx')
    expect(controls).toContain('OFFICE_FILTER_STATUSES.map')
    expect(controls).toContain('OfficeFilterStatus')
  })

  it('cung cấp đầy đủ bản dịch song ngữ VI & EN cho toàn bộ khoá văn phòng', () => {
    expect(vi['nav.office']).toBe('Văn phòng AI')
    expect(en['nav.office']).toBe('AI Office')
    expect(vi['office.title']).toBe('Khuôn viên Văn phòng AI 3D')
    expect(en['office.title']).toBe('3D AI Office Campus')
    expect(vi['office.actions.dispatch']).toBeTruthy()
    expect(en['office.actions.dispatch']).toBeTruthy()
    expect(vi['office.status.working']).toBe('Đang làm việc')
    expect(en['office.status.working']).toBe('Working')
  })

  it('API client cung cấp đầy đủ các phương thức gọi văn phòng', () => {
    expect(apiCode).toContain('officeOverview(')
    expect(apiCode).toContain('officeDesk(')
    expect(apiCode).toContain('officeTasks(')
    expect(apiCode).toContain('officeDispatch(')
    expect(apiCode).toContain('officePing(')
  })

  it('màn hình VanPhongAI tích hợp thời gian thực, điều khiển góc nhìn và các modal', () => {
    expect(officeScreen).toContain('useOfficeRealtime')
    expect(officeScreen).toContain('OfficeCampusCanvas')
    expect(officeScreen).toContain('OfficePersonnelDock')
    expect(officeScreen).toContain('OfficeTaskDispatchDrawer')
    expect(officeScreen).toContain('OfficeAgentDeskModal')
    expect(officeScreen).toContain('OfficeViewportControls')
    expect(officeScreen).toContain('useOfficeMotion')
    expect(officeScreen).toContain('recentInteractions')
    expect(officeScreen).toContain('arrangeOfficeRooms')
    const campus = read('../src/components/office/OfficeCampusCanvas.tsx')
    const scene = read('../src/components/office/OfficeScene3D.tsx')
    expect(campus).toContain("lazy(() => import('./OfficeScene3D.tsx'))")
    expect(campus).toContain('SceneBoundary')
    expect(scene).toContain('<Canvas')
    expect(scene).toContain('<OfficeHuman')
    expect(scene).not.toContain('rotateX(55deg)')
  })
})
