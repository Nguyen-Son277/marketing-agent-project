/**
 * Reusable company creation form shared by the onboarding company-selection
 * screen and the "My Companies" management screen.
 *
 * Centralizes empty-name validation, `createCompany` submission, error display,
 * and busy-state locking so both screens stay consistent.
 */
import { useState, type ReactNode } from 'react'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { Button, FormField, TextInput } from './ui.tsx'

/** Controlled form that validates and creates a new company workspace. */
export function CreateCompanyForm({
  title,
  subtitle,
  submitLabel,
  autoFocus = false,
  onError,
  onSuccess,
}: {
  title?: string
  subtitle?: string
  submitLabel?: string
  autoFocus?: boolean
  onError?: (message: string) => void
  onSuccess?: () => void
}): ReactNode {
  const { createCompany } = useSession()
  const { t, translateError } = useI18n()
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)

  async function handleCreate(): Promise<void> {
    if (name.trim().length === 0) {
      const message = t('companies.needName')
      setError(message)
      onError?.(message)
      return
    }
    setError(null)
    setCreating(true)
    try {
      await createCompany(name.trim())
      setName('')
      onSuccess?.()
    } catch (cause) {
      const message = translateError(cause)
      setError(message)
      onError?.(message)
    } finally {
      setCreating(false)
    }
  }

  return (
    <form
      className="cot"
      style={{ gap: 10 }}
      onSubmit={(event) => {
        event.preventDefault()
        void handleCreate()
      }}
    >
      {title ? <div style={{ fontWeight: 650 }}>{title}</div> : null}
      {subtitle ? <p className="the__mo-ta" style={{ margin: 0 }}>{subtitle}</p> : null}
      <FormField label={t('companies.name')}>
        <TextInput
          value={name}
          onChange={setName}
          placeholder={t('companies.namePlaceholder')}
          autoFocus={autoFocus}
        />
      </FormField>
      {error ? (
        <div role="alert" style={{ color: 'var(--mau-loi)', fontSize: 13 }}>
          {error}
        </div>
      ) : null}
      <div>
        <Button type="submit" loading={creating} fullWidth disabled={name.trim().length === 0}>
          {creating ? t('companies.creating') : (submitLabel ?? t('companies.create'))}
        </Button>
      </div>
    </form>
  )
}
