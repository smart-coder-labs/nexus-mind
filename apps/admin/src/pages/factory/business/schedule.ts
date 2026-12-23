/**
 * Schedules for business automations in plain words, and the exact
 * expressions the backend scheduler parses (`automation/scheduler.rs`).
 */

/** `weekly` schedules: weekdays (MON…SUN, comma separated) then HH:MM. */
export const WEEKLY_EXPRESSION = /^(MON|TUE|WED|THU|FRI|SAT|SUN)(,(MON|TUE|WED|THU|FRI|SAT|SUN))* ([01]\d|2[0-3]):[0-5]\d$/i
const DAILY_EXPRESSION = /^([01]\d|2[0-3]):[0-5]\d$/

export const WEEKDAYS = [
  { code: 'MON', label: 'Lunes', short: 'Lun' },
  { code: 'TUE', label: 'Martes', short: 'Mar' },
  { code: 'WED', label: 'Miércoles', short: 'Mié' },
  { code: 'THU', label: 'Jueves', short: 'Jue' },
  { code: 'FRI', label: 'Viernes', short: 'Vie' },
  { code: 'SAT', label: 'Sábado', short: 'Sáb' },
  { code: 'SUN', label: 'Domingo', short: 'Dom' },
] as const

export type WeekdayCode = (typeof WEEKDAYS)[number]['code']

export interface ScheduleDraft {
  kind: 'manual' | 'interval' | 'daily' | 'weekly'
  /** HH:MM for daily/weekly. */
  time: string
  /** Selected days for weekly. */
  days: WeekdayCode[]
  /** Minutes for interval (≥ 15). */
  minutes: number
}

export function draftFromExpression(kind: ScheduleDraft['kind'], expression: string | null): ScheduleDraft {
  const draft: ScheduleDraft = { kind, time: '07:00', days: ['MON'], minutes: 60 }
  if (!expression) return draft
  if (kind === 'interval') return { ...draft, minutes: Math.max(15, Number(expression) || 60) }
  if (kind === 'daily' && DAILY_EXPRESSION.test(expression)) return { ...draft, time: expression }
  if (kind === 'weekly' && WEEKLY_EXPRESSION.test(expression)) {
    const [days, time] = expression.toUpperCase().split(' ')
    return { ...draft, time, days: days.split(',') as WeekdayCode[] }
  }
  return draft
}

/** The `{kind, expression}` the schedule API expects, or null when invalid. */
export function toExpression(draft: ScheduleDraft): { kind: ScheduleDraft['kind']; expression?: string } | null {
  switch (draft.kind) {
    case 'manual':
      return { kind: 'manual' }
    case 'interval':
      return Number.isFinite(draft.minutes) && draft.minutes >= 15 ? { kind: 'interval', expression: String(Math.round(draft.minutes)) } : null
    case 'daily':
      return DAILY_EXPRESSION.test(draft.time) ? { kind: 'daily', expression: draft.time } : null
    case 'weekly': {
      if (!draft.days.length || !DAILY_EXPRESSION.test(draft.time)) return null
      const ordered = WEEKDAYS.map(day => day.code).filter(code => draft.days.includes(code))
      return { kind: 'weekly', expression: `${ordered.join(',')} ${draft.time}` }
    }
  }
}

/** "Cada lunes y jueves a las 07:00", for people, not cron. */
export function describeSchedule(draft: ScheduleDraft): string {
  switch (draft.kind) {
    case 'manual':
      return 'Solo cuando lo ejecutes a mano'
    case 'interval':
      return draft.minutes % 60 === 0 ? `Cada ${draft.minutes / 60} h` : `Cada ${draft.minutes} minutos`
    case 'daily':
      return `Todos los días a las ${draft.time}`
    case 'weekly': {
      const names = WEEKDAYS.filter(day => draft.days.includes(day.code)).map(day => day.label.toLowerCase())
      if (!names.length) return 'Elige al menos un día'
      const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} y ${names[names.length - 1]}`
      return `Cada ${list} a las ${draft.time}`
    }
  }
}
