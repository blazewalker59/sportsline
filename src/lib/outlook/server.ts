/** The web's read of the Outlook; the read itself is ./read. */

import { createServerFn } from '@tanstack/react-start'
import { outlookInput, readOutlook } from './read'
import type { z } from 'zod'
import type { Outlook } from './outlook'
import { viewerMiddleware } from '@/lib/viewer/middleware'

export type {
  Outlook,
  OutlookConflict,
  OutlookGame,
  OutlookLine,
} from './outlook'

export const getOutlook = createServerFn({ method: 'GET' })
  .middleware([viewerMiddleware])
  .validator((data: z.input<typeof outlookInput>) => outlookInput.parse(data))
  .handler(({ data, context: { db, viewer } }): Promise<Outlook> =>
    readOutlook({ db, viewer }, data),
  )
