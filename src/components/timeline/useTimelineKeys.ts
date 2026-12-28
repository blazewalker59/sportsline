/**
 * The Timeline's keyboard (lib/keys/keymap.ts): [ ] step through the
 * tabs, { } through what the board narrows to, ⌘⌫ (or Esc, with no pane
 * open) shows everything, J/K move through the plays with the wide pane's
 * Game following, and the palette offers what's loaded: the day's Games,
 * their Teams and Players, the Leagues, the open Predictions and the
 * Matchups. The keys themselves are the keymap's; this only says what
 * they do here.
 */

import { useNavigate } from '@tanstack/react-router'
import { useLayoutEffect, useMemo, useRef } from 'react'
import { pageKey } from './scopePages'
import { gameStatusLabel } from './gameStatus'
import type { ScopePage } from './scopePages'
import type { PaletteItem } from '@/components/keys/Keyboard'
import type { GameSummary, TimelineItem } from '@/lib/model/timeline'
import type { FantasyLeagueView } from '@/lib/fantasy/server'
import type { PredictionView } from '@/lib/kalshi/predictionViews'
import type { RowItem } from '@/lib/model/leagues'
import type { GamesFilter, Scope } from '@/lib/model/scope'
import {
  NAV_ITEM,
  moveListFocus,
  useCommand,
  usePaletteItems,
} from '@/components/keys/Keyboard'
import { rowItemName } from '@/components/brand/RowItemMark'
import { neighborScope, scopeStops } from '@/lib/model/scope'
import { useTimeZone } from '@/lib/time/useTimeZone'

type Tiled = Exclude<ScopePage, { kind: 'all' }>

export function useTimelineKeys({
  scope,
  gamesFilter,
  goToScope,
  boardPages,
  currentPage,
  narrowed,
  narrow,
  clear,
  paneOpen,
  closePane,
  gameId,
  games,
  items,
  predictions,
  leagues,
  rowItems,
  openPrediction,
  openMatchup,
}: {
  scope: Scope
  gamesFilter: GamesFilter
  goToScope: (s: Scope) => void
  /** What the board narrows to, in its order. */
  boardPages: ReadonlyArray<Tiled>
  currentPage: string
  narrowed: boolean
  /** Narrow to a page (never toggling it off, as a second tap does). */
  narrow: (page: Tiled) => void
  clear: () => void
  /** The wide Timeline's pane is open (a Game, Prediction or Matchup). */
  paneOpen: boolean
  closePane: () => void
  /** The Game open (in the pane, or on a phone in the feed's place). */
  gameId: string | null
  games: ReadonlyArray<GameSummary>
  items: ReadonlyArray<TimelineItem>
  predictions: ReadonlyArray<PredictionView>
  leagues: ReadonlyArray<FantasyLeagueView>
  rowItems: ReadonlyArray<RowItem>
  openPrediction: (id: string) => void
  openMatchup: (id: string) => void
}) {
  const navigate = useNavigate()
  const timeZone = useTimeZone()

  const stepScope = (delta: 1 | -1) => {
    const next = neighborScope(scopeStops(gamesFilter), scope, delta)
    if (!next) return false
    goToScope(next)
    return true
  }
  useCommand('timeline.previous-scope', () => stepScope(-1))
  useCommand('timeline.next-scope', () => stepScope(1))

  const stepNarrowing = (delta: 1 | -1) => {
    if (boardPages.length === 0) return false
    const at = boardPages.findIndex((p) => pageKey(p) === currentPage)
    // From everything: the first (or last); else around the board.
    const next =
      at < 0
        ? delta === 1
          ? 0
          : boardPages.length - 1
        : (at + delta + boardPages.length) % boardPages.length
    narrow(boardPages[next])
    return true
  }
  useCommand('timeline.previous-narrowing', () => stepNarrowing(-1))
  useCommand('timeline.next-narrowing', () => stepNarrowing(1))

  useCommand('timeline.clear-narrowing', (e) => {
    // Esc closes the pane first (as it always has), then widens.
    if (e?.key === 'Escape' && paneOpen) {
      closePane()
      return true
    }
    if (!narrowed) return false
    clear()
    return true
  })

  // J/K: the wide pane's Game follows the play chosen.
  const move = (delta: 1 | -1, e: KeyboardEvent | null) => {
    const onItem = (document.activeElement as HTMLElement | null)?.matches(
      NAV_ITEM,
    )
    if (e?.key.startsWith('Arrow') && !onItem) return false
    const el = moveListFocus(delta)
    if (!el) return false
    const to = el.dataset.gameId
    if (paneOpen && gameId && to && to !== gameId)
      void navigate({
        to: '/',
        search: (prev) => ({ ...prev, game: to, play: undefined }),
        replace: true,
        resetScroll: false,
      })
    return true
  }
  useCommand('list.next', (e) => move(1, e))
  useCommand('list.previous', (e) => move(-1, e))

  // The palette's rows run whatever these are by then, not at listing.
  const act = useRef({
    narrow,
    goToScope,
    openPrediction,
    openMatchup,
    navigate,
  })
  useLayoutEffect(() => {
    act.current = { narrow, goToScope, openPrediction, openMatchup, navigate }
  })
  const paletteItems = useMemo((): Array<PaletteItem> => {
    const a = () => act.current
    const out: Array<PaletteItem> = []
    const teams = new Map<string, GameSummary['awayTeam']>()
    for (const g of games) {
      out.push({
        id: `game:${g.id}`,
        group: 'Games',
        label: `${g.awayTeam.abbreviation} @ ${g.homeTeam.abbreviation}`,
        hint: `${g.league.toUpperCase()} · ${
          g.status === 'scheduled'
            ? gameStatusLabel(g, timeZone)
            : `${g.score.away}–${g.score.home} ${gameStatusLabel(g, timeZone)}`
        }`,
        keywords: `${g.awayTeam.name} ${g.homeTeam.name}`,
        run: () => a().narrow({ kind: 'game', id: g.id, game: g }),
      })
      teams.set(g.awayTeam.id, g.awayTeam)
      teams.set(g.homeTeam.id, g.homeTeam)
    }
    for (const t of teams.values())
      out.push({
        id: `team:${t.id}`,
        group: 'Teams',
        label: t.name,
        hint: t.abbreviation,
        run: () =>
          void a().navigate({ to: '/teams/$teamId', params: { teamId: t.id } }),
      })
    const players = new Map<string, string>()
    for (const i of items) for (const p of i.players) players.set(p.id, p.name)
    for (const [id, name] of players)
      out.push({
        id: `player:${id}`,
        group: 'Players',
        label: name,
        run: () =>
          void a().navigate({
            to: '/players/$playerId',
            params: { playerId: id },
          }),
      })
    for (const l of rowItems)
      out.push({
        id: `league:${l}`,
        group: 'Leagues',
        label: rowItemName(l),
        keywords: l,
        run: () => a().goToScope(l),
      })
    for (const l of rowItems)
      out.push({
        id: `standings:${l}`,
        group: 'Leagues',
        label: `${rowItemName(l)} standings`,
        keywords: l,
        run: () =>
          void a().navigate({
            to: '/standings/$league',
            params: { league: l },
          }),
      })
    for (const p of predictions)
      out.push({
        id: `prediction:${p.id}`,
        group: 'Predictions',
        label: `${p.side === 'no' ? 'Not: ' : ''}${p.title}`,
        hint: p.chance === null ? undefined : `${Math.round(p.chance * 100)}%`,
        keywords: p.legs.map((l) => l.title).join(' '),
        run: () => a().openPrediction(p.id),
      })
    for (const l of leagues) {
      const m = l.matchup
      if (!m) continue
      out.push({
        id: `matchup:${l.id}`,
        group: 'Matchups',
        label: m.opponent
          ? `${m.mine.name} vs ${m.opponent.name}`
          : `${m.mine.name} (bye)`,
        hint: m.leagueName,
        keywords: l.name,
        run: () => a().openMatchup(l.id),
      })
      out.push({
        id: `fantasy-league:${l.id}`,
        group: 'Fantasy leagues',
        label: l.name,
        hint: l.provider === 'sleeper' ? 'Sleeper' : 'ESPN',
        run: () =>
          void a().navigate({
            to: '/fantasy/$leagueId',
            params: { leagueId: l.id },
          }),
      })
    }
    return out
  }, [games, items, predictions, leagues, rowItems, timeZone])
  usePaletteItems('timeline', paletteItems)
}
