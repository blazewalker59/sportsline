/** ESPN's position ids by name, per sport. Pure; shared by server and page. */

import type { FantasySport } from './sports'

/** ESPN's default position ids, per sport. */
export const POSITIONS: Record<
  FantasySport,
  Readonly<Record<number, string>>
> = {
  football: { 1: 'QB', 2: 'RB', 3: 'WR', 4: 'TE', 5: 'K', 16: 'D/ST' },
  basketball: { 1: 'PG', 2: 'SG', 3: 'SF', 4: 'PF', 5: 'C' },
  baseball: {
    1: 'SP',
    2: 'C',
    3: '1B',
    4: '2B',
    5: '3B',
    6: 'SS',
    7: 'OF',
    8: 'OF',
    9: 'OF',
    10: 'DH',
    11: 'RP',
  },
}
