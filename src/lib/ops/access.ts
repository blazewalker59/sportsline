/**
 * What every read of the admin screen runs first (docs/adr/0020): anyone
 * but the owner, signed in or not, is told what they'd be told about
 * something that doesn't exist.
 */

import { notFound } from '@tanstack/react-router'
import { createMiddleware } from '@tanstack/react-start'
import {
  setResponseHeader,
  setResponseStatus,
} from '@tanstack/react-start/server'
import { ownerAsking } from './owner'
import { getCloudflareEnv, getDb } from '@/lib/db'
import { safeErrors } from '@/lib/viewer/middleware'

export const ownerMiddleware = createMiddleware({ type: 'function' })
  .middleware([safeErrors])
  .server(async ({ next }) => {
    if (!(await ownerAsking())) {
      setResponseStatus(404)
      throw notFound()
    }
    setResponseHeader('Cache-Control', 'private, no-store')
    setResponseHeader('X-Robots-Tag', 'noindex')
    return next({ context: { env: getCloudflareEnv(), db: getDb() } })
  })
