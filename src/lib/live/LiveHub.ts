/// <reference types="@cloudflare/workers-types" />
/**
 * The single relay between LiveGames and Viewers (docs/adr/0001, "Fan-out").
 * Each browser holds one hibernatable WebSocket; LiveGames publish Timeline
 * events here and the Hub forwards each Viewer only what their Follows
 * cover. It never stores Timeline data: D1 is the record, and each event
 * carries its change-log cursor, so after a reconnect a client asks for
 * the changes since its last (src/lib/timeline/changes.ts).
 */

import { DurableObject } from 'cloudflare:workers'
import type { CloudflareEnv } from '@/lib/db'
import type { TimelineEvent, TimelineFilter } from '@/lib/model/timeline'
import type { Whose } from './liveSockets'
import { coversEvent, followsFromParam } from '@/lib/model/timeline'

export const LIVE_PATH = '/live'
/** A socket closes with this when the sign-in behind it ends. */
export const SIGNED_OUT = 4401

/** How a socket is found again by whose it is (api/live.ts adds both). */
const tagsOf = (url: URL) =>
  (['viewer', 'token'] as const).flatMap((kind) => {
    const id = url.searchParams.get(kind)
    return id ? [`${kind}:${id}`] : []
  })

export class LiveHub extends DurableObject<CloudflareEnv> {
  constructor(ctx: DurableObjectState, env: CloudflareEnv) {
    super(ctx, env)
    // Keepalives are answered without waking the Hub from hibernation.
    ctx.setWebSocketAutoResponse(
      new WebSocketRequestResponsePair('ping', 'pong'),
    )
  }

  fetch(request: Request): Response {
    if (request.headers.get('Upgrade') !== 'websocket') {
      return new Response('Expected WebSocket', { status: 426 })
    }
    const url = new URL(request.url)
    const filter: TimelineFilter = {
      follows: followsFromParam(url.searchParams.get('follows')),
      includeRoutine: url.searchParams.get('routine') === '1',
      gameId: url.searchParams.get('game') ?? undefined,
    }
    const { 0: client, 1: server } = new WebSocketPair()
    this.ctx.acceptWebSocket(server, tagsOf(url))
    server.serializeAttachment(filter)
    return new Response(null, { status: 101, webSocket: client })
  }

  /**
   * Called by LiveGames with each poll's changes. Sockets sharing a filter
   * (every Timeline's socket asks for all Leagues) share one payload.
   */
  publish(events: Array<TimelineEvent>): void {
    const payloads = new Map<string, string | null>()
    for (const ws of this.ctx.getWebSockets()) {
      const filter = ws.deserializeAttachment() as TimelineFilter | null
      if (!filter) continue
      const key = JSON.stringify(filter)
      let payload = payloads.get(key)
      if (payload === undefined) {
        const visible = events.filter((e) => coversEvent(e, filter))
        payload = visible.length > 0 ? JSON.stringify(visible) : null
        payloads.set(key, payload)
      }
      if (payload === null) continue
      try {
        ws.send(payload)
      } catch {
        // Socket already closing; the close handler cleans up.
      }
    }
  }

  /** Close a sign-in's sockets, or all of a Viewer's. */
  hangUp(whose: Whose): void {
    const tag =
      'tokenId' in whose ? `token:${whose.tokenId}` : `viewer:${whose.viewerId}`
    for (const ws of this.ctx.getWebSockets(tag))
      ws.close(SIGNED_OUT, 'signed out')
  }

  /** How many sockets are open now (the admin screen); never whose. */
  openSockets(): number {
    return this.ctx.getWebSockets().length
  }

  webSocketClose(ws: WebSocket, code: number): void {
    // 1005/1006/1015 are reserved and may not be sent back.
    ws.close([1005, 1006, 1015].includes(code) ? 1000 : code, 'closing')
  }
}
