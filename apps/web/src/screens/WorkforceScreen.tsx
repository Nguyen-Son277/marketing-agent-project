/**
 * Multi-company human workforce task board and employee management screen.
 * Operates independently of the Shell's active company selection so managers
 * and designers can coordinate creative tasks across companies.
 */
import { useEffect, useState, type ReactNode } from 'react'
import {
  EMPLOYEE_TASK_STATUSES,
  workforceWeek,
  vietnamDate,
  addWorkDays,
  workforceTaskSchema,
  type WorkforceTaskInput,
  type WorkforceList,
  type WorkforceDetail,
  type WorkforceCompany,
  type EmployeeView,
  type WorkforceTask,
} from '@marketing-agent/shared'
import { ApiError } from '../lib/api.ts'
import { workforceApi as api } from '../lib/workforce-api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import { LocaleSwitcher } from '../components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from '../components/ThemeSwitcher.tsx'
import { Logo } from '../components/Logo.tsx'
import { ConfirmDialog, Dialog } from '../components/Dialog.tsx'
import { Markdown } from '../components/Markdown.tsx'
import {
  Alert,
  Button,
  Card,
  FormField,
  LoadingSpinner,
  PageContainer,
  SelectInput,
  TextAreaInput,
  TextInput,
} from '../components/ui.tsx'

const initialTask = (): WorkforceTaskInput => ({
  companyId: '',
  assigneeUserId: '',
  title: '',
  brief: '',
  kind: 'image',
  priority: 2,
  plannedWeek: workforceWeek(vietnamDate()),
  plannedDate: null,
  deadline: '',
})

const localDeadline = (iso: string): string =>
  iso && Number.isFinite(new Date(iso).getTime())
    ? new Date(new Date(iso).getTime() + 7 * 3600000).toISOString().slice(0, 16)
    : ''

/** Workforce scheduling board for both managers and standalone employee accounts. */
export function WorkforceScreen({ employee = false }: { employee?: boolean }): ReactNode {
  const { t, translateError, formatNumber, locale } = useI18n()
  const { signOut } = useSession()
  const formatDateTime = (value: string) =>
    new Intl.DateTimeFormat(locale === 'en' ? 'en-GB' : 'vi-VN', {
      timeZone: 'Asia/Ho_Chi_Minh',
      dateStyle: 'short',
      timeStyle: 'short',
    }).format(new Date(value))

  const [tab, setTab] = useState<'tasks' | 'employees'>('tasks')
  const [companies, setCompanies] = useState<WorkforceCompany[]>([])
  const [employees, setEmployees] = useState<EmployeeView[]>([])
  const [week, setWeek] = useState(workforceWeek(vietnamDate()))
  const [day, setDay] = useState(vietnamDate())
  const [mode, setMode] = useState<'week' | 'day'>('week')
  const [overdue, setOverdue] = useState(false)
  const [company, setCompany] = useState('')
  const [assignee, setAssignee] = useState('')
  const [status, setStatus] = useState('')
  const [page, setPage] = useState(1)
  const [revision, setRevision] = useState(0)
  const [data, setData] = useState<WorkforceList | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState('')
  const [detail, setDetail] = useState<WorkforceDetail | null>(null)
  const [detailLoading, setDetailLoading] = useState(false)
  const [selectedId, setSelectedId] = useState<string | null>(
    new URLSearchParams(window.location.hash.split('?')[1] ?? '').get('taskId'),
  )
  const [taskForm, setTaskForm] = useState<WorkforceTaskInput | null>(null)
  const [editId, setEditId] = useState<string | null>(null)
  const [editVersion, setEditVersion] = useState(1)
  const [draft, setDraft] = useState(false)
  const [employeeForm, setEmployeeForm] = useState<{
    name: string
    email: string
    password: string
    companyIds: string[]
    active: boolean
    id?: string
  } | null>(null)
  const [reportKind, setReportKind] = useState<'progress' | 'blocker' | 'submit'>('progress')
  const [content, setContent] = useState('')
  const [links, setLinks] = useState('')
  const [confirm, setConfirm] = useState<{ action: string; decision?: string } | null>(null)

  const reload = () => setRevision((r) => r + 1)

  useEffect(() => {
    let cancelled = false
    void api.companies()
      .then((result) => { if (!cancelled) setCompanies(result.companies) })
      .catch((cause) => { if (!cancelled) setError(translateError(cause)) })
    if (!employee) {
      void api.employees()
        .then((result) => { if (!cancelled) setEmployees(result.employees) })
        .catch((cause) => { if (!cancelled) setError(translateError(cause)) })
    }
    return () => { cancelled = true }
  }, [employee, revision, translateError])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setData(null)
    setError(null)
    const params: Record<string, string> = { page: String(page) }
    if (company) params.companyId = company
    if (assignee && !employee) params.assigneeUserId = assignee
    if (status) params.status = status
    if (overdue) params.overdue = 'true'
    else {
      params.week = week
      if (mode === 'day') params.day = day
    }
    void api.tasks(params)
      .then((result) => { if (!cancelled) setData(result) })
      .catch((cause) => { if (!cancelled) setError(translateError(cause)) })
      .finally(() => { if (!cancelled) setLoading(false) })
    return () => { cancelled = true }
  }, [employee, company, assignee, status, page, week, day, mode, overdue, revision, translateError])

  useEffect(() => {
    if (!selectedId) {
      setDetail(null)
      return
    }
    let cancelled = false
    setDetail(null)
    setDetailLoading(true)
    setContent('')
    setLinks('')
    void api.detail(selectedId)
      .then((result) => { if (!cancelled) setDetail(result) })
      .catch((cause) => { if (!cancelled) setError(translateError(cause)) })
      .finally(() => { if (!cancelled) setDetailLoading(false) })
    return () => { cancelled = true }
  }, [selectedId, revision, translateError])

  useEffect(() => {
    const listener = () => { if (document.visibilityState === 'visible') reload() }
    document.addEventListener('visibilitychange', listener)
    return () => document.removeEventListener('visibilitychange', listener)
  }, [])

  function chooseFilter(setter: (value: string) => void, value: string): void {
    setter(value)
    setPage(1)
  }

  async function runAction(fn: () => Promise<unknown>): Promise<void> {
    if (busy) return
    setBusy(true)
    setError(null)
    setNotice('')
    try {
      await fn()
      setNotice(t('wf.saved'))
      reload()
    } catch (cause) {
      setError(translateError(cause))
      if (cause instanceof ApiError && cause.status === 409 && selectedId) {
        setConfirm(null)
        try {
          setDetail(await api.detail(selectedId))
        } catch {
          // Keep original conflict error if access was concurrently revoked.
        }
      }
    } finally {
      setBusy(false)
    }
  }

  function editTask(task?: WorkforceTask): void {
    setEditId(task?.id ?? null)
    setEditVersion(task?.version ?? 1)
    setDraft(task?.status === 'draft')
    setError(null)
    setTaskForm(task ? { ...task } : initialTask())
  }

  async function saveTask(): Promise<void> {
    if (!taskForm) return
    const parsed = workforceTaskSchema.safeParse(taskForm)
    if (!parsed.success) {
      setError(t('wf.invalid'))
      return
    }
    await runAction(async () => {
      if (editId) await api.updateTask(editId, editVersion, parsed.data)
      else await api.createTask(parsed.data, draft)
      setTaskForm(null)
      setEditId(null)
    })
  }

  async function saveEmployee(confirmRemoval = false): Promise<void> {
    if (!employeeForm) return
    await runAction(async () => {
      if (employeeForm.id) {
        await api.updateEmployee(employeeForm.id, {
          companyIds: employeeForm.companyIds,
          active: employeeForm.active,
          confirmRemoval,
        })
      } else {
        await api.createEmployee(employeeForm)
      }
      setEmployeeForm(null)
    })
  }

  async function executeConfirmedAction(): Promise<void> {
    if (!detail || !confirm) return
    await runAction(async () => {
      await api.action(detail.task.id, confirm.action, detail.task.version, content, confirm.decision)
      setConfirm(null)
      setContent('')
    })
  }

  async function submitReport(): Promise<void> {
    if (!detail) return
    await runAction(async () => {
      await api.report(detail.task.id, {
        version: detail.task.version,
        kind: reportKind,
        content,
        links: links.split('\n').map((line) => line.trim()).filter(Boolean),
      })
      setContent('')
      setLinks('')
    })
  }

  const availableEmployees = employees.filter(
    (entry) => entry.active && (!taskForm?.companyId || entry.companyIds.includes(taskForm.companyId)),
  )
  const statusLabel = (taskStatus: WorkforceTask['status']) => t(`wf.status.${taskStatus}`)

  function renderTaskCard(task: WorkforceTask): ReactNode {
    return (
      <button key={task.id} className="wf__task" onClick={() => { setError(null); setSelectedId(task.id) }}>
        <span className="badge badge--mo">{task.companyName}</span>
        <strong>{task.title}</strong>
        <small>{task.assigneeName} · {t(`wf.${task.kind}`)}</small>
        <span>{statusLabel(task.status)}</span>
        <small>{t('wf.deadline')}: {formatDateTime(task.deadline)}</small>
        {!['done', 'cancelled', 'draft'].includes(task.status) && new Date(task.deadline).getTime() < Date.now()
          ? <span className="wf__late">{t('wf.overdue')}</span>
          : null}
      </button>
    )
  }

  const days = Array.from({ length: 7 }, (_, i) => addWorkDays(week, i))
  const dayLabel = (dateStr: string) =>
    new Intl.DateTimeFormat(locale === 'en' ? 'en-GB' : 'vi-VN', {
      timeZone: 'Asia/Ho_Chi_Minh',
      weekday: 'short',
      day: '2-digit',
      month: '2-digit',
    }).format(new Date(`${dateStr}T12:00:00+07:00`))

  return (
    <div className={employee ? 'wf-employee' : ''}>
      {employee ? (
        <header className="admin-app__header">
          <strong className="app__brand"><Logo />{t('wf.mine')}</strong>
          <LocaleSwitcher compact />
          <ThemeSwitcher compact />
          <Button variant="secondary" onClick={() => void signOut()}>{t('nav.signOut')}</Button>
        </header>
      ) : null}

      <PageContainer wide>
        <div className="wf">
          <header className="hang">
            <div style={{ flex: 1 }}>
              <h1 className="the__tieu-de">{t(employee ? 'wf.mine' : 'wf.title')}</h1>
              <p>{t('wf.subtitle')}</p>
            </div>
            <Button variant="secondary" onClick={reload}>{t('common.refresh')}</Button>
            {!employee ? <Button onClick={() => { setError(null); editTask() }}>{t('wf.create')}</Button> : null}
          </header>

          {!employee ? (
            <div className="hang">
              <Button variant={tab === 'tasks' ? 'primary' : 'secondary'} onClick={() => setTab('tasks')}>{t('wf.tasks')}</Button>
              <Button variant={tab === 'employees' ? 'primary' : 'secondary'} onClick={() => setTab('employees')}>{t('wf.employees')}</Button>
            </div>
          ) : null}

          {error && !taskForm && !employeeForm ? <Alert tone="error">{error}</Alert> : null}
          {notice ? <Alert tone="success">{notice}</Alert> : null}

          {tab === 'employees' && !employee ? (
            <Card
              action={
                <Button onClick={() => { setError(null); setEmployeeForm({ name: '', email: '', password: '', companyIds: [], active: true }) }}>
                  {t('wf.addEmployee')}
                </Button>
              }
              title={t('wf.employees')}
            >
              <p>{t('wf.createNote')}</p>
              <div className="wf__employee-list">
                {employees.map((entry) => (
                  <article className="wf__employee" key={entry.id}>
                    <strong>{entry.name}</strong>
                    <span>{entry.email}</span>
                    <span>{entry.approvalStatus === 'pending' ? t('wf.pending') : t(entry.active ? 'wf.active' : 'wf.inactive')}</span>
                    <small>{entry.companyIds.map((id) => companies.find((c) => c.id === id)?.name ?? id).join(' · ')}</small>
                    <Button variant="secondary" onClick={() => setEmployeeForm({ ...entry, password: '' })}>{t('wf.editAccess')}</Button>
                  </article>
                ))}
              </div>
            </Card>
          ) : (
            <>
              <div className="wf__filters">
                <SelectInput
                  value={company}
                  onChange={(value) => chooseFilter(setCompany, value)}
                  options={[{ value: '', label: t('wf.allCompanies') }, ...companies.map((c) => ({ value: c.id, label: c.name }))]}
                />
                {!employee ? (
                  <SelectInput
                    value={assignee}
                    onChange={(value) => chooseFilter(setAssignee, value)}
                    options={[{ value: '', label: t('wf.allEmployees') }, ...employees.map((e) => ({ value: e.id, label: e.name }))]}
                  />
                ) : null}
                <SelectInput
                  value={status}
                  onChange={(value) => chooseFilter(setStatus, value)}
                  options={[
                    { value: '', label: t('wf.allStatuses') },
                    ...EMPLOYEE_TASK_STATUSES.filter((s) => !employee || s !== 'draft').map((s) => ({ value: s, label: statusLabel(s) })),
                  ]}
                />
                <SelectInput
                  value={mode}
                  onChange={(value) => { setMode(value as 'week' | 'day'); setPage(1) }}
                  options={[{ value: 'week', label: t('wf.week') }, { value: 'day', label: t('wf.day') }]}
                />
                <input
                  type="date"
                  className="o-nhap"
                  aria-label={t(mode === 'week' ? 'wf.week' : 'wf.day')}
                  value={mode === 'week' ? week : day}
                  onChange={(event) => {
                    if (event.target.value) {
                      setWeek(workforceWeek(event.target.value))
                      setDay(event.target.value)
                      setPage(1)
                    }
                  }}
                />
                <label>
                  <input
                    type="checkbox"
                    checked={overdue}
                    onChange={(event) => { setOverdue(event.target.checked); setPage(1) }}
                  />{' '}
                  {t('wf.overdue')}
                </label>
              </div>

              {data ? (
                <div className="hang">
                  <span>{t('wf.count', { n: formatNumber(data.total) })}</span>
                  {(['assigned', 'in_progress', 'review', 'done'] as const).map((itemStatus) => (
                    <span className="badge badge--mo" key={itemStatus}>{statusLabel(itemStatus)}: {data.counts[itemStatus]}</span>
                  ))}
                </div>
              ) : null}

              {loading ? <LoadingSpinner /> : null}
              {data && !data.tasks.length ? <Card>{t('wf.empty')}</Card> : null}
              {data ? (
                <div className={mode === 'week' && !overdue ? 'wf__week' : 'wf__list'}>
                  {mode === 'week' && !overdue
                    ? [...days, null].map((dateKey) => (
                        <section className="wf__day" key={dateKey ?? 'none'}>
                          <h3>{dateKey ? dayLabel(dateKey) : t('wf.unscheduled')}</h3>
                          {data.tasks.filter((task) => task.plannedDate === dateKey).map(renderTaskCard)}
                        </section>
                      ))
                    : data.tasks.map(renderTaskCard)}
                </div>
              ) : null}
              {data ? (
                <div className="hang">
                  <Button variant="secondary" disabled={page <= 1 || loading} onClick={() => setPage((p) => p - 1)}>{t('wf.previous')}</Button>
                  <span>{page}</span>
                  <Button variant="secondary" disabled={page * data.pageSize >= data.total || loading} onClick={() => setPage((p) => p + 1)}>{t('wf.next')}</Button>
                </div>
              ) : null}
            </>
          )}
        </div>
      </PageContainer>

      <Dialog
        open={taskForm !== null}
        title={t(editId ? 'common.edit' : 'wf.create')}
        onClose={() => { if (!busy) { setTaskForm(null); setEditId(null); setError(null) } }}
        footer={
          <>
            <Button variant="secondary" disabled={busy} onClick={() => { setTaskForm(null); setError(null) }}>{t('common.cancel')}</Button>
            <Button loading={busy} onClick={() => void saveTask()}>{t('common.save')}</Button>
          </>
        }
      >
        {taskForm ? (
          <div className="cot">
            <FormField label={t('wf.company')}>
              <SelectInput
                disabled={!!editId}
                value={taskForm.companyId}
                onChange={(value) => setTaskForm({ ...taskForm, companyId: value, assigneeUserId: '' })}
                options={[{ value: '', label: t('wf.company') }, ...companies.map((c) => ({ value: c.id, label: c.name }))]}
              />
            </FormField>
            <FormField label={t('wf.assignee')}>
              <SelectInput
                value={taskForm.assigneeUserId}
                onChange={(value) => setTaskForm({ ...taskForm, assigneeUserId: value })}
                options={[{ value: '', label: t('wf.assignee') }, ...availableEmployees.map((e) => ({ value: e.id, label: e.name }))]}
              />
            </FormField>
            <FormField label={t('wf.titleField')}>
              <TextInput value={taskForm.title} onChange={(value) => setTaskForm({ ...taskForm, title: value })} />
            </FormField>
            <FormField label={t('wf.brief')}>
              <TextAreaInput value={taskForm.brief} onChange={(value) => setTaskForm({ ...taskForm, brief: value })} rows={5} />
            </FormField>
            <SelectInput
              value={taskForm.kind}
              onChange={(value) => setTaskForm({ ...taskForm, kind: value as 'image' | 'video' | 'other' })}
              options={['image', 'video', 'other'].map((kind) => ({ value: kind, label: t(`wf.${kind as 'image' | 'video' | 'other'}`) }))}
            />
            <FormField label={t('wf.priority')}>
              <input className="o-nhap" type="number" min={1} max={3} value={taskForm.priority} onChange={(event) => setTaskForm({ ...taskForm, priority: Number(event.target.value) })} />
            </FormField>
            <FormField label={t('wf.weekStart')}>
              <input
                className="o-nhap"
                type="date"
                value={taskForm.plannedWeek}
                onChange={(event) => setTaskForm({ ...taskForm, plannedWeek: event.target.value ? workforceWeek(event.target.value) : '', plannedDate: null })}
              />
            </FormField>
            <FormField label={t('wf.plannedDate')}>
              <input className="o-nhap" type="date" value={taskForm.plannedDate ?? ''} onChange={(event) => setTaskForm({ ...taskForm, plannedDate: event.target.value || null })} />
            </FormField>
            <FormField label={t('wf.deadline')}>
              <input
                className="o-nhap"
                type="datetime-local"
                value={localDeadline(taskForm.deadline)}
                onChange={(event) => setTaskForm({ ...taskForm, deadline: event.target.value ? `${event.target.value}:00+07:00` : '' })}
              />
            </FormField>
            {!editId ? (
              <label>
                <input type="checkbox" checked={draft} onChange={(event) => setDraft(event.target.checked)} /> {t('wf.draft')}
              </label>
            ) : null}
          </div>
        ) : null}
        {error ? <Alert tone="error">{error}</Alert> : null}
      </Dialog>

      <Dialog
        open={employeeForm !== null}
        title={t(employeeForm?.id ? 'wf.editAccess' : 'wf.addEmployee')}
        onClose={() => { if (!busy) { setEmployeeForm(null); setError(null) } }}
        footer={
          <>
            <Button variant="secondary" disabled={busy} onClick={() => setEmployeeForm(null)}>{t('common.cancel')}</Button>
            <Button loading={busy} onClick={() => void saveEmployee()}>{t('common.save')}</Button>
          </>
        }
      >
        {employeeForm ? (
          <div className="cot">
            {!employeeForm.id ? (
              <>
                <FormField label={t('wf.name')}>
                  <TextInput value={employeeForm.name} onChange={(value) => setEmployeeForm({ ...employeeForm, name: value })} />
                </FormField>
                <FormField label={t('wf.email')}>
                  <TextInput type="email" value={employeeForm.email} onChange={(value) => setEmployeeForm({ ...employeeForm, email: value })} />
                </FormField>
                <FormField label={t('wf.password')}>
                  <TextInput
                    type="password"
                    visibilityResetKey={employeeForm?.id ?? 'new'}
                    value={employeeForm.password}
                    onChange={(value) => setEmployeeForm({ ...employeeForm, password: value })}
                  />
                </FormField>
                <p>{t('wf.createNote')}</p>
              </>
            ) : (
              <>
                <strong>{employeeForm.name} · {employeeForm.email}</strong>
                <label>
                  <input type="checkbox" checked={employeeForm.active} onChange={(event) => setEmployeeForm({ ...employeeForm, active: event.target.checked })} />
                  {t('wf.active')}
                </label>
              </>
            )}
            <strong>{t('wf.companies')}</strong>
            {companies.map((c) => (
              <label key={c.id}>
                <input
                  type="checkbox"
                  checked={employeeForm.companyIds.includes(c.id)}
                  onChange={(event) =>
                    setEmployeeForm({
                      ...employeeForm,
                      companyIds: event.target.checked
                        ? [...employeeForm.companyIds, c.id]
                        : employeeForm.companyIds.filter((id) => id !== c.id),
                    })
                  }
                />
                {c.name}
              </label>
            ))}
          </div>
        ) : null}
        {error ? (
          <>
            <Alert tone="error">{error}</Alert>
            {employeeForm?.id ? <Button variant="danger" onClick={() => void saveEmployee(true)}>{t('wf.removeWarning')}</Button> : null}
          </>
        ) : null}
      </Dialog>

      <Dialog
        open={selectedId !== null && taskForm === null}
        title={detail?.task.title ?? t('wf.tasks')}
        onClose={() => { if (!busy) { setSelectedId(null); setError(null) } }}
        wide
      >
        {detailLoading ? <LoadingSpinner /> : null}
        {detail ? (
          <div className="cot">
            <div className="hang">
              <span className="badge badge--mo">{detail.task.companyName}</span>
              <span>{detail.task.assigneeName}</span>
              <strong>{statusLabel(detail.task.status)}</strong>
            </div>
            <p>{t('wf.deadline')}: {formatDateTime(detail.task.deadline)}</p>
            <Markdown>{detail.task.brief}</Markdown>
            <div className="hang">
              {employee && detail.task.status === 'assigned'
                ? <Button disabled={busy} onClick={() => void runAction(() => api.action(detail.task.id, 'start', detail.task.version))}>{t('wf.start')}</Button>
                : null}
              {!employee && !['done', 'review', 'cancelled'].includes(detail.task.status)
                ? <Button variant="secondary" onClick={() => editTask(detail.task)}>{t('common.edit')}</Button>
                : null}
              {!employee && detail.task.status === 'draft'
                ? <Button onClick={() => setConfirm({ action: 'assign' })}>{t('wf.assign')}</Button>
                : null}
              {!employee && detail.task.status === 'review' ? (
                <>
                  <Button onClick={() => setConfirm({ action: 'review', decision: 'approve' })}>{t('wf.approve')}</Button>
                  <Button variant="secondary" onClick={() => setConfirm({ action: 'review', decision: 'request_changes' })}>{t('wf.changes')}</Button>
                </>
              ) : null}
              {!employee && detail.task.status === 'done'
                ? <Button variant="secondary" onClick={() => setConfirm({ action: 'reopen' })}>{t('wf.reopen')}</Button>
                : null}
              {!employee && detail.task.status !== 'cancelled'
                ? <Button variant="danger" onClick={() => setConfirm({ action: 'cancel' })}>{t('wf.cancel')}</Button>
                : null}
            </div>
            {(employee && ['assigned', 'in_progress'].includes(detail.task.status)) || !employee ? (
              <FormField label={t('wf.content')}>
                <TextAreaInput value={content} onChange={setContent} rows={3} />
              </FormField>
            ) : null}
            {employee && ['assigned', 'in_progress'].includes(detail.task.status) ? (
              <>
                <SelectInput
                  value={reportKind}
                  onChange={(value) => setReportKind(value as typeof reportKind)}
                  options={(['progress', 'blocker', 'submit'] as const).map((kind) => ({ value: kind, label: t(`wf.${kind}`) }))}
                />
                <FormField label={t('wf.links')}>
                  <TextAreaInput value={links} onChange={setLinks} rows={3} />
                </FormField>
                <Button loading={busy} onClick={() => void submitReport()}>{t('wf.report')}</Button>
              </>
            ) : null}
            <h3>{t('wf.reports')}</h3>
            {detail.reports.map((report) => (
              <Card key={report.id}>
                <strong>{report.authorName} · {formatDateTime(report.createdAt)}</strong>
                <Markdown>{report.content}</Markdown>
                {report.links.map((link) => (
                  <div key={link}><a href={link} target="_blank" rel="noopener noreferrer">{link}</a></div>
                ))}
              </Card>
            ))}
            <h3>{t('wf.history')}</h3>
            {detail.events.map((event) => (
              <div key={event.id}>
                <small>{formatDateTime(event.createdAt)} · {event.actorName} · {event.kind}</small>
                {event.note ? <Markdown>{event.note}</Markdown> : null}
              </div>
            ))}
          </div>
        ) : null}
        {error ? <Alert tone="error">{error}</Alert> : null}
      </Dialog>

      <ConfirmDialog
        open={confirm !== null}
        title={t('wf.tasks')}
        description={t('wf.confirm', { title: detail?.task.title ?? '' })}
        confirmLabel={t('common.save')}
        danger={confirm?.action === 'cancel'}
        busy={busy}
        onCancel={() => { if (!busy) setConfirm(null) }}
        onConfirm={() => void executeConfirmedAction()}
      />
    </div>
  )
}
