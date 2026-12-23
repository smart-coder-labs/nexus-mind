import { describe, expect, it } from 'vitest'
import { WEEKLY_EXPRESSION, describeSchedule, draftFromExpression, toExpression } from './schedule'

describe('business automation schedules', () => {
  it('builds the weekly expression the backend parses, in weekday order', () => {
    expect(toExpression({ kind: 'weekly', time: '07:00', days: ['THU', 'MON'], minutes: 60 })).toEqual({ kind: 'weekly', expression: 'MON,THU 07:00' })
    expect(toExpression({ kind: 'weekly', time: '07:00', days: [], minutes: 60 })).toBeNull()
    expect(toExpression({ kind: 'weekly', time: '7:00', days: ['MON'], minutes: 60 })).toBeNull()
  })

  it('rejects intervals under 15 minutes', () => {
    expect(toExpression({ kind: 'interval', time: '', days: [], minutes: 10 })).toBeNull()
    expect(toExpression({ kind: 'interval', time: '', days: [], minutes: 30 })).toEqual({ kind: 'interval', expression: '30' })
  })

  it('round-trips stored expressions', () => {
    const draft = draftFromExpression('weekly', 'TUE,THU 09:00')
    expect(draft.days).toEqual(['TUE', 'THU'])
    expect(toExpression(draft)?.expression).toBe('TUE,THU 09:00')
    expect(WEEKLY_EXPRESSION.test('MON 07:00')).toBe(true)
    expect(WEEKLY_EXPRESSION.test('LUN 07:00')).toBe(false)
  })

  it('says it in plain Spanish', () => {
    expect(describeSchedule({ kind: 'weekly', time: '07:00', days: ['MON', 'THU'], minutes: 0 })).toBe('Cada lunes y jueves a las 07:00')
    expect(describeSchedule({ kind: 'daily', time: '08:30', days: [], minutes: 0 })).toBe('Todos los días a las 08:30')
    expect(describeSchedule({ kind: 'interval', time: '', days: [], minutes: 30 })).toBe('Cada 30 minutos')
  })
})
