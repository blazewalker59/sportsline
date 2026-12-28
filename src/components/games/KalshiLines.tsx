/**
 * A Game on Kalshi: the way to its page, and what each side of its winner,
 * main spread and main total costs now.
 */

import type { GameKalshi } from '@/lib/kalshi/gameLines'
import type { GameSummary } from '@/lib/model/timeline'
import { SectionLabel } from '@/components/signal/Section'
import { formatPrice } from '@/lib/model/price'
import { usePriceDisplay } from '@/lib/viewer/useViewer'

const signed = (n: number) => `${n < 0 ? '−' : '+'}${Math.abs(n)}`

export function KalshiLines({
  game,
  kalshi: { url, winner, spread, total },
}: {
  game: GameSummary
  kalshi: GameKalshi
}) {
  const display = usePriceDisplay()
  const price = (p: number) => <b>{formatPrice(p, display)}</b>
  const sides = [
    { team: game.awayTeam, side: 'away', total: 'O', cost: total?.over },
    { team: game.homeTeam, side: 'home', total: 'U', cost: total?.under },
  ] as const
  return (
    <section
      aria-label="Kalshi"
      data-game-kalshi=""
      className="flex flex-col gap-3"
    >
      <SectionLabel title="Lines" className="mb-0">
        <a
          href={url}
          target="_blank"
          rel="noreferrer"
          className="key inline-flex h-8 items-center justify-center rounded-control px-3 text-3xs font-bold uppercase"
        >
          Open in Kalshi&nbsp;<span aria-hidden="true">↗</span>
        </a>
      </SectionLabel>
      {(winner || spread || total) && (
        <table className="w-full rounded-card border border-border bg-surface text-sm tabular-nums">
          <thead>
            <tr className="text-3xs text-muted uppercase">
              <td className="pt-3 pl-4" />
              {winner && <Head>Winner</Head>}
              {spread && <Head>Spread</Head>}
              {total && <Head>Total</Head>}
            </tr>
          </thead>
          <tbody>
            {sides.map((s) => (
              <tr key={s.side} className="last:*:pb-3">
                <th scope="row" className="py-1.5 pl-4 text-left font-bold">
                  {s.team.abbreviation}
                </th>
                {winner && <Cell>{price(winner[s.side])}</Cell>}
                {spread && (
                  <Cell line={signed(spread[s.side].line)}>
                    {price(spread[s.side].price)}
                  </Cell>
                )}
                {total && s.cost !== undefined && (
                  <Cell line={`${s.total} ${total.line}`}>{price(s.cost)}</Cell>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  )
}

function Head({ children }: { children: React.ReactNode }) {
  return (
    <th scope="col" className="pt-3 pr-4 text-right font-normal">
      {children}
    </th>
  )
}

function Cell({
  line,
  children,
}: {
  line?: string
  children: React.ReactNode
}) {
  return (
    <td className="py-1.5 pr-4 text-right whitespace-nowrap">
      {line && <span className="mr-1.5 text-muted">{line}</span>}
      {children}
    </td>
  )
}
