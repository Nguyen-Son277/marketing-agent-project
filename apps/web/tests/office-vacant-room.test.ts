import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it, vi } from 'vitest'
import { OFFICE_ROOMS } from '@marketing-agent/shared'
import { OfficeAgentDeskModal } from '../src/components/office/OfficeAgentDeskModal.tsx'

vi.mock('../src/lib/i18n.tsx', () => ({ useI18n: () => ({ locale: 'vi', t: (key: string) => key }) }))

it('hiện thông tin phòng Web & IT thay vì mở hồ sơ nhân viên khi phòng trống', () => {
  const room = OFFICE_ROOMS.find(room => room.role === 'web-technical')!
  const props = { isOpen: true, companyId: 'test', role: room.role, onClose() {} }
  const vacant = renderToStaticMarkup(createElement(OfficeAgentDeskModal, { ...props, vacantRoom: room }))
  expect(vacant).toContain(room.descriptionVi)
  expect(vacant).toContain('office.desk.vacantRoom')
  expect(vacant).not.toContain('office.desk.loadError')
  const occupied = renderToStaticMarkup(createElement(OfficeAgentDeskModal, props))
  expect(occupied).toContain('office.desk.employeeDetails')
  expect(occupied).not.toContain('office.desk.vacantRoom')
})
