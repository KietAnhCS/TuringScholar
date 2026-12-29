import { describe, expect, it } from 'vitest'
import { daysLeft, matches } from './conferences'

const sigir = { name: 'International Conference on Research (SIGIR 2027)', acronym: 'SIGIR', place: 'San Jose', link: 'https://a.org', year: 2027 }

describe('hội nghị', () => {
  it('đếm ngày còn lại theo lịch, không theo giờ', () => {
    const late = new Date(2026, 11, 29, 23, 50)
    expect(daysLeft('2026-12-30', late)).toBe(1)
    expect(daysLeft('2026-12-29', late)).toBe(0)
    expect(daysLeft('2026-12-01', late)).toBeLessThan(0)
    expect(daysLeft(undefined, late)).toBeNull()
  })

  it('lọc theo mọi chữ đã gõ', () => {
    expect(matches(sigir, 'sigir jose')).toBe(true)
    expect(matches(sigir, 'sigir hanoi')).toBe(false)
    expect(matches(sigir, '')).toBe(true)
  })
})
