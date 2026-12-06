/**
 * What a shared read needs to act for one Viewer (docs/adr/0013): the
 * database, the Worker env and who is asking. Server functions build it
 * from `viewerMiddleware`; the `/api/v1` routes from a bearer token or the
 * session cookie. Either way the same handler runs with the same input.
 */

import type { CloudflareEnv, Database } from '@/lib/db'
import type { ViewerProfile } from './session'

export interface ViewerContext {
  db: Database
  env: CloudflareEnv
  viewer: ViewerProfile
}
