/**
 * The Timeline (CONTEXT.md): a chat feed of the Sports Day's plays for the
 * Viewer's Scope, live. This file wires its parts together: the Scope and
 * what it covers (useTimelineScope), the pinned top (TimelineTop), the feed
 * (TimelineFeed), the selected Game (GamePane) and the sheets it opens
 * (TimelineSheets).
 *
 * What it shows is picked at every width from the home board over the
 * feed (LiveBoard): the tab's hero, then its Games, Predictions or
 * Matchups. On phones and tablets a selected Game takes the feed's place,
 * filtered to it, and a Prediction or Matchup opens as a bottom sheet.
 * From `lg` (useWideTimeline) each opens in a pane beside the Scope's
 * feed, which stays exactly as it was: one at a time, kept in the address
 * (`game`, or `detail` for a Prediction or Matchup) so reload and Back
 * behave alike.
 */

import { useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate, useRouter } from '@tanstack/react-router'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { entryTime } from './FeedRows'
import { FeedFooter, TimelineFeed } from './TimelineFeed'
import { GamePane } from './GamePane'
import { DetailPane, DetailPaneMissing } from './DetailPane'
import { TimelineSheets } from './TimelineSheets'
import { TimelineTop } from './TimelineTop'
import { currentPageKey, pageKey, pageSearch, scopePages } from './scopePages'
import { useGamesFilter, useGoToScope } from './scopeNav'
import { ScopePrompt } from './ScopePrompt'
import { followsGame, inScope } from './timelineScope'
import { usePastDay } from './usePastDay'
import { useTimelineScope } from './useTimelineScope'
import { useWideTimeline } from './useWideTimeline'
import { useTimelineKeys } from './useTimelineKeys'
import {
  FeedBar,
  HeroLead,
  LiveBoard,
  LiveTicker,
  NarrowedBar,
  ScopeHero,
  heroHeadline,
  useBoardLayout,
} from './LiveBoard'
import { LeagueBar } from './LeagueBar'
import type { ScopePage } from './scopePages'
import type { Typing } from '@/lib/timeline/chat'
import type { GameSummary, TimelineItem } from '@/lib/model/timeline'
import type { GamesFilter, Scope } from '@/lib/model/scope'
import type { OutlookOpens } from '@/components/outlook/Outlook'
import type { LeagueMatchup } from '@/lib/fantasy/matchup'
import type { TimelineScopeState } from './useTimelineScope'
import type { PaneDetail } from '@/lib/timeline/gameLink'
import type { RowItem } from '@/lib/model/leagues'
import { BigNights } from '@/components/fantasy/BigNights'
import { isCollege } from '@/lib/model/types'
import { detailParam, parseDetail } from '@/lib/timeline/gameLink'
import { PredictionDetail } from '@/components/predictions/PredictionSheet'
import { FirstRunFollows } from '@/components/follows/FirstRunFollows'
import { neighborScope, scopeStops, scopeTab } from '@/lib/model/scope'
import { rowItemName } from '@/components/brand/RowItemMark'
import { useSwipe } from '@/components/layout/useSwipe'
import { withoutCourt } from '@/components/fantasy/gameState'
import { MatchupDetail } from '@/components/fantasy/FantasyParts'
import { LastNightCard } from '@/components/lastNight/LastNightCard'
import {
  GuardCards,
  QuickLineupSheet,
  hasQuickLineup,
} from '@/components/fantasy/QuickLineup'
import { StakesProvider } from '@/components/chat/StakeTags'
import { boardOrder, isLiveGame } from '@/lib/timeline/stakes'
import { ReactionsProvider } from '@/components/chat/Reactions'
import { takePlayOpened } from '@/lib/timeline/playSheet'
import { useLiveGame } from '@/lib/games/useLiveGame'
import { catchUp } from '@/lib/timeline/catchup'
import { AppHeader } from '@/components/layout/AppHeader'
import { buildChat, typingFor } from '@/lib/timeline/chat'
import { useLiveTimeline } from '@/lib/timeline/useLiveTimeline'
import { useToday } from '@/lib/timeline/useToday'
import { useReadMarkerWriter, useViewer } from '@/lib/viewer/useViewer'
import { viewerQuery } from '@/lib/viewer/queries'
import { useFocusReturn } from '@/components/keys/Keyboard'
import { Mark } from '@/components/signal/Logo'
import { OutlookBoard } from '@/components/outlook/Outlook'
import { useGamesMine, useGamesView } from '@/components/outlook/view'
import { useOutlook } from '@/lib/outlook/queries'
import { cn } from '@/lib/utils'

/** The key at the end of the hero's label row. */
const HERO_KEY =
  'key -my-1.5 inline-flex h-8 items-center rounded-control px-3 text-3xs font-bold uppercase'

export function TimelineScreen({
  day,
  gameId,
  scope,
  playId,
  predictionId,
  matchupId,
  detail,
  lineup,
}: {
  day?: string
  gameId?: string
  scope?: Scope
  playId?: string
  predictionId?: string
  matchupId?: string
  /** A Prediction or Matchup open beside the wide Timeline (parseDetail). */
  detail?: string
  /** An Alert's: open Quick lineup for the Matchup it's narrowed to. */
  lineup?: boolean
}) {
  const viewerState = useViewer()
  // Rolls over at the Sports Day boundary: today's Timeline moves on with it.
  const today = useToday()
  const sportsDay = day && day < today ? day : today
  // Wait for the session so a signed-in Viewer never flashes the default Timeline.
  if (viewerState.isPending) {
    return (
      <div className="mx-auto max-w-xl px-4">
        <AppHeader />
      </div>
    )
  }
  return (
    <ReactionsProvider sportsDay={sportsDay}>
      <Timeline
        // Not keyed by day: moving between days keeps this Timeline (and its
        // cache) so the switch is a transition, not a rebuild.
        key={viewerState.data?.viewer?.id ?? 'guest'}
        sportsDay={sportsDay}
        today={today}
        gameId={gameId ?? null}
        scope={scope}
        playId={playId ?? null}
        predictionId={predictionId ?? null}
        matchupId={matchupId ?? null}
        detail={detail}
        lineup={lineup}
      />
    </ReactionsProvider>
  )
}

function Timeline({
  sportsDay,
  today,
  gameId,
  scope: requestedScope,
  playId,
  predictionId,
  matchupId,
  detail,
  lineup,
}: {
  sportsDay: string
  today: string
  gameId: string | null
  scope?: Scope
  playId: string | null
  /** One Prediction selected: the Timeline narrows to its Games and Players. */
  predictionId: string | null
  /** One Fantasy Matchup selected: the Timeline narrows to its Starters. */
  matchupId: string | null
  detail?: string
  lineup?: boolean
}) {
  const isToday = sportsDay === today
  const { data } = useViewer()
  const viewer = data?.viewer ?? null
  const followed = data?.follows
  const s = useTimelineScope({ requestedScope, predictionId, matchupId })
  const { scope, source: feed } = s
  const [predictionOpen, setPredictionOpen] = useState<string | null>(null)
  // A league's sheet: the Viewer's Matchup, or another in the league.
  const [matchupOpen, setMatchupOpen] = useState<{
    id: string
    other?: LeagueMatchup
  } | null>(null)
  // Whose Quick lineup is open: from its card, or from an Alert's address.
  const [quickFor, setQuickFor] = useState<string | null>(null)
  const quickLeague = s.fantasyLeagues.find(
    (l) =>
      l.id === (quickFor ?? (lineup ? matchupId : null)) && hasQuickLineup(l),
  )
  const [portfolioOpen, setPortfolioOpen] = useState(false)
  const navigate = useNavigate()
  // The divider marks where the Viewer stopped last time, so it is fixed at
  // load while the stored marker keeps moving.
  const [readAt, setReadAt] = useState(() => data?.readAt ?? null)
  // A new Sports Day while the app is open: the divider moves up to where
  // the Viewer had read by then, so the new day doesn't offer last night's
  // plays as missed.
  const queryClient = useQueryClient()
  const openedOn = useRef(today)
  useEffect(() => {
    if (today === openedOn.current) return
    openedOn.current = today
    let cancelled = false
    queryClient
      .fetchQuery({ ...viewerQuery(), staleTime: 0 })
      .then((state) => {
        if (!cancelled) setReadAt(state.readAt)
      })
      .catch(() => undefined)
    return () => {
      cancelled = true
    }
  }, [today, queryClient])
  // Highlights = Scoring and Notable Plays only. It starts on when the
  // Viewer sees every League (the default Follows), off for their own Follows.
  const [highlights, setHighlights] = useState(() => !followed?.length)
  const timeline = useLiveTimeline(feed, sportsDay, today)
  // What the Lineups light: with the connection down, nobody's on the court.
  const lineupsGames =
    timeline.connection === 'live'
      ? timeline.games
      : withoutCourt(timeline.games)
  // ── Data from the server: a Scope with nothing behind it yet (the
  // Timeline offers to set it up), and the Viewer's Stakes, which it tags
  // each play and Game with (docs/adr/0013).
  const setup = timeline.setup
  const hasStakes = timeline.hasStakes
  // Need (CONTEXT.md): what those stakes still need, in the feed's place on
  // Games. It's about now, so only today has it, and only a Viewer with
  // something at stake is offered it.
  const [chosenView, setView] = useGamesView()
  const hasOutlook = isToday && timeline.hasOutlook
  const onGames = scopeTab(scope) === 'all'
  const view = hasOutlook && onGames ? chosenView : null
  // "Mine": only the plays that move one of those stakes. Games' alone:
  // everything on Predictions and Fantasy is the Viewer's already, so what
  // was chosen on Games neither shows nor filters there.
  const [chosenMine, setMine] = useGamesMine()
  const mine = hasStakes && onGames ? chosenMine : null
  // While a day loads, keep the previous one on screen, dimmed.
  const dimmed = timeline.loading && timeline.previousItems.length > 0
  // Beside the wide feed a Game opens in its own pane; on phones it takes
  // the feed's place, and the Scope's feed isn't rendered at all.
  const wide = useWideTimeline()
  const showScope = !gameId || wide
  // A Prediction or Matchup open in the pane (a Game takes precedence,
  // though opening either clears the other).
  const paneDetail = gameId ? null : parseDetail(detail)
  const showDetail = useCallback(
    (next: PaneDetail | null) =>
      void navigate({
        to: '/',
        search: (prev) => ({
          ...prev,
          detail: next ? detailParam(next) : undefined,
          game: undefined,
        }),
        viewTransition: true,
        resetScroll: false,
      }),
    [navigate],
  )
  // Beside the wide feed they open in the pane; on phones, as sheets.
  const openPrediction = (id: string) =>
    wide ? showDetail({ kind: 'prediction', id }) : setPredictionOpen(id)
  const openMatchup = (id: string, other?: LeagueMatchup) =>
    wide
      ? showDetail({
          kind: 'matchup',
          leagueId: id,
          teamId: other?.left.teamId,
        })
      : setMatchupOpen({ id, other })
  // Beside the wide feed a Prediction or Matchup tile narrows the Timeline
  // and opens it in the pane at once, so the pane shows what the feed is
  // narrowed to.
  const selectWide = (kind: 'prediction' | 'matchup', id: string | null) =>
    void navigate({
      to: '/',
      search: (prev) => ({
        ...prev,
        scope: kind === 'prediction' ? 'predictions' : 'fantasy',
        prediction: kind === 'prediction' ? (id ?? undefined) : undefined,
        matchup: kind === 'matchup' ? (id ?? undefined) : undefined,
        detail:
          id === null
            ? undefined
            : detailParam(
                kind === 'prediction' ? { kind, id } : { kind, leagueId: id },
              ),
        game: undefined,
        play: undefined,
      }),
      viewTransition: true,
      resetScroll: false,
    })
  // One left in the address on a phone (a link, or a window narrowed):
  // it shows as its sheet there.
  const sheetDetail = wide ? null : paneDetail
  // The league whose Matchup's sheet is open, whichever way it opened.
  const sheetLeague =
    matchupOpen?.id ??
    (sheetDetail?.kind === 'matchup' ? sheetDetail.leagueId : null)
  // Need stands in the feed's place (beside a wide pane too).
  const showNeed = view === 'need' && !setup && showScope
  const outlookBasis = Math.max(
    s.predictionList.dataUpdatedAt,
    s.fantasyUpdatedAt,
  )
  const outlook = useOutlook(onGames ? (scope as GamesFilter) : 'all', {
    enabled: showNeed,
    basis: outlookBasis,
  })
  // The open Game's own, whatever the League filter: only while it's on.
  const gameStaked = timeline.games.some(
    (g) => g.id === gameId && isLiveGame(g),
  )
  const gameOutlook = useOutlook('all', {
    enabled: hasOutlook && gameStaked,
    basis: outlookBasis,
  })
  // Until it's read, the board's: opened from there, it's there at once.
  const openedOutlook =
    (hasOutlook &&
      gameId &&
      (gameOutlook.data ?? outlook.data)?.games.find(
        (g) => g.gameId === gameId,
      )) ||
    null
  // Only today's Timeline moves the Read Marker; browsing history must not,
  // nor a phone reading one Game, nor Need, which shows no plays.
  useReadMarkerWriter(
    timeline.items,
    viewer !== null && isToday && showScope && !showNeed,
  )
  const backfill = usePastDay(sportsDay, isToday, timeline.reload)
  // Today's Timeline socket already carries the Game's events.
  const game = useLiveGame(gameId, { shared: isToday })
  // Whose box score is open: it stays shut for any other Game, so moving
  // to another Game closes it, and one opened for a Game still on its way
  // (picked from a list) shows once it's there.
  const [boxFor, setBoxFor] = useState<string | null>(null)
  const boxOpen = boxFor !== null && boxFor === gameId
  // Moving to another Game puts it away, so coming back doesn't reopen it.
  useEffect(
    () => setBoxFor((open) => (open === gameId ? open : null)),
    [gameId],
  )
  const [dayOpen, setDayOpen] = useState(false)
  useEffect(() => setDayOpen(false), [sportsDay])
  // The spacer under the fixed top section follows its full height.
  const topRef = useRef<HTMLDivElement>(null)
  // Swiping across the Timeline steps through the nav's three tabs, in
  // its order (not while one Game is open: that's a drill-in, not a view).
  const rootRef = useRef<HTMLDivElement>(null)
  const gamesFilter = useGamesFilter(scope, s.rowItems)
  const goToScope = useGoToScope()
  useSwipe(rootRef, (direction) => {
    if (gameId) return
    const next = neighborScope(
      scopeStops(gamesFilter),
      scope,
      direction === 'left' ? 1 : -1,
    )
    if (next) goToScope(next)
  })
  const [topHeight, setTopHeight] = useState(0)
  useEffect(() => {
    const el = topRef.current
    if (!el) return
    const observer = new ResizeObserver(() => setTopHeight(el.offsetHeight))
    observer.observe(el)
    setTopHeight(el.offsetHeight)
    return () => observer.disconnect()
  }, [])
  const router = useRouter()
  const closePlay = useCallback(() => {
    // Opened from a bubble: go Back, exactly like the Back gesture.
    if (takePlayOpened()) router.history.back()
    else
      void navigate({
        to: '/',
        search: (prev) => ({ ...prev, play: undefined }),
        replace: true,
      })
  }, [navigate, router])
  useEffect(() => {
    if (!playId) takePlayOpened()
  }, [playId])
  // Narrowed to one thing, the bar isn't there to say Mine: every play.
  const narrowed = Boolean(gameId || s.selectedPrediction || s.selectedMatchup)
  // Two feeds: the Scope's, and the selected Game's. On phones selecting a
  // Game only swaps one for the other (newest first, same bubbles); from
  // `lg` they sit side by side (useWideTimeline).
  const scopeItems = useMemo(() => {
    const source = dimmed ? timeline.previousItems : timeline.items
    const shown = highlights ? onlyHighlights(source) : source
    return mine && !narrowed
      ? shown.filter((i) => i.stakes?.affectsMe === true)
      : shown
  }, [
    timeline.items,
    timeline.previousItems,
    dimmed,
    highlights,
    mine,
    narrowed,
  ])
  // Until the Game's full history loads, filter what is here.
  const gameItems = useMemo(() => {
    if (!gameId) return []
    const source = game.data
      ? [...game.data.items].reverse()
      : timeline.items.filter((i) => i.gameId === gameId)
    return highlights ? onlyHighlights(source) : source
  }, [gameId, game.data, timeline.items, highlights])
  const selectedGame =
    (gameId &&
      (game.data?.game ?? timeline.games.find((g) => g.id === gameId))) ||
    null

  // A phone with a Game open doesn't render the Scope's feed: nothing to
  // build for it (the Read Marker's divider only reads it when it shows).
  const scopeEntries = useMemo(
    () => (showScope ? buildChat(scopeItems, { fold: true }) : []),
    [scopeItems, showScope],
  )
  const gameEntries = useMemo(
    () => buildChat(gameItems, { fold: true }),
    [gameItems],
  )
  // Several live Games collapse into one typing bubble; this sheet lists them.
  const [liveOpen, setLiveOpen] = useState(false)
  const scopeTyping = useMemo(
    () =>
      isToday
        ? typingRows(
            timeline.games.filter((g) => followsGame(g, timeline.follows)),
          )
        : [],
    [timeline.games, timeline.follows, isToday],
  )
  const gameTyping = useMemo(
    () =>
      isToday ? typingRows(timeline.games.filter((g) => g.id === gameId)) : [],
    [timeline.games, gameId, isToday],
  )
  // The Read Marker and Catch-up belong to the Scope's feed: wherever it
  // shows (not on a phone with a Game open).
  const showMarker = isToday && readAt !== null && showScope
  const newCount =
    showMarker && readAt
      ? scopeItems.filter((i) => i.occurredAt > readAt).length
      : 0
  const dividerAt =
    showMarker && readAt
      ? scopeEntries.findIndex((e) => entryTime(e) <= readAt)
      : -1
  const recap = useMemo(
    () => (showMarker && readAt ? catchUp(scopeItems, readAt) : null),
    [showMarker, readAt, scopeItems],
  )
  const [recapOpen, setRecapOpen] = useState(false)

  // The phone's Scope bar: the same Games the cards would show, the open
  // Predictions or the Matchups, the selection in the address deciding
  // which page is current.
  const pagerGames = useMemo(
    () =>
      (dimmed && timeline.previousGames.length
        ? timeline.previousGames
        : timeline.games
      ).filter((g) =>
        inScope(
          g,
          scope,
          s.viewerFollows,
          timeline.items,
          s.leagues,
          s.predictionGames,
          s.optIns,
        ),
      ),
    [
      dimmed,
      timeline.previousGames,
      timeline.games,
      timeline.items,
      scope,
      s.viewerFollows,
      s.leagues,
      s.predictionGames,
      s.optIns,
    ],
  )
  const pages = scopePages({
    scope,
    gameId,
    selectedGame,
    games: pagerGames,
    predictions: s.openPredictions,
    leagues: s.fantasyLeagues,
  })
  const currentPage = currentPageKey({
    gameId,
    predictionId: s.selectedPrediction?.id ?? null,
    matchupId: s.selectedMatchup?.id ?? null,
  })
  const display = s.kalshi.data?.changeDisplay
  // Picking a card from the whole Scope is one step in history (Back
  // returns to the whole Scope); picking another from there replaces it,
  // so Back doesn't retrace every card tapped, and going back to the
  // whole Scope from the bar is Back. `pagedTo` is where the bar last took
  // the address: anywhere else since (a link, a sheet), and it starts over.
  const pagedTo = useRef<string | null>(null)
  const pickPage = (
    page: ScopePage,
    {
      transition = true,
    }: {
      /**
       * Glide the feed to its new self (a View Transition). Not under a
       * sheet opening with it: the transition freezes the screen as a
       * picture, stalling the sheet's slide halfway, then jumps.
       */
      transition?: boolean
    } = {},
  ) => {
    const here = router.state.location.href
    if (page.kind === 'all' && pagedTo.current === here) {
      pagedTo.current = null
      router.history.back()
      return
    }
    const into = currentPage === 'all' && page.kind !== 'all'
    void navigate({
      to: '/',
      search: (prev) => ({
        ...prev,
        ...pageSearch(page, gameId),
        detail: undefined,
        play: undefined,
      }),
      replace: !into,
      viewTransition: transition,
      resetScroll: false,
    }).then(() => {
      pagedTo.current = page.kind === 'all' ? null : router.state.location.href
    })
  }
  // One picked from a list (the portfolio): what you're after is its
  // detail, so it opens in full at once, and the Timeline narrows to it
  // out of sight beneath (no transition of its own: the sheet's slide up
  // is the one movement).
  const jumpAndOpen = (page: ScopePage) => {
    openPage(page)
    if (pageKey(page) !== currentPage) pickPage(page, { transition: false })
  }
  // What the Timeline shows is picked from the home board (LiveBoard)
  // over the feed, narrowed or not, at every width: the one place.
  const home = !setup
  const [boardLayout, setBoardLayout] = useBoardLayout()
  const staked = useCallback((g: GameSummary) => g.stakes ?? [], [])
  const boardGames = useMemo(
    () => boardOrder(pagerGames, (g) => staked(g).length > 0),
    [pagerGames, staked],
  )
  // What the board offers: the tab's Games, Predictions or Matchups, the
  // same whether or not one is picked (a Game opened from the feed under
  // Predictions doesn't turn the board into Games).
  const boardPages = scopePages({
    scope,
    gameId: null,
    selectedGame: null,
    games: boardGames,
    predictions: s.openPredictions,
    leagues: s.fantasyLeagues,
  }).filter((p) => p.kind !== 'all')
  const narrowedTo = pages.find(
    (p) => p.kind !== 'all' && pageKey(p) === currentPage,
  )
  // The tab's hero: its headline in its own color (Games' with its
  // filters in it), the same shape on every tab.
  const heroTab = scopeTab(scope)
  const heroScope = scope === 'following' ? scope : heroTab
  const league =
    heroScope === 'all' && scope !== 'all' ? (scope as RowItem) : null
  const headline = heroHeadline({
    tab: heroScope,
    games: boardGames,
    predictions: s.openPredictions,
    leagues: s.fantasyLeagues,
    display,
    allKicker: league ? rowItemName(league) : 'All Leagues',
  })
  // A tile tapped narrows to it; tapped again, it opens in full (a
  // sheet). Beside the wide feed it narrows and opens in the pane at once,
  // and tapped again closes both.
  const pickTile = (page: ScopePage) => {
    const here = pageKey(page) === currentPage
    if (!wide) return here ? openPage(page) : pickPage(page)
    if (here || page.kind === 'all') return pickPage({ kind: 'all' })
    if (page.kind === 'game') return pickPage(page)
    selectWide(page.kind, page.id)
  }
  const outlookOpens: OutlookOpens = {
    game: (id) => {
      const g = timeline.games.find((x) => x.id === id)
      if (g && pageKey({ kind: 'game', id, game: g }) !== currentPage)
        pickPage({ kind: 'game', id, game: g })
    },
    prediction: openPrediction,
    matchup: openMatchup,
  }
  const pickGame = (g: GameSummary) =>
    pickTile({ kind: 'game', id: g.id, game: g })
  // Once the board scrolls up under the top, its scores pin there.
  const [boardAway, setBoardAway] = useState(false)
  const [board, setBoard] = useState<HTMLElement | null>(null)
  useEffect(() => {
    if (!board || !home) {
      setBoardAway(false)
      return
    }
    const observer = new IntersectionObserver(
      ([entry]) =>
        setBoardAway(
          !entry.isIntersecting && entry.boundingClientRect.top < topHeight,
        ),
      { rootMargin: `-${topHeight}px 0px 0px 0px` },
    )
    observer.observe(board)
    return () => observer.disconnect()
  }, [board, home, topHeight])
  const openPage = (page: ScopePage) => {
    if (page.kind === 'all') {
      if (pages.some((p) => p.kind === 'prediction')) setPortfolioOpen(true)
    } else if (page.kind === 'game') setBoxFor(page.id)
    else if (page.kind === 'prediction') openPrediction(page.id)
    else openMatchup(page.id)
  }
  // The home board, over the Scope's feed or (on a phone) a narrowed
  // Game's thread.
  const homeTop = home && (
    <div className="flex flex-col">
      {heroTab === 'all' && isToday && !gameId && viewer && (
        <LastNightCard today={today} />
      )}
      {heroTab === 'all' ? (
        <ScopeHero
          tab={heroScope}
          headline={headline}
          action={
            league ? (
              <Link
                to="/standings/$league"
                params={{ league }}
                className={HERO_KEY}
              >
                Standings
              </Link>
            ) : scope === 'following' ? (
              <Link
                to="/follows"
                aria-label="Edit who you follow"
                className={HERO_KEY}
              >
                Edit
              </Link>
            ) : undefined
          }
        >
          <LeagueBar scope={scope} items={s.rowItems} />
        </ScopeHero>
      ) : (
        <ScopeHero tab={heroTab} headline={headline} />
      )}
      <LiveBoard
        pages={boardPages}
        current={currentPage}
        stakesOf={staked}
        layout={boardLayout}
        onLayout={setBoardLayout}
        onPick={pickTile}
        opensOnPick={wide}
        onPortfolio={() => setPortfolioOpen(true)}
        display={display}
        boardRef={setBoard}
        games={timeline.games}
      />
      {scope === 'fantasy' && (
        <GuardCards
          leagues={s.fantasyLeagues}
          onQuick={setQuickFor}
          onMatchup={(id) => openMatchup(id)}
        />
      )}
      {scope === 'fantasy' && <BigNights />}
      {narrowedTo && narrowedTo.kind !== 'all' ? (
        <NarrowedBar
          page={narrowedTo}
          // Beside the wide feed it's already open, in the pane.
          onOpen={wide ? undefined : () => openPage(narrowedTo)}
          onClear={() => pickPage({ kind: 'all' })}
        />
      ) : (
        <FeedBar view={view} onView={setView} mine={mine} onMine={setMine} />
      )}
    </div>
  )

  // Escape closes the pane beside the wide feed (a Game, a Prediction or a
  // Matchup), unless a sheet is open (Escape is the sheet's then).
  const paneOpen = Boolean(gameId || paneDetail)
  useEffect(() => {
    if (!paneOpen || !wide) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return
      if (document.querySelector('[role="dialog"]')) return
      showDetail(null)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [paneOpen, wide, showDetail])

  // A pane closing hands the keyboard back to the tile or play that opened it.
  useFocusReturn(paneOpen && wide)
  useTimelineKeys({
    scope,
    gamesFilter,
    goToScope,
    boardPages,
    currentPage,
    narrowed: Boolean(narrowedTo),
    // Narrowing from the keyboard never toggles it off, as a second tap does.
    narrow: (page) =>
      wide && page.kind !== 'game'
        ? selectWide(page.kind, page.id)
        : pickPage(page),
    clear: () => pickPage({ kind: 'all' }),
    paneOpen: paneOpen && wide,
    closePane: () => showDetail(null),
    gameId,
    games: timeline.games,
    items: timeline.items,
    predictions: s.openPredictions,
    leagues: s.fantasyLeagues,
    rowItems: s.rowItems,
    openPrediction: (id) =>
      wide ? selectWide('prediction', id) : openPrediction(id),
    openMatchup: (id) => (wide ? selectWide('matchup', id) : openMatchup(id)),
  })

  // A college League with nothing opted in: it fills from the teams followed.
  const noCollegeTeams =
    league !== null &&
    isCollege(league) &&
    !s.optIns.some((o) => o.league === league)
  const feedFooter = (
    <FeedFooter
      error={Boolean(timeline.error)}
      onRetry={() => void timeline.reload()}
      empty={scopeItems.length === 0 && scopeTyping.length === 0}
      loading={backfill === 'loading' || timeline.loading}
      emptyText={
        noCollegeTeams
          ? 'No college teams followed.'
          : isToday
            ? 'No plays yet today.'
            : 'No plays on this day.'
      }
      followTeams={noCollegeTeams}
      hasMore={timeline.hasMore}
      loadingMore={timeline.loadingMore}
      onMore={() => void timeline.loadMore()}
    />
  )

  return (
    // Only the feed (TimelineFeed) and the reaction bar refuse selection;
    // scores and names up here copy like any page's. From `lg`, two
    // columns whether or not a Game is open, so opening one never moves
    // the feed: it already sits where it stays.
    <div
      ref={rootRef}
      // At least the screen's height (less the shell's room for the tab
      // bar, so it doesn't scroll), so a swipe between Scopes lands
      // anywhere on it, not only on plays: with few or none, the space
      // under "No plays yet" is still the Timeline's.
      className="mx-auto min-h-[calc(100dvh-6rem)] max-w-xl px-4 md:min-h-dvh lg:grid lg:max-w-5xl lg:grid-cols-2 lg:items-start lg:gap-6"
    >
      <TimelineTop
        topRef={topRef}
        sportsDay={sportsDay}
        today={today}
        dayOpen={dayOpen}
        onDayToggle={() => setDayOpen((v) => !v)}
        onDayClose={() => setDayOpen(false)}
        highlights={highlights}
        onHighlights={setHighlights}
        connection={timeline.connection}
        ticker={
          home && boardAway ? (
            <LiveTicker
              lead={<HeroLead tab={heroScope} headline={headline} />}
              games={boardGames}
              current={currentPage}
              onPick={pickGame}
            />
          ) : undefined
        }
      />

      {/* Tags each play with what it did for the Viewer's stakes. */}
      <StakesProvider>
        {showScope && (
          // The Scope's feed, unfiltered. With a Game open it shows only
          // beside it, from `lg` (CSS, so the server render is right too).
          <div
            data-scope-feed=""
            className={cn('pb-16', gameId && 'hidden lg:block')}
          >
            <div
              aria-hidden="true"
              className="mb-3"
              style={{ height: topHeight }}
            />
            {/* A Viewer with no Follows: pick Leagues, then Teams, once. */}
            {viewer && !gameId && <FirstRunFollows />}
            {setup ? (
              // The picker above already asks a new Viewer to follow.
              (setup !== 'following' || data?.firstRunDone !== false) && (
                <ScopePrompt setup={setup} />
              )
            ) : (
              <>
                {homeTop}
                {showNeed ? (
                  <OutlookBoard
                    outlook={outlook.data}
                    games={timeline.games}
                    opens={outlookOpens}
                    connected={timeline.connection !== 'offline'}
                    error={outlook.error}
                    onRetry={() => outlook.refetch()}
                  />
                ) : (
                  <>
                    <TimelineFeed
                      entries={scopeEntries}
                      typing={scopeTyping}
                      gameId={null}
                      dimmed={dimmed}
                      loading={timeline.loading}
                      recap={recap}
                      readAt={readAt}
                      dividerAt={dividerAt}
                      newCount={newCount}
                      onRecap={() => setRecapOpen(true)}
                      onLive={() => setLiveOpen(true)}
                      sharpPicks={scope === 'predictions'}
                    />
                    {feedFooter}
                  </>
                )}
              </>
            )}
          </div>
        )}

        {gameId ? (
          <GamePane
            // A new Game is a new pane: its box score folds, its scroll
            // starts at the top.
            key={gameId}
            gameId={gameId}
            lead={homeTop}
            game={selectedGame}
            box={game.data?.box ?? null}
            preview={game.data?.preview ?? null}
            kalshi={game.data?.kalshi ?? null}
            outlook={openedOutlook}
            outlookOpens={outlookOpens}
            // Opened from Need, it starts there.
            startOn={chosenView}
            entries={gameEntries}
            typing={gameTyping}
            wide={wide}
            topHeight={topHeight}
            dimmed={dimmed}
            loading={game.isPending}
            detailError={game.isError ? game.error : null}
            onDetailRetry={() => game.refetch()}
            feedError={Boolean(timeline.error)}
            onFeedRetry={() => void timeline.reload()}
          />
        ) : paneDetail && wide ? (
          <TimelineDetailPane
            // A new subject is a new pane: its scroll starts at the top.
            key={detail}
            detail={paneDetail}
            scope={s}
            games={lineupsGames}
            // The league's other Matchups, listed in it: one opens in its place.
            onOtherMatchup={(leagueId, other) =>
              showDetail({
                kind: 'matchup',
                leagueId,
                teamId: other?.left.teamId,
              })
            }
          />
        ) : (
          wide && <PanePlaceholder />
        )}
      </StakesProvider>

      <TimelineSheets
        playId={playId}
        onPlayClose={closePlay}
        {...(matchupOpen
          ? {
              matchup: findLeague(s, matchupOpen.id),
              otherMatchup: matchupOpen.other,
              onMatchupClose: () => setMatchupOpen(null),
            }
          : sheetDetail?.kind === 'matchup'
            ? {
                matchup: findLeague(s, sheetDetail.leagueId),
                otherMatchup: findOther(s, sheetDetail),
                onMatchupClose: () => showDetail(null),
              }
            : { matchup: null, onMatchupClose: noop })}
        // No cards on a phone (nor their League Matchups): the sheet lists
        // the league's Matchups itself.
        onMatchupOther={
          !wide && sheetLeague
            ? (other) => {
                // One left in the address gives way to the one picked here.
                if (!matchupOpen) showDetail(null)
                setMatchupOpen({ id: sheetLeague, other })
              }
            : undefined
        }
        games={lineupsGames}
        portfolio={portfolioOpen ? s.openPredictions : null}
        display={display}
        onPortfolioClose={() => setPortfolioOpen(false)}
        onPortfolioOpen={(id) => {
          setPortfolioOpen(false)
          const page = pages.find((p) => pageKey(p) === `prediction:${id}`)
          if (page) jumpAndOpen(page)
          else openPrediction(id)
        }}
        {...(predictionOpen
          ? {
              prediction: findPrediction(s, predictionOpen),
              onPredictionClose: () => setPredictionOpen(null),
            }
          : sheetDetail?.kind === 'prediction'
            ? {
                prediction: findPrediction(s, sheetDetail.id),
                onPredictionClose: () => showDetail(null),
                // Its links replace `detail` themselves.
                onPredictionNavigate: noop,
              }
            : { prediction: null, onPredictionClose: noop })}
        recap={recapOpen ? recap : null}
        onRecapClose={() => setRecapOpen(false)}
        live={liveOpen && scopeTyping.length > 1 ? scopeTyping : null}
        onLiveClose={() => setLiveOpen(false)}
        boxGame={boxOpen && !wide ? selectedGame : null}
        box={game.data?.box ?? null}
        onBoxClose={() => setBoxFor(null)}
      />
      {quickLeague && (
        <QuickLineupSheet
          league={quickLeague}
          onClose={() => {
            setQuickFor(null)
            if (lineup)
              void navigate({
                to: '/',
                search: (prev) => ({ ...prev, lineup: undefined }),
                replace: true,
                resetScroll: false,
              })
          }}
        />
      )}
    </div>
  )
}

/** Scoring and Notable Plays, and every Game Milestone (Highlights). */
function onlyHighlights(
  items: ReadonlyArray<TimelineItem>,
): ReadonlyArray<TimelineItem> {
  return items.filter((i) => i.kind !== 'play' || i.significance !== 'routine')
}

function typingRows(
  games: ReadonlyArray<GameSummary>,
): Array<{ typing: Typing; game: GameSummary }> {
  return games.flatMap((g) => {
    const t = typingFor(g)
    return t ? [{ typing: t, game: g }] : []
  })
}

function noop() {}

function findPrediction(s: TimelineScopeState, id: string) {
  return s.predictionList.data?.find((p) => p.id === id) ?? null
}

function findLeague(s: TimelineScopeState, id: string) {
  return s.fantasyLeagues.find((l) => l.id === id) ?? null
}

/** Another Matchup in the league, by its first team (or the Viewer's: none). */
function findOther(
  s: TimelineScopeState,
  d: Extract<PaneDetail, { kind: 'matchup' }>,
): LeagueMatchup | undefined {
  if (d.teamId === undefined) return undefined
  return findLeague(s, d.leagueId)?.matchup?.others?.find(
    (o) => o.left.teamId === d.teamId,
  )
}

/**
 * A Prediction or Matchup beside the wide feed: its sheet's content in
 * the pane. Its Game links swap the pane to that Game (they set `game`
 * and drop `detail`); a Play or Player still opens as its sheet.
 */
function TimelineDetailPane({
  detail,
  scope: s,
  games,
  onOtherMatchup,
}: {
  detail: PaneDetail
  scope: TimelineScopeState
  games: Array<GameSummary>
  onOtherMatchup: (leagueId: string, other: LeagueMatchup | undefined) => void
}) {
  if (detail.kind === 'prediction') {
    const prediction = findPrediction(s, detail.id)
    if (!prediction)
      return (
        <DetailPaneMissing kind="prediction" loading={s.predictionsLoading} />
      )
    return (
      <PredictionDetail
        prediction={prediction}
        onNavigate={noop}
        frame={(parts) => <DetailPane kind="prediction" {...parts} />}
      />
    )
  }
  const league = findLeague(s, detail.leagueId)
  const other = findOther(s, detail)
  if (!league || (detail.teamId !== undefined && !other))
    return <DetailPaneMissing kind="matchup" loading={s.fantasyLoading} />
  return (
    <MatchupDetail
      league={league}
      other={other}
      games={games}
      onOther={(next) => onOtherMatchup(league.id, next)}
      frame={(parts) => <DetailPane kind="matchup" {...parts} />}
    />
  )
}

/**
 * Beside the wide feed with nothing open: it keeps the feed in the column
 * it stays in when a Game, a Prediction or a Matchup opens there.
 */
function PanePlaceholder() {
  return (
    <div
      aria-hidden="true"
      data-pane-placeholder=""
      className="sticky top-0 hidden h-dvh items-center justify-center border-l border-border lg:flex"
    >
      <Mark className="h-12 opacity-15 grayscale" />
    </div>
  )
}
