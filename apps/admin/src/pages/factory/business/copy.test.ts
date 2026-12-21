import { describe, expect, it } from 'vitest'
import type { AutonomousAgentConnector, BusinessRecipe } from '../../../types'
import { errorCopy, guessProfile, needStatus, usableConnectors } from './copy'

describe('business automation copy', () => {
  it('turns provider failures into plain Spanish', () => {
    expect(errorCopy('kapso_http_401')).toContain('Kapso rechazó la clave')
    expect(errorCopy('twenty_http_500')).toBe('Twenty respondió con error 500.')
    expect(errorCopy('baseline_required')).toContain('Mide antes de automatizar')
    expect(errorCopy(undefined)).toContain('Intenta de nuevo')
  })

  it('accepts any alternative of a need', () => {
    const recipe = { needs: ['twenty_crm', 'gmail|resend'] } as BusinessRecipe
    expect(needStatus(recipe, ['twenty_crm', 'resend']).every(need => need.met)).toBe(true)
    expect(needStatus(recipe, ['twenty_crm']).map(need => need.met)).toEqual([true, false])
  })

  it('ignores revoked or empty connectors', () => {
    const base: Omit<AutonomousAgentConnector, 'health' | 'secret_configured'> = { id: 'a', kind: 'gmail', name: 'g', metadata: {}, scopes: [], revocation_generation: 1, created_at: '', updated_at: '' }
    expect(usableConnectors([{ ...base, health: 'revoked', secret_configured: false }, { ...base, id: 'b', health: 'ready', secret_configured: true }]).map(c => c.id)).toEqual(['b'])
  })

  it('guesses the company from the org name', () => {
    expect(guessProfile('DobleSaque')).toBe('doblesaque')
    expect(guessProfile('Smart Coder Labs')).toBe('smartcoderlabs')
    expect(guessProfile('Acme')).toBe('generic')
  })
})
