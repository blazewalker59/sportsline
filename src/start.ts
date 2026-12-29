/**
 * Start's options: server functions' typed errors cross the wire as
 * themselves (src/lib/userError.ts), behind Start's own request check.
 */

import { createCsrfMiddleware, createStart } from '@tanstack/react-start'
import { userErrorAdapter } from '@/lib/userError'

export const startInstance = createStart(() => ({
  serializationAdapters: [userErrorAdapter],
  // Start's default when there's no start instance; with one, it's listed.
  requestMiddleware: [
    createCsrfMiddleware({ filter: (ctx) => ctx.handlerType === 'serverFn' }),
  ],
}))
