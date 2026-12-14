/** Accept old deployed servers as well as the string-only desk DTO.
 * Never stringify configuration objects or render them as React children. */
export function normalizeOfficeTools(value: unknown): string[] {
  if (!Array.isArray(value)) return []
  const names = value.flatMap(item => {
    const name = typeof item === 'string' ? item : item && typeof item === 'object' && typeof item.toolName === 'string' ? item.toolName : null
    return name?.trim() ? [name.trim()] : []
  })
  return [...new Set(names)]
}
