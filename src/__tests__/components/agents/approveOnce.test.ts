/**
 * Approving an Agent's proposal when the answer is lost: the proposal is
 * read rather than the error shown, and it's never approved twice.
 */

import { afterEach, describe, expect, it, vi } from 'vitest'
import type { TradeView } from '@/lib/agents/server'
import { approveOnce } from '@/components/agents/AgentTrading'

const server = vi.hoisted(() => ({
  approveTradeProposal: vi.fn(),
  getDecidedProposal: vi.fn(),
}))
vi.mock('@/lib/agents/server', () => server)

afterEach(() => vi.resetAllMocks())

const trade = (status: TradeView['status']) =>
  ({ id: 'tp1', status }) as unknown as TradeView

describe('approveOnce', () => {
  it('answers with the order when the approval went through', async () => {
    server.approveTradeProposal.mockRejectedValue(new Error('Failed to fetch'))
    server.getDecidedProposal.mockResolvedValue(trade('filled'))
    await expect(approveOnce('tp1')).resolves.toMatchObject({
      status: 'filled',
    })
    expect(server.approveTradeProposal).toHaveBeenCalledTimes(1)
  })

  it('answers "already decided" with the order it decided', async () => {
    server.approveTradeProposal.mockRejectedValue(
      new Error('This proposal has already been decided.'),
    )
    server.getDecidedProposal.mockResolvedValue(trade('unknown'))
    await expect(approveOnce('tp1')).resolves.toMatchObject({
      status: 'unknown',
    })
  })

  it('shows the error when it wasn’t approved', async () => {
    server.approveTradeProposal.mockRejectedValue(new Error('Expired.'))
    server.getDecidedProposal.mockResolvedValueOnce(trade('expired'))
    await expect(approveOnce('tp1')).rejects.toThrow('Expired.')
    server.getDecidedProposal.mockResolvedValueOnce(null)
    await expect(approveOnce('tp1')).rejects.toThrow('Expired.')
  })

  it('says it may have gone through when the proposal can’t be read', async () => {
    server.approveTradeProposal.mockRejectedValue(new Error('Failed to fetch'))
    server.getDecidedProposal.mockRejectedValue(new Error('Failed to fetch'))
    await expect(approveOnce('tp1')).rejects.toThrow(/may have been sent/)
    expect(server.approveTradeProposal).toHaveBeenCalledTimes(1)
  })
})
