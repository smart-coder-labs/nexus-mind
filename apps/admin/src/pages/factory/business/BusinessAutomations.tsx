import { useMemo, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { CheckCircle2, Circle, RefreshCw, ShieldCheck } from 'lucide-react'
import { createClient } from '../../../api/client'
import { useAuth } from '../../../auth/AuthContext'
import { Badge } from '../../../components/ui/Badge'
import { Button } from '../../../components/ui/Button'
import { cn } from '../../../lib/utils'
import type { BusinessOrgProfile, BusinessRecipe } from '../../../types'
import { CardListSkeleton, InlineAlert, LINK_CLASS, PANEL_CLASS, PageHeader, PermissionDenied, SELECT_CLASS, SectionHeading } from '../govern/ui'
import { ConnectorPanel } from './ConnectorPanel'
import { AREA_LABEL, CONNECTOR_LABEL, PROFILE_LABEL, errorCopy, guessProfile, needStatus, usableConnectors } from './copy'
import { RecipeWizard, type WizardResult } from './RecipeWizard'

export default function BusinessAutomations() {
  const { session } = useAuth()
  const permissions = session?.user.permissions ?? []
  const canRead = permissions.includes('autonomous_agent:read')
  const canCreate = permissions.includes('autonomous_agent:create')
  const canManage = permissions.includes('autonomous_agent:manage_connectors')
  const client = useMemo(() => createClient(), [session])
  const queryClient = useQueryClient()
  const [profile, setProfile] = useState<BusinessOrgProfile>(() => guessProfile(session?.org.name))
  const [selected, setSelected] = useState<BusinessRecipe | null>(null)
  const [done, setDone] = useState<WizardResult | null>(null)

  const catalog = useQuery({ queryKey: ['business-recipes'], queryFn: () => client.listBusinessRecipes(), enabled: canRead })
  const connectors = useQuery({ queryKey: ['autonomous-connectors'], queryFn: () => client.listAutonomousAgentConnectors(), enabled: canRead })
  const agents = useQuery({
    queryKey: ['business-agents'],
    enabled: canRead,
    queryFn: async () => {
      const list = (await client.listAutonomousAgents()).filter(agent => agent.template_key === 'business_automation' && agent.status !== 'archived')
      return Promise.all(list.map(agent => client.getAutonomousAgent(agent.id)))
    },
  })
  const pending = useQuery({ queryKey: ['business-actions-summary'], queryFn: () => client.getBusinessActionsSummary(), enabled: canRead })

  if (!canRead) return <PermissionDenied title="Automatizaciones de negocio" permission="autonomous_agent:read" what="ver las automatizaciones" />

  const usable = usableConnectors(connectors.data)
  const connectedKinds = Array.from(new Set(usable.map(connector => connector.kind)))
  const recipes = catalog.data?.catalog.recipes ?? []
  const agentsByRecipe = new Map<string, { id: string; name: string; status: string }[]>()
  for (const agent of agents.data ?? []) {
    const recipe = String(agent.revision.config.recipe ?? '')
    agentsByRecipe.set(recipe, [...(agentsByRecipe.get(recipe) ?? []), { id: agent.id, name: agent.name, status: agent.status }])
  }
  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: ['autonomous-connectors'] })
    void queryClient.invalidateQueries({ queryKey: ['business-agents'] })
    void queryClient.invalidateQueries({ queryKey: ['business-actions-summary'] })
  }

  return (
    <div className="p-6 md:p-8 min-w-0 max-w-7xl mx-auto space-y-8">
      <PageHeader
        title="Automatizaciones de negocio"
        subtitle={<>Las 12 automatizaciones de la guía para dueños y gerentes. Eliges una receta, conectas lo que necesita, mides cómo estás hoy y le pones horario. {catalog.data?.catalog.golden_rule ?? ''}</>}
        aside={pending.data && pending.data.pending > 0 ? <Link to="/factory/approvals" className={LINK_CLASS}><Badge variant="warning" size="sm">{pending.data.pending} por aprobar</Badge></Link> : undefined}
        action={
          <div className="flex items-center gap-2">
            <label htmlFor="business-profile" className="text-[12px] text-text-secondary">Empresa</label>
            <select id="business-profile" className={cn(SELECT_CLASS, 'w-auto')} value={profile} onChange={event => setProfile(event.target.value as BusinessOrgProfile)}>
              {(Object.keys(PROFILE_LABEL) as BusinessOrgProfile[]).map(key => <option key={key} value={key}>{PROFILE_LABEL[key]}</option>)}
            </select>
            <Button size="sm" variant="ghost" aria-label="Actualizar" leftIcon={<RefreshCw className="h-4 w-4" />} onClick={refresh}>Actualizar</Button>
          </div>
        }
      />

      {done && (
        <div role="status" className={cn(PANEL_CLASS, 'flex flex-wrap items-center gap-3')}>
          <ShieldCheck className="h-5 w-5 text-status-success" aria-hidden="true" />
          {done.enabled ? (
            <p className="text-sm text-text-primary">Listo: el agente quedó activo. Lo que prepare llegará a <Link className={LINK_CLASS} to="/factory/approvals">Aprobaciones</Link>.</p>
          ) : (
            <p className="text-sm text-text-primary">El agente se creó pero quedó apagado: {done.errors.map(errorCopy).join(' ')} Corrígelo en <Link className={LINK_CLASS} to="/factory/agents">Agentes</Link>.</p>
          )}
          <Button size="sm" variant="ghost" onClick={() => setDone(null)}>Cerrar</Button>
        </div>
      )}

      {(catalog.isError || connectors.isError) && <InlineAlert onRetry={refresh}>No se pudo cargar el catálogo o las conexiones.</InlineAlert>}

      <section aria-labelledby="business-connections" className="space-y-3">
        <SectionHeading id="business-connections" title="1. Conexiones" description="Conecta una vez por organización. Cada conexión se guarda cifrada y solo se usa para leer datos o, cuando apruebas, para enviar." />
        {catalog.isLoading || connectors.isLoading ? <CardListSkeleton /> : catalog.data && (
          <ConnectorPanel client={client} catalog={catalog.data} connectors={usable} canManage={canManage} />
        )}
      </section>

      <section aria-labelledby="business-recipes" className="space-y-3">
        <SectionHeading id="business-recipes" title="2. Recetas" description={`Pensadas para ${PROFILE_LABEL[profile]}. Las que no aplican aparecen al final con la razón.`} />
        {catalog.isLoading ? <CardListSkeleton /> : (
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {[...recipes].sort((a, b) => Number(!a.org_profiles.includes(profile)) - Number(!b.org_profiles.includes(profile)) || a.number - b.number).map(recipe => {
              const available = recipe.org_profiles.includes(profile)
              const needs = needStatus(recipe, connectedKinds)
              const existing = agentsByRecipe.get(recipe.key) ?? []
              return (
                <article key={recipe.key} className={cn(PANEL_CLASS, 'flex flex-col', !available && 'opacity-60')} aria-label={recipe.title_es}>
                  <div className="flex items-start justify-between gap-2">
                    <span className="text-[12px] text-text-tertiary">#{recipe.number} · {AREA_LABEL[recipe.area] ?? recipe.area}</span>
                    {existing.some(agent => agent.status === 'enabled') && <Badge variant="success" size="sm">Activa</Badge>}
                  </div>
                  <h3 className="mt-1 text-[15px] font-semibold tracking-[-0.2px] text-text-primary">{recipe.title_es}</h3>
                  <p className="mt-1.5 flex-1 text-[13px] leading-normal text-text-secondary">{recipe.summary}</p>
                  {available ? (
                    <>
                      <ul className="mt-3 space-y-1 text-[12px]">
                        {needs.map(need => (
                          <li key={need.need} className="flex items-center gap-1.5">
                            {need.met ? <CheckCircle2 className="h-3.5 w-3.5 text-status-success" aria-hidden="true" /> : <Circle className="h-3.5 w-3.5 text-text-tertiary" aria-hidden="true" />}
                            <span className={need.met ? 'text-text-primary' : 'text-text-tertiary'}>{need.kinds.map(kind => CONNECTOR_LABEL[kind] ?? kind).join(' o ')}</span>
                          </li>
                        ))}
                      </ul>
                      {existing.length > 0 && <p className="mt-2 text-[12px] text-text-tertiary">Agentes: {existing.map(agent => agent.name).join(', ')}</p>}
                      {canCreate && (
                        <Button className="mt-3 self-start" size="sm" variant={existing.length ? 'secondary' : 'primary'} onClick={() => setSelected(recipe)}>
                          {existing.length ? 'Crear otro' : 'Configurar'}
                        </Button>
                      )}
                    </>
                  ) : (
                    <p className="mt-3 text-[12px] text-text-tertiary">{recipe.profile_availability[profile] ?? 'No aplica a este tipo de empresa.'}</p>
                  )}
                </article>
              )
            })}
          </div>
        )}
      </section>

      <section aria-labelledby="business-approvals" className={PANEL_CLASS}>
        <SectionHeading
          id="business-approvals"
          title="3. Aprobaciones"
          description="Todo lo que sale de la empresa (correos, WhatsApp, cambios en el CRM) espera a que una persona lo revise, lo edite si quiere y lo apruebe."
          action={<Link to="/factory/approvals" className={LINK_CLASS}>Abrir aprobaciones</Link>}
        />
      </section>

      {catalog.data && (
        <RecipeWizard
          client={client}
          catalog={catalog.data}
          recipe={selected}
          profile={profile}
          connectors={usable}
          onClose={() => setSelected(null)}
          onDone={result => {
            setSelected(null)
            setDone(result)
          }}
        />
      )}
    </div>
  )
}
