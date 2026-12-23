import { useMemo, useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { Check, Inbox, X } from 'lucide-react'
import { createClient } from '../../../api/client'
import { useAuth } from '../../../auth/AuthContext'
import { Badge } from '../../../components/ui/Badge'
import { Button } from '../../../components/ui/Button'
import { EmptyState } from '../../../components/ui/EmptyState'
import { Input } from '../../../components/ui/Input'
import { cn } from '../../../lib/utils'
import type { BusinessAction, BusinessActionStatus } from '../../../types'
import { CardListSkeleton, Field, InlineAlert, LINK_CLASS, PANEL_CLASS, PageHeader, PermissionDenied, SELECT_CLASS } from '../govern/ui'
import { ACTION_LABEL, STATUS_LABEL, errorCopy } from './copy'

type ApiError = Error & { code?: string }

const STATUS_VARIANT: Record<BusinessActionStatus, 'default' | 'success' | 'warning' | 'error' | 'info'> = {
  pending: 'warning',
  approved: 'info',
  executing: 'info',
  done: 'success',
  failed: 'error',
  rejected: 'default',
}

/** Editable text fields per action kind; anything else is edited as JSON. */
const TEXT_FIELDS: Record<string, { key: string; label: string; multiline?: boolean }[]> = {
  email_draft: [
    { key: 'to', label: 'Para' },
    { key: 'subject', label: 'Asunto' },
    { key: 'body', label: 'Mensaje', multiline: true },
  ],
  whatsapp_draft: [
    { key: 'to', label: 'Número (con indicativo)' },
    { key: 'body', label: 'Mensaje', multiline: true },
  ],
  report: [
    { key: 'title', label: 'Título' },
    { key: 'body', label: 'Informe', multiline: true },
  ],
}

/** The payload to approve: the edited fields merged over the proposal. */
export function editedPayload(action: BusinessAction, fields: Record<string, string>, json: string): Record<string, unknown> | null {
  const base = action.approved_payload ?? action.payload
  if (action.kind === 'crm_update') {
    try {
      const parsed = JSON.parse(json) as unknown
      return parsed && typeof parsed === 'object' && !Array.isArray(parsed) ? (parsed as Record<string, unknown>) : null
    } catch {
      return null
    }
  }
  return { ...base, ...fields }
}

export default function Approvals() {
  const { session } = useAuth()
  const permissions = session?.user.permissions ?? []
  const canRead = permissions.includes('autonomous_agent:read')
  const canDecide = permissions.includes('autonomous_agent:enable')
  const client = useMemo(() => createClient(), [session])
  const [tab, setTab] = useState<'pending' | 'history'>('pending')
  const actions = useQuery({
    queryKey: ['business-actions', tab],
    queryFn: () => client.listBusinessActions(tab === 'pending' ? 'pending' : undefined),
    enabled: canRead,
  })
  if (!canRead) return <PermissionDenied title="Aprobaciones" permission="autonomous_agent:read" what="ver lo que los agentes proponen" />
  const rows = (actions.data ?? []).filter(action => (tab === 'pending' ? action.status === 'pending' : action.status !== 'pending'))

  return (
    <div className="p-6 md:p-8 min-w-0 max-w-5xl mx-auto space-y-6">
      <PageHeader
        title="Aprobaciones"
        subtitle={<>Lo que los agentes de negocio prepararon y quiere salir de la empresa. Revísalo, edítalo si hace falta y apruébalo: se envía en ese momento. Las recetas se configuran en <Link className={LINK_CLASS} to="/factory/business">Automatizaciones de negocio</Link>.</>}
      />
      <div role="tablist" aria-label="Estado" className="flex gap-2">
        {(['pending', 'history'] as const).map(value => (
          <button key={value} role="tab" aria-selected={tab === value} type="button" onClick={() => setTab(value)} className={cn('rounded-full border px-3 py-1 text-sm', tab === value ? 'border-accent-on-dark text-text-primary' : 'border-border-primary text-text-tertiary')}>
            {value === 'pending' ? 'Pendientes' : 'Historial'}
          </button>
        ))}
      </div>
      {actions.isError && <InlineAlert onRetry={() => void actions.refetch()}>No se pudieron cargar las aprobaciones.</InlineAlert>}
      {actions.isLoading ? <CardListSkeleton /> : rows.length === 0 ? (
        <EmptyState icon={<Inbox />} title={tab === 'pending' ? 'Nada por aprobar' : 'Sin historial todavía'} description={tab === 'pending' ? 'Cuando un agente prepare un correo, un WhatsApp o un cambio en el CRM, aparecerá aquí.' : 'Aquí verás lo aprobado, enviado o rechazado.'} />
      ) : (
        <ul className="space-y-3">
          {rows.map(action => <li key={action.id}><ActionCard action={action} canDecide={canDecide} client={client} /></li>)}
        </ul>
      )}
    </div>
  )
}

function ActionCard({ action, canDecide, client }: { action: BusinessAction; canDecide: boolean; client: ReturnType<typeof createClient> }) {
  const payload = action.approved_payload ?? action.payload
  const fieldsSpec = TEXT_FIELDS[action.kind] ?? []
  const [fields, setFields] = useState<Record<string, string>>(() => Object.fromEntries(fieldsSpec.map(field => [field.key, String(payload[field.key] ?? '')])))
  const [json, setJson] = useState(() => JSON.stringify(payload, null, 2))
  const [note, setNote] = useState('')
  const queryClient = useQueryClient()
  const decided = () => {
    void queryClient.invalidateQueries({ queryKey: ['business-actions'] })
    void queryClient.invalidateQueries({ queryKey: ['business-actions-summary'] })
  }
  const approve = useMutation({
    mutationFn: () => {
      const edited = editedPayload(action, fields, json)
      if (!edited) throw Object.assign(new Error('invalid'), { code: 'invalid_action_payload' })
      return client.approveBusinessAction(action.id, { payload: edited, ...(note.trim() ? { note: note.trim() } : {}) })
    },
    onSettled: decided,
  })
  const reject = useMutation({ mutationFn: () => client.rejectBusinessAction(action.id, note.trim() || undefined), onSettled: decided })
  const editable = canDecide && (action.status === 'pending' || action.status === 'failed')
  const id = `action-${action.id}`

  return (
    <article className={PANEL_CLASS} aria-labelledby={`${id}-title`}>
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <Badge size="sm" variant="info">{ACTION_LABEL[action.kind]}</Badge>
            <Badge size="sm" variant={STATUS_VARIANT[action.status]}>{STATUS_LABEL[action.status]}</Badge>
            {action.auto_policy && <Badge size="sm">Automática: {action.auto_policy === 'internal_report' ? 'informe interno' : 'respuesta de FAQ'}</Badge>}
          </div>
          <h2 id={`${id}-title`} className="mt-1.5 text-[15px] font-semibold text-text-primary">{action.title}</h2>
          <p className="text-[12px] text-text-tertiary">{action.definition_name ?? 'Agente'} · {new Date(action.created_at.replace(' ', 'T') + 'Z').toLocaleString('es-CO')}</p>
        </div>
      </div>
      {action.rationale && <p className="mt-2 text-[13px] text-text-secondary">{action.rationale}</p>}
      {action.error_code && <InlineAlert className="mt-3">{errorCopy(action.error_code)}</InlineAlert>}
      <div className="mt-3 space-y-3">
        {action.kind === 'crm_update' ? (
          <Field id={`${id}-json`} label="Cambio que se hará en el CRM (JSON)">
            <textarea id={`${id}-json`} rows={8} readOnly={!editable} className={cn(SELECT_CLASS, 'h-auto py-2 font-mono text-[12px]')} value={json} onChange={event => setJson(event.target.value)} />
          </Field>
        ) : (
          fieldsSpec.map(field => (
            <Field key={field.key} id={`${id}-${field.key}`} label={field.label}>
              {field.multiline ? (
                <textarea id={`${id}-${field.key}`} rows={7} readOnly={!editable} className={cn(SELECT_CLASS, 'h-auto py-2')} value={fields[field.key] ?? ''} onChange={event => setFields(prev => ({ ...prev, [field.key]: event.target.value }))} />
              ) : (
                <Input id={`${id}-${field.key}`} inputSize="sm" readOnly={!editable} value={fields[field.key] ?? ''} onChange={event => setFields(prev => ({ ...prev, [field.key]: event.target.value }))} />
              )}
            </Field>
          ))
        )}
        {action.kind === 'report' && <p className="text-[12px] text-text-tertiary">Va solo a los canales internos configurados en el agente (Slack o correos de administradores).</p>}
      </div>
      {editable && (
        <div className="mt-4 flex flex-wrap items-end gap-2">
          <div className="min-w-[12rem] flex-1">
            <Field id={`${id}-note`} label="Nota (opcional)">
              <Input id={`${id}-note`} inputSize="sm" value={note} onChange={event => setNote(event.target.value)} />
            </Field>
          </div>
          <Button variant="ghost" leftIcon={<X className="h-4 w-4" />} loading={reject.isPending} onClick={() => reject.mutate()}>Rechazar</Button>
          <Button variant="primary" leftIcon={<Check className="h-4 w-4" />} loading={approve.isPending} onClick={() => approve.mutate()}>
            {action.kind === 'report' ? 'Aprobar y entregar' : action.status === 'failed' ? 'Reintentar' : 'Aprobar y enviar'}
          </Button>
        </div>
      )}
      {(approve.isError || reject.isError) && <InlineAlert className="mt-3">{errorCopy(((approve.error ?? reject.error) as ApiError).code) }</InlineAlert>}
      {approve.data && <p role="status" className={cn('mt-3 text-sm', approve.data.status === 'done' ? 'text-status-success' : 'text-status-error')}>{approve.data.status === 'done' ? 'Enviado.' : errorCopy(approve.data.error_code)}</p>}
      {action.external_id && action.status === 'done' && <p className="mt-2 text-[12px] text-text-tertiary">Referencia: {action.external_id}</p>}
    </article>
  )
}
