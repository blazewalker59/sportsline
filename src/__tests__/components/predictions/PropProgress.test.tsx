// @vitest-environment happy-dom
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { PropProgress } from '@/components/predictions/PredictionParts'

afterEach(cleanup)

describe('PropProgress', () => {
  it('shows the stat now against its line, and what’s left', () => {
    const { container } = render(
      <PropProgress
        progress={{ current: 161, target: 250, label: 'pass yds' }}
      />,
    )
    expect(container.textContent).toBe('161 of 250 pass yds89 to go')
  })

  it('for a Not leg, the room left under the line, no check', () => {
    const { container } = render(
      <PropProgress
        progress={{ current: 22, target: 32, label: 'pass att' }}
        side="no"
      />,
    )
    expect(container.textContent).toBe('22 of 32 pass att9 to spare')
  })

  it('a spread as the lead', () => {
    const { container } = render(
      <PropProgress
        progress={{ current: -4, target: 3, label: 'pts', margin: true }}
      />,
    )
    expect(container.textContent).toBe('Down 4 · by 3+7 to go')
  })
})
