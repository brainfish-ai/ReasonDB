import { describe, expect, it } from 'vitest'
import { needsConfirmation, toCountQuery } from './mutations'

describe('needsConfirmation', () => {
  it.each([
    ["DELETE FROM contracts WHERE metadata.region = 'EU'", true],
    ['delete from contracts', true],
    ["UPDATE contracts SET tags = ('x')", true],
    ["UPDATE contracts SET tags = ('x') WHERE id = 'a'", false],
    ['SELECT * FROM contracts', false],
    ["SELECT * FROM contracts WHERE title = 'DELETE FROM contracts'", false],
  ])('%s: %s', (statement, expected) => {
    expect(needsConfirmation(statement)).toBe(expected)
  })
})

describe('toCountQuery', () => {
  it('keeps the table and WHERE of a DELETE', () => {
    expect(toCountQuery("DELETE FROM contracts WHERE metadata.region = 'EU'")).toBe(
      "SELECT COUNT(*) FROM contracts WHERE metadata.region = 'EU'",
    )
  })

  it('counts the whole table for an UPDATE without WHERE', () => {
    expect(toCountQuery("UPDATE contracts SET title = 'x'")).toBe('SELECT COUNT(*) FROM contracts')
  })
})
