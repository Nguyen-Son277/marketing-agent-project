import { describe, it, expect } from 'vitest'
import { normalizeOfficeTools } from '../src/components/office/office-desk-data.ts'
describe('office desk tool presentation', () => {
  it('keeps canonical names and removes duplicate keys', () => expect(normalizeOfficeTools(['web_search', 'web_search', ' read_file ', ''])).toEqual(['web_search', 'read_file']))
  it('supports legacy server records without rendering configuration objects', () => expect(normalizeOfficeTools([{ presetId: 'p', companyId: 'c', toolName: 'web_search', configJson: '{"secret":"hidden"}' }, { toolName: 'web_search' }, 'read_file'])).toEqual(['web_search', 'read_file']))
  it('drops invalid values instead of stringifying objects', () => {
    expect(normalizeOfficeTools([null, undefined, {}, 42, { toolName: {} }, { toolName: '' }])).toEqual([])
    expect(normalizeOfficeTools(null)).toEqual([])
  })
})
