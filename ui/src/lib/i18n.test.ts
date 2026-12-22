import { describe, expect, it } from 'vitest'
import { formatDate, t } from './i18n'

describe('t', () => {
  it('fills in values and keeps unknown placeholders visible', () => {
    expect(t('message.blocked', { count: 3 })).toBe('Remote images blocked: 3')
    expect(t('message.blocked')).toBe('Remote images blocked: {count}')
  })
})

describe('formatDate', () => {
  const now = new Date(2026, 5, 15, 12)
  const at = (...parts: [number, number, number, number]) => new Date(...parts).getTime() / 1000

  it('shows the time only for today and the year only for other years', () => {
    expect(formatDate(at(2026, 5, 15, 9), now)).toMatch(/9/)
    expect(formatDate(at(2026, 5, 14, 9), now)).not.toMatch(/2026|:/)
    expect(formatDate(at(2025, 5, 14, 9), now)).toMatch(/2025|25/)
  })
})
