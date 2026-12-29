/**
 * An image to share, drawn in the browser from its marks
 * (src/lib/kalshi/poster.ts): nothing is uploaded, and no address holds it.
 */

import type { Poster } from '@/lib/kalshi/poster'

const FACES = {
  sans: 'Inter, system-ui, sans-serif',
  mono: "'Space Mono', ui-monospace, monospace",
  dots: 'Doto, ui-monospace, monospace',
} as const

/** The height of Inter's capitals, in ems. */
const CAPITALS = 0.727

type Mark = Poster['marks'][number]
type Text = Extract<Mark, { kind: 'text' }>

const font = (m: Text, size = m.size) =>
  `${m.weight} ${size}px ${FACES[m.face]}`

/** The faces its words need, names with accents included. */
async function ready(p: Poster) {
  await Promise.all(
    p.marks.map((m) =>
      m.kind === 'text'
        ? document.fonts.load(font(m), m.text).catch(() => undefined)
        : undefined,
    ),
  )
}

function write(c: CanvasRenderingContext2D, m: Text) {
  if (!m.text) return
  // Letter by letter where the browser can't space them itself (Safari
  // before 26 has no letterSpacing), so it's the same image everywhere.
  const letters = [...m.text]
  const spaced = m.tracking !== 0
  const widths = (size: number) => {
    c.font = font(m, size)
    if (!spaced) return [c.measureText(m.text).width]
    return letters.map(
      (l, i) =>
        // With its kerning against the next.
        (i + 1 < letters.length
          ? c.measureText(l + letters[i + 1]).width -
            c.measureText(letters[i + 1]).width
          : c.measureText(l).width) +
        (i + 1 < letters.length ? m.tracking * size : 0),
    )
  }
  const sum = (all: Array<number>) => all.reduce((a, b) => a + b, 0)
  let size = m.size
  let each = widths(size)
  if (sum(each) > m.maxWidth) {
    size = Math.floor((size * m.maxWidth) / sum(each))
    each = widths(size)
  }
  c.fillStyle = m.color
  c.textBaseline = 'alphabetic'
  c.textAlign = 'left'
  let x = m.align === 'right' ? m.x - sum(each) : m.x
  const y = m.middle ? m.y + (CAPITALS * size) / 2 : m.y
  if (!spaced) return c.fillText(m.text, x, y)
  letters.forEach((l, i) => {
    c.fillText(l, x, y)
    x += each[i]
  })
}

/** The image as a PNG, at its full size. */
export async function drawPoster(p: Poster): Promise<Blob> {
  await ready(p)
  const canvas = document.createElement('canvas')
  canvas.width = p.width
  canvas.height = p.height
  const c = canvas.getContext('2d')
  if (!c) throw new Error('No canvas')
  c.fillStyle = p.background
  c.fillRect(0, 0, p.width, p.height)
  for (const m of p.marks) {
    if (m.kind === 'text') write(c, m)
    else {
      c.fillStyle = m.color
      c.beginPath()
      if (m.radius) c.arc(m.x + m.width / 2, m.y + m.height / 2, m.radius, 0, 7)
      else c.rect(m.x, m.y, m.width, m.height)
      c.fill()
    }
  }
  return new Promise((resolve, reject) =>
    canvas.toBlob(
      (b) => (b ? resolve(b) : reject(new Error('No image'))),
      'image/png',
    ),
  )
}

/**
 * Hands the image to the system's share sheet; where there's none for files,
 * it's downloaded. Call it inside the tap, with the image already drawn.
 */
export async function shareImage(image: Blob, name: string): Promise<void> {
  const file = new File([image], name, { type: 'image/png' })
  // (typeof: older browsers have neither.)
  if (
    typeof navigator.canShare === 'function' &&
    navigator.canShare({ files: [file] })
  ) {
    try {
      return await navigator.share({ files: [file] })
    } catch (error) {
      // Closed without choosing. Anything else: it's saved instead.
      if (error instanceof DOMException && error.name === 'AbortError') return
    }
  }
  const url = URL.createObjectURL(file)
  const link = document.createElement('a')
  link.href = url
  link.download = name
  link.click()
  setTimeout(() => URL.revokeObjectURL(url), 60_000)
}
