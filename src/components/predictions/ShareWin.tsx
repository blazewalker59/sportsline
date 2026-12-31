/**
 * Share on a Prediction that made money, won or cashed out: its image first
 * (src/lib/kalshi/poster.ts), as a post or a story, with the amounts or
 * without, then the system's share sheet. The browser draws it, so what's previewed is the file that's shared
 * and nothing is uploaded.
 */

import { useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import type { Posters } from '@/lib/kalshi/poster'
import { Sheet } from '@/components/chat/Sheet'
import { NavGlyph } from '@/components/layout/NavIcon'
import { Segmented } from '@/components/signal/Segmented'
import { predictionDetailQuery } from '@/lib/kalshi/queries'
import { drawPoster, shareImage } from '@/lib/share/image'
import { useStoredValue } from '@/lib/useStoredValue'
import { cn } from '@/lib/utils'

const HIDDEN_KEY = 'share-amounts-hidden'

/** The Share key, for one with an image to share; else nothing. */
export function ShareWin({ predictionId }: { predictionId: string }) {
  const { data } = useQuery(predictionDetailQuery(predictionId))
  const [open, setOpen] = useState(false)
  const posters = data?.share
  if (!posters) return null
  return (
    <>
      <button
        type="button"
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
        className="key key-ink inline-flex min-h-11 items-center justify-center gap-1.5 rounded-control px-3 text-3xs font-bold uppercase"
      >
        <NavGlyph name="share" className="size-4" />
        Share
      </button>
      {open && <ShareSheet posters={posters} onClose={() => setOpen(false)} />}
    </>
  )
}

export function ShareSheet({
  posters,
  onClose,
}: {
  posters: Posters
  onClose: () => void
}) {
  const [shape, setShape] = useState<'post' | 'story'>('post')
  const [stored, setStored] = useStoredValue(HIDDEN_KEY)
  const shown = stored !== '1'
  const poster = shown
    ? posters[shape]
    : posters[shape === 'post' ? 'hiddenPost' : 'hiddenStory']
  // Only ever the image of what's chosen: never one with amounts after
  // they've been turned off.
  const [drawn, setDrawn] = useState<{
    of: typeof poster
    image: Blob
    url: string
  } | null>(null)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let url: string | null = null
    let left = false
    setFailed(false)
    drawPoster(poster).then(
      (image) => {
        if (left) return
        url = URL.createObjectURL(image)
        setDrawn({ of: poster, image, url })
      },
      () => !left && setFailed(true),
    )
    return () => {
      left = true
      if (url) URL.revokeObjectURL(url)
    }
  }, [poster])
  const ready = drawn?.of === poster ? drawn : null
  return (
    <Sheet title="Share" onClose={onClose}>
      <div className="well flex h-[min(52dvh,460px)] items-center justify-center rounded-card p-4">
        {ready ? (
          <img
            src={ready.url}
            alt={poster.marks
              .flatMap((m) => (m.kind === 'text' && m.text ? [m.text] : []))
              .join(', ')}
            className="max-h-full max-w-full rounded-control"
          />
        ) : (
          failed && <p className="text-sm text-muted">Couldn’t draw it.</p>
        )}
      </div>
      <Segmented
        label="Shape"
        value={shape}
        fill
        options={[
          ['post', 'Post'],
          ['story', 'Story'],
        ]}
        onChange={setShape}
      />
      <button
        type="button"
        role="switch"
        aria-checked={shown}
        onClick={() => setStored(shown ? '1' : null)}
        className="flex min-h-11 w-full items-center gap-3 px-1 text-left"
      >
        <span className="flex-1 font-semibold">Show amounts</span>
        <span
          aria-hidden="true"
          className={cn(
            'well relative h-7 w-12 shrink-0 rounded-full transition-colors',
            shown && 'bg-foreground',
          )}
        >
          <span
            className={cn(
              'key absolute top-0.5 left-0 size-6 rounded-full transition-transform',
              shown ? 'translate-x-[22px]' : 'translate-x-0.5',
            )}
          />
        </span>
      </button>
      <button
        type="button"
        disabled={!ready}
        onClick={() =>
          ready && void shareImage(ready.image, `sportsline-${shape}.png`)
        }
        className="key key-ink flex min-h-12 w-full items-center justify-center gap-2 rounded-control text-sm font-bold disabled:opacity-60"
      >
        <NavGlyph name="share" className="size-[18px]" />
        Share
      </button>
    </Sheet>
  )
}
