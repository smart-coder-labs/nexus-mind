import { useEffect, useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Check, CheckCircle2, Circle, ShieldCheck, X } from 'lucide-react'
import type { NexusMindClient } from '../../../api/client'
import { Badge } from '../../../components/ui/Badge'
import { Button } from '../../../components/ui/Button'
import { Input } from '../../../components/ui/Input'
import { Modal, ModalContent, ModalDescription, ModalFooter, ModalHeader, ModalTitle } from '../../../components/ui/Modal'
import { cn } from '../../../lib/utils'
import type { AutonomousAgentConnector, BusinessOrgProfile, BusinessRecipe, BusinessRecipeCatalog } from '../../../types'
import { Field, InlineAlert, SELECT_CLASS } from '../govern/ui'
import { ACTION_LABEL, CONNECTOR_LABEL, PROFILE_LABEL, errorCopy, needStatus } from './copy'
import { WEEKDAYS, describeSchedule, draftFromExpression, toExpression, type ScheduleDraft } from './schedule'

const STEPS = ['Elegir receta', 'Conectar', 'Línea base', 'Horario', 'Revisar y activar'] as const

type ApiError = Error & { code?: string }

export interface WizardResult {
  agentId: string
  enabled: boolean
  errors: string[]
}

/** Config a business-automation agent is created with (pure, tested). */
export function buildBusinessConfig(input: {
  recipe: BusinessRecipe
  profile: BusinessOrgProfile
  connectors: Record<string, string>
  inputs: Record<string, string>
  baseline: Record<string, string>
  autoDeliverReports: boolean
  autoReplyFaq: boolean
  knowledgeProject: string
  backofficeTools: string
}): Record<string, unknown> {
  const inputs: Record<string, string | number> = {}
  for (const [key, spec] of Object.entries(input.recipe.inputs)) {
    const raw = (input.inputs[key] ?? '').trim()
    if (!raw) continue
    inputs[key] = spec.type === 'integer' && Number.isFinite(Number(raw)) ? Number(raw) : raw
  }
  const baseline: Record<string, number> = {}
  for (const kpi of input.recipe.kpis) {
    const raw = (input.baseline[kpi.key] ?? '').replace(',', '.').trim()
    if (raw && Number.isFinite(Number(raw))) baseline[kpi.key] = Number(raw)
  }
  const tools = input.backofficeTools.split(',').map(tool => tool.trim()).filter(Boolean)
  return {
    recipe: input.recipe.key,
    org_profile: input.profile,
    connectors: input.connectors,
    inputs,
    baseline,
    approval_required: true,
    auto_deliver_reports: input.recipe.internal_auto_deliver && input.autoDeliverReports,
    whatsapp_auto_reply_faq: input.recipe.auto_reply_supported && input.autoReplyFaq,
    ...(input.knowledgeProject.trim() ? { knowledge_project: input.knowledgeProject.trim() } : {}),
    ...(tools.length ? { backoffice_tools: tools } : {}),
  }
}

export function RecipeWizard({
  client,
  catalog,
  recipe,
  profile,
  connectors,
  onClose,
  onDone,
}: {
  client: NexusMindClient
  catalog: BusinessRecipeCatalog
  recipe: BusinessRecipe | null
  profile: BusinessOrgProfile
  connectors: AutonomousAgentConnector[]
  onClose: () => void
  onDone: (result: WizardResult) => void
}) {
  const [step, setStep] = useState(0)
  const [chosen, setChosen] = useState<Record<string, string>>({})
  const [inputs, setInputs] = useState<Record<string, string>>({})
  const [baseline, setBaseline] = useState<Record<string, string>>({})
  const [schedule, setSchedule] = useState<ScheduleDraft>(() => draftFromExpression('manual', null))
  const [timezone, setTimezone] = useState('America/Bogota')
  const [name, setName] = useState('')
  const [autoReports, setAutoReports] = useState(false)
  const [autoReply, setAutoReply] = useState(false)
  const [knowledgeProject, setKnowledgeProject] = useState('')
  const [backofficeTools, setBackofficeTools] = useState('')
  const queryClient = useQueryClient()

  useEffect(() => {
    if (!recipe) return
    setStep(0)
    setInputs(Object.fromEntries(Object.entries(recipe.inputs).map(([key, spec]) => [key, spec.default == null ? '' : String(spec.default)])))
    setBaseline({})
    setSchedule(draftFromExpression(recipe.default_schedule.kind, recipe.default_schedule.expression))
    setName(`${recipe.number}. ${recipe.title_es}`)
    setAutoReports(false)
    setAutoReply(false)
    // Preselect the first connection of every kind the recipe can use.
    const kinds = [...recipe.needs, ...recipe.optional].flatMap(need => need.split('|'))
    const preset: Record<string, string> = {}
    for (const kind of kinds) {
      const first = connectors.find(connector => connector.kind === kind)
      if (first) preset[kind] = first.id
    }
    setChosen(preset)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recipe?.key])

  const needs = useMemo(() => (recipe ? needStatus(recipe, Object.keys(chosen).filter(kind => chosen[kind])) : []), [recipe, chosen])
  const usableKinds = useMemo(() => (recipe ? Array.from(new Set([...recipe.needs, ...recipe.optional].flatMap(need => need.split('|')))) : []), [recipe])
  const scheduleValue = toExpression(schedule)
  const missingInputs = recipe ? Object.entries(recipe.inputs).filter(([key, spec]) => spec.required && !(inputs[key] ?? '').trim()) : []
  const hasBaseline = recipe ? recipe.kpis.some(kpi => (baseline[kpi.key] ?? '').trim() && Number.isFinite(Number((baseline[kpi.key] ?? '').replace(',', '.')))) : false

  const canContinue = [
    true,
    needs.every(need => need.met),
    missingInputs.length === 0 && hasBaseline,
    scheduleValue !== null && timezone.trim().length > 0,
    name.trim().length > 0,
  ][step]

  const create = useMutation({
    mutationFn: async (): Promise<WizardResult> => {
      if (!recipe || !scheduleValue) throw new Error('incomplete')
      const connectorsByKind = Object.fromEntries(Object.entries(chosen).filter(([, id]) => id))
      const template = (await client.listAutonomousAgentTemplates()).find(item => item.key === 'business_automation')
      const detail = await client.createAutonomousAgent({
        name: name.trim(),
        description: recipe.summary,
        template_key: 'business_automation',
        config: buildBusinessConfig({ recipe, profile, connectors: connectorsByKind, inputs, baseline, autoDeliverReports: autoReports, autoReplyFaq: autoReply, knowledgeProject, backofficeTools }),
        budgets: template?.default_budgets ?? {},
      })
      const validated = await client.validateAutonomousAgent(detail.id)
      const errors = ((validated.revision.validation as { errors?: string[] } | null)?.errors ?? []).filter(Boolean)
      let enabled = false
      if (errors.length === 0) {
        await client.enableAutonomousAgent(detail.id)
        enabled = true
      }
      await client.putAutonomousAgentSchedule(detail.id, {
        kind: scheduleValue.kind,
        expression: scheduleValue.expression,
        timezone: timezone.trim(),
        misfire_policy: 'run_once',
        enabled: enabled && scheduleValue.kind !== 'manual',
      })
      return { agentId: detail.id, enabled, errors }
    },
    onSuccess: result => {
      void queryClient.invalidateQueries({ queryKey: ['autonomous-agents'] })
      void queryClient.invalidateQueries({ queryKey: ['business-agents'] })
      onDone(result)
    },
  })

  if (!recipe) return <Modal open={false} onOpenChange={() => undefined}>{null}</Modal>
  const profileInfo = catalog.catalog.profiles[profile]

  return (
    <Modal open onOpenChange={open => { if (!open) onClose() }} size="2xl" position="right">
      <div className="flex min-h-full flex-col">
        <ModalHeader className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <ModalTitle>{recipe.number}. {recipe.title_es}</ModalTitle>
            <ModalDescription>Para {PROFILE_LABEL[profile]} · Paso {step + 1} de {STEPS.length}: {STEPS[step]}</ModalDescription>
          </div>
          <Button size="sm" variant="ghost" aria-label="Cerrar" leftIcon={<X className="h-4 w-4" />} onClick={onClose} />
        </ModalHeader>
        <ol className="flex flex-wrap gap-2 px-6 pb-2" aria-label="Pasos">
          {STEPS.map((label, index) => (
            <li key={label} aria-current={index === step ? 'step' : undefined} className={cn('flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[12px]', index === step ? 'border-accent-on-dark text-text-primary' : 'border-border-primary text-text-tertiary')}>
              {index < step ? <Check className="h-3.5 w-3.5" aria-hidden="true" /> : <span aria-hidden="true">{index + 1}</span>}
              {label}
            </li>
          ))}
        </ol>
        <ModalContent className="flex-1 space-y-5">
          {step === 0 && (
            <div className="space-y-4 text-sm text-text-secondary">
              <p className="text-text-primary">{recipe.summary}</p>
              {recipe.profile_notes[profile] && <p>{recipe.profile_notes[profile]}</p>}
              <div>
                <p className="mb-1 text-[12px] font-medium text-text-secondary">Lo que propone (siempre para que alguien lo apruebe)</p>
                <div className="flex flex-wrap gap-1.5">
                  {recipe.actions.length ? recipe.actions.map(kind => <Badge key={kind} size="sm" variant="info">{ACTION_LABEL[kind]}</Badge>) : <Badge size="sm">Solo registros para revisar</Badge>}
                </div>
              </div>
              <div className="flex gap-2 rounded-lg border border-border-primary bg-foreground/[0.03] p-3">
                <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-accent-on-dark" aria-hidden="true" />
                <p>{catalog.catalog.golden_rule} Lo que el agente prepare aparece en <strong className="text-text-primary">Factory → Aprobaciones</strong>; ahí lo editas, lo apruebas o lo rechazas.</p>
              </div>
              {profileInfo.copy_rules.length > 0 && (
                <details>
                  <summary className="cursor-pointer text-[12px] text-text-tertiary">Reglas de redacción de {profileInfo.name}</summary>
                  <ul className="mt-2 list-disc space-y-1 pl-5 text-[12px]">{profileInfo.copy_rules.map(rule => <li key={rule}>{rule}</li>)}</ul>
                </details>
              )}
            </div>
          )}

          {step === 1 && (
            <div className="space-y-4">
              <p className="text-sm text-text-secondary">Elige qué conexión usa este agente. Si falta alguna, conéctala en la sección «Conexiones» de la página y vuelve aquí.</p>
              <ul className="space-y-2">
                {needs.map(need => (
                  <li key={need.need} className="flex items-center gap-2 text-sm">
                    {need.met ? <CheckCircle2 className="h-4 w-4 text-status-success" aria-hidden="true" /> : <Circle className="h-4 w-4 text-text-tertiary" aria-hidden="true" />}
                    <span className={need.met ? 'text-text-primary' : 'text-text-secondary'}>
                      Necesita {need.kinds.map(kind => CONNECTOR_LABEL[kind] ?? kind).join(' o ')}
                    </span>
                  </li>
                ))}
                {needs.length === 0 && <li className="text-sm text-text-secondary">Esta receta no necesita conexiones obligatorias.</li>}
              </ul>
              {usableKinds.map(kind => {
                const options = connectors.filter(connector => connector.kind === kind)
                return (
                  <Field key={kind} id={`wizard-connector-${kind}`} label={CONNECTOR_LABEL[kind] ?? kind} hint={options.length ? undefined : 'Sin conectar todavía.'}>
                    <select id={`wizard-connector-${kind}`} className={SELECT_CLASS} value={chosen[kind] ?? ''} disabled={!options.length} onChange={event => setChosen(prev => ({ ...prev, [kind]: event.target.value }))}>
                      <option value="">No usar</option>
                      {options.map(connector => <option key={connector.id} value={connector.id}>{connector.name}</option>)}
                    </select>
                  </Field>
                )
              })}
              {chosen.doblesaque_backoffice && (
                <Field id="wizard-backoffice-tools" label="Herramientas del backoffice que lee antes de cada ejecución" hint="Separadas por coma. Solo se usan herramientas de lectura; «Probar conexión» te muestra cuáles hay.">
                  <Input id="wizard-backoffice-tools" inputSize="sm" value={backofficeTools} onChange={event => setBackofficeTools(event.target.value)} placeholder="listar_clubes, resumen_mrr" />
                </Field>
              )}
            </div>
          )}

          {step === 2 && (
            <div className="space-y-5">
              {Object.keys(recipe.inputs).length > 0 && (
                <div className="space-y-4">
                  <h3 className="text-[15px] font-semibold text-text-primary">Datos de la receta</h3>
                  {Object.entries(recipe.inputs).map(([key, spec]) => (
                    <Field key={key} id={`wizard-input-${key}`} label={`${spec.label}${spec.required ? ' *' : ''}`}>
                      {spec.type === 'text' ? (
                        <textarea id={`wizard-input-${key}`} rows={4} className={cn(SELECT_CLASS, 'h-auto py-2')} value={inputs[key] ?? ''} onChange={event => setInputs(prev => ({ ...prev, [key]: event.target.value }))} />
                      ) : (
                        <Input id={`wizard-input-${key}`} inputSize="sm" type={spec.type === 'integer' ? 'number' : 'text'} value={inputs[key] ?? ''} onChange={event => setInputs(prev => ({ ...prev, [key]: event.target.value }))} />
                      )}
                    </Field>
                  ))}
                  {recipe.reads.knowledge !== undefined && (
                    <Field id="wizard-knowledge" label="Proyecto de NexusMind con el conocimiento de la empresa" hint="Sus memorias (políticas, preguntas frecuentes, precios) son lo único que el agente usa para responder.">
                      <Input id="wizard-knowledge" inputSize="sm" value={knowledgeProject} onChange={event => setKnowledgeProject(event.target.value)} placeholder="doblesaque" />
                    </Field>
                  )}
                </div>
              )}
              <div className="space-y-3">
                <h3 className="text-[15px] font-semibold text-text-primary">Línea base: mide antes de automatizar</h3>
                <p className="text-[12px] text-text-tertiary">Escribe cómo está hoy al menos uno de estos indicadores. Así sabrás en un mes si la automatización sirvió.</p>
                <div className="grid gap-3 sm:grid-cols-2">
                  {recipe.kpis.map(kpi => (
                    <Field key={kpi.key} id={`wizard-kpi-${kpi.key}`} label={`${kpi.label} (${kpi.unit})`}>
                      <Input id={`wizard-kpi-${kpi.key}`} inputSize="sm" inputMode="decimal" value={baseline[kpi.key] ?? ''} onChange={event => setBaseline(prev => ({ ...prev, [kpi.key]: event.target.value }))} placeholder="—" />
                    </Field>
                  ))}
                </div>
                {missingInputs.length > 0 && <p className="text-[12px] text-status-warning">Falta: {missingInputs.map(([, spec]) => spec.label).join(', ')}.</p>}
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="space-y-4">
              <fieldset className="space-y-2">
                <legend className="mb-1 text-[12px] font-medium text-text-secondary">¿Cuándo trabaja?</legend>
                {([
                  ['manual', 'Solo cuando yo lo pida'],
                  ['daily', 'Todos los días'],
                  ['weekly', 'Algunos días de la semana'],
                  ['interval', 'Cada cierto tiempo'],
                ] as const).map(([kind, label]) => (
                  <label key={kind} className="flex items-center gap-2 text-sm text-text-primary">
                    <input type="radio" name="wizard-schedule" checked={schedule.kind === kind} onChange={() => setSchedule(prev => ({ ...prev, kind }))} />
                    {label}
                  </label>
                ))}
              </fieldset>
              {schedule.kind === 'weekly' && (
                <div className="flex flex-wrap gap-1.5" role="group" aria-label="Días">
                  {WEEKDAYS.map(day => {
                    const on = schedule.days.includes(day.code)
                    return (
                      <button key={day.code} type="button" aria-pressed={on} className={cn('rounded-full border px-3 py-1 text-[12px]', on ? 'border-accent-on-dark text-text-primary' : 'border-border-primary text-text-tertiary')} onClick={() => setSchedule(prev => ({ ...prev, days: on ? prev.days.filter(code => code !== day.code) : [...prev.days, day.code] }))}>
                        {day.short}
                      </button>
                    )
                  })}
                </div>
              )}
              <div className="grid gap-3 sm:grid-cols-2">
                {(schedule.kind === 'daily' || schedule.kind === 'weekly') && (
                  <Field id="wizard-time" label="Hora">
                    <Input id="wizard-time" inputSize="sm" type="time" value={schedule.time} onChange={event => setSchedule(prev => ({ ...prev, time: event.target.value }))} />
                  </Field>
                )}
                {schedule.kind === 'interval' && (
                  <Field id="wizard-minutes" label="Cada cuántos minutos" hint="Mínimo 15.">
                    <Input id="wizard-minutes" inputSize="sm" type="number" min={15} value={String(schedule.minutes)} onChange={event => setSchedule(prev => ({ ...prev, minutes: Number(event.target.value) }))} />
                  </Field>
                )}
                {schedule.kind !== 'manual' && (
                  <Field id="wizard-tz" label="Zona horaria">
                    <Input id="wizard-tz" inputSize="sm" value={timezone} onChange={event => setTimezone(event.target.value)} />
                  </Field>
                )}
              </div>
              <p className="text-sm text-text-primary">{describeSchedule(schedule)}.</p>
            </div>
          )}

          {step === 4 && (
            <div className="space-y-4 text-sm">
              <Field id="wizard-name" label="Nombre del agente">
                <Input id="wizard-name" inputSize="sm" value={name} onChange={event => setName(event.target.value)} />
              </Field>
              <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-[13px]">
                <dt className="text-text-tertiary">Empresa</dt><dd className="text-text-primary">{PROFILE_LABEL[profile]}</dd>
                <dt className="text-text-tertiary">Conexiones</dt><dd className="text-text-primary">{Object.entries(chosen).filter(([, id]) => id).map(([kind]) => CONNECTOR_LABEL[kind] ?? kind).join(', ') || '—'}</dd>
                <dt className="text-text-tertiary">Horario</dt><dd className="text-text-primary">{describeSchedule(schedule)}</dd>
                <dt className="text-text-tertiary">Aprobación</dt><dd className="text-text-primary">Siempre: nada sale sin que alguien lo apruebe</dd>
              </dl>
              {recipe.internal_auto_deliver && (
                <label className="flex items-start gap-2">
                  <input type="checkbox" className="mt-1" checked={autoReports} onChange={event => setAutoReports(event.target.checked)} />
                  <span>
                    <span className="text-text-primary">Entregar el informe interno sin pedir aprobación</span>
                    <span className="block text-[12px] text-text-tertiary">Va solo al Slack conectado y a los correos de administradores que escribiste. Nunca a clientes.</span>
                  </span>
                </label>
              )}
              {recipe.auto_reply_supported && (
                <label className="flex items-start gap-2">
                  <input type="checkbox" className="mt-1" checked={autoReply} onChange={event => setAutoReply(event.target.checked)} />
                  <span>
                    <span className="text-text-primary">Responder solo preguntas frecuentes sin aprobación (no recomendado al empezar)</span>
                    <span className="block text-[12px] text-text-tertiary">Apagado por defecto. Lo que no esté literalmente en la FAQ siempre pasa a una persona.</span>
                  </span>
                </label>
              )}
              {create.isError && <InlineAlert>{errorCopy((create.error as ApiError).code) || (create.error as Error).message}</InlineAlert>}
            </div>
          )}
        </ModalContent>
        <ModalFooter className="flex justify-between gap-2">
          <Button variant="ghost" disabled={step === 0 || create.isPending} onClick={() => setStep(value => value - 1)}>Atrás</Button>
          {step < STEPS.length - 1 ? (
            <Button variant="primary" disabled={!canContinue} onClick={() => setStep(value => value + 1)}>Continuar</Button>
          ) : (
            <Button variant="primary" disabled={!canContinue} loading={create.isPending} onClick={() => create.mutate()}>Crear y activar</Button>
          )}
        </ModalFooter>
      </div>
    </Modal>
  )
}
