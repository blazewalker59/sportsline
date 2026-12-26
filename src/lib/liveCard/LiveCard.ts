/// <reference types="@cloudflare/workers-types" />
/**
 * One Viewer's Live Activity card on their iPhones (docs/adr/0017). Empty
 * for now, and nothing calls it: Cloudflare won't roll a Worker back past
 * a deploy that adds a Durable Object class, so the class goes out on its
 * own first and what it does goes out after, free to be rolled back.
 */

import { DurableObject } from 'cloudflare:workers'
import type { CloudflareEnv } from '@/lib/db'

export class LiveCard extends DurableObject<CloudflareEnv> {}
