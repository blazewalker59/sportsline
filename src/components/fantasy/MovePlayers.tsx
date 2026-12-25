/** Who a roster move adds (+) and drops (−), as league Activity marks them. */

import type { FantasyMove } from '@/lib/fantasy/moves'
import { cn } from '@/lib/utils'

export function MoveSign({ action }: { action: 'add' | 'drop' }) {
  return (
    <span
      role="img"
      aria-label={action === 'add' ? 'Add' : 'Drop'}
      className={cn(
        'w-3 shrink-0 text-center font-bold',
        action === 'add' ? 'text-positive' : 'text-negative',
      )}
    >
      {action === 'add' ? '+' : '−'}
    </span>
  )
}

export function MovePlayers({
  move: { add, drop, bid },
}: {
  move: Pick<FantasyMove, 'add' | 'drop' | 'bid'>
}) {
  return (
    <ul className="min-w-0 text-sm font-semibold">
      {add && (
        <li className="flex gap-2">
          <MoveSign action="add" />
          <span className="min-w-0 break-words">
            {add.name}
            {bid !== null && ` ($${bid})`}
          </span>
        </li>
      )}
      {drop && (
        <li className="flex gap-2">
          <MoveSign action="drop" />
          <span className="min-w-0 break-words">{drop.name}</span>
        </li>
      )}
    </ul>
  )
}
