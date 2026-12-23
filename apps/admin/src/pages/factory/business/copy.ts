import type { AutonomousAgentConnector, BusinessActionKind, BusinessActionStatus, BusinessOrgProfile, BusinessRecipe } from '../../../types'

export const PROFILE_LABEL: Record<BusinessOrgProfile, string> = {
  doblesaque: 'DobleSaque',
  smartcoderlabs: 'Smart Coder Labs',
  generic: 'Otra empresa',
}

export const AREA_LABEL: Record<string, string> = {
  finanzas: 'Finanzas',
  ventas: 'Ventas',
  servicio: 'Servicio al cliente',
  operaciones: 'Operaciones',
  gerencia: 'Gerencia',
  personas: 'Personas',
}

export const CONNECTOR_LABEL: Record<string, string> = {
  gmail: 'Gmail',
  whatsapp_kapso: 'WhatsApp (Kapso)',
  twenty_crm: 'Twenty CRM',
  doblesaque_backoffice: 'Backoffice DobleSaque',
  resend: 'Resend (correo)',
  slack: 'Slack',
}

export const ACTION_LABEL: Record<BusinessActionKind, string> = {
  email_draft: 'Correo',
  whatsapp_draft: 'WhatsApp',
  crm_update: 'Cambio en el CRM',
  report: 'Informe interno',
}

export const STATUS_LABEL: Record<BusinessActionStatus, string> = {
  pending: 'Pendiente',
  approved: 'Aprobada',
  executing: 'Enviando…',
  done: 'Enviada',
  failed: 'Falló',
  rejected: 'Rechazada',
}

/** Validation and API error codes, in words an owner understands. */
const ERROR_COPY: Record<string, string> = {
  connectors_required: 'Falta conectar lo que esta receta necesita (paso 2).',
  recipe_inputs_required: 'Faltan datos obligatorios de la receta (paso 3).',
  baseline_required: 'Mide antes de automatizar: escribe al menos un valor de línea base (paso 3).',
  approval_required: 'La aprobación humana es obligatoria.',
  unknown_recipe: 'Esta receta ya no existe.',
  recipe_not_available_for_profile: 'Esta receta no aplica a este tipo de empresa.',
  invalid_business_connector: 'Una de las conexiones elegidas no es de esta organización o fue revocada.',
  too_many_sandbox_hosts: 'Demasiados servicios conectados para un solo agente (máximo 16).',
  invalid_weekly_expression: 'El horario semanal no es válido.',
  gmail_not_configured: 'Gmail no está configurado en el servidor.',
  agent_name_exists: 'Ya hay un agente con ese nombre. Cámbialo en el paso 5.',
  invalid_action_transition: 'Esta acción ya no está pendiente.',
  invalid_action_payload: 'El contenido editado no es válido para este tipo de acción.',
  no_email_connector: 'No hay Gmail ni Resend conectado a este agente.',
  no_whatsapp_connector: 'No hay WhatsApp conectado a este agente.',
  no_crm_connector: 'No hay CRM conectado a este agente.',
  invalid_connector_url: 'La URL debe empezar por https:// y ser pública.',
  invalid_connector: 'Revisa los datos del conector.',
  invalid_connector_secret: 'La clave no tiene el formato esperado.',
  connector_url_not_public: 'La URL apunta a una dirección privada; usa la URL pública.',
  encryption_required: 'El servidor no tiene clave de cifrado configurada: no se pueden guardar secretos.',
}

export function errorCopy(code: string | null | undefined): string {
  if (!code) return 'Algo salió mal. Intenta de nuevo.'
  if (ERROR_COPY[code]) return ERROR_COPY[code]
  const http = /^(gmail|kapso|twenty|resend|mcp)_http_(\d{3})$/.exec(code)
  if (http) {
    const service = { gmail: 'Gmail', kapso: 'Kapso', twenty: 'Twenty', resend: 'Resend', mcp: 'El backoffice' }[http[1] as 'gmail']
    if (http[2] === '401' || http[2] === '403') return `${service} rechazó la clave o el permiso (${http[2]}). Revisa la conexión.`
    return `${service} respondió con error ${http[2]}.`
  }
  return `Error: ${code}`
}

/** Connected connectors that are usable (not revoked). */
export function usableConnectors(connectors: AutonomousAgentConnector[] | undefined): AutonomousAgentConnector[] {
  return (connectors ?? []).filter(connector => connector.health !== 'revoked' && connector.secret_configured)
}

/** Each need of a recipe and whether one of its alternatives is connected. */
export function needStatus(recipe: BusinessRecipe, connectedKinds: string[]): { need: string; kinds: string[]; met: boolean }[] {
  return recipe.needs.map(need => {
    const kinds = need.split('|')
    return { need, kinds, met: kinds.some(kind => connectedKinds.includes(kind)) }
  })
}

/** Best guess of which company this org is, from its name. */
export function guessProfile(orgName: string | undefined): BusinessOrgProfile {
  const name = (orgName ?? '').toLowerCase()
  if (name.includes('doble')) return 'doblesaque'
  if (name.includes('smart')) return 'smartcoderlabs'
  return 'generic'
}
