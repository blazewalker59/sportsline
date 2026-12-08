/**
 * The Live Activity's layout (Hark's `style`), as small key tiles in a
 * well: each draws its layout's shape over its name, the current one a key
 * pressed in. A radio group to assistive tech. Three over two on a phone,
 * five across once the card has room, so a name never spills out.
 */

import type { LiveActivityInput } from '@/lib/liveActivity/schema'
import { cn } from '@/lib/utils'

export type LiveActivityStyle = LiveActivityInput['style']

export const STYLES: ReadonlyArray<readonly [LiveActivityStyle, string]> = [
  ['hero', 'Hero'],
  ['standard', 'Standard'],
  ['ring', 'Ring'],
  ['steps', 'Steps'],
  ['terminal', 'Terminal'],
]

export function StylePicker({
  value,
  onChange,
}: {
  value: LiveActivityStyle
  onChange: (style: LiveActivityStyle) => void
}) {
  return (
    <div className="@container">
      <div
        role="radiogroup"
        aria-label="Live Activity layout"
        // Six columns, each tile two wide: the second row's two centered.
        className="well grid grid-cols-6 gap-1 rounded-control p-1 *:col-span-2 [&>:nth-child(4)]:col-start-2 @min-[22rem]:grid-cols-5 @min-[22rem]:*:col-span-1 @min-[22rem]:[&>:nth-child(4)]:col-start-auto"
      >
        {STYLES.map(([style, name]) => {
          const checked = value === style
          return (
            <button
              key={style}
              type="button"
              role="radio"
              aria-checked={checked}
              data-style={style}
              onClick={() => onChange(style)}
              className={cn(
                'flex min-w-0 flex-col items-center gap-1.5 rounded-[8px] px-1 pt-2 pb-1.5 text-3xs leading-tight font-bold uppercase',
                checked
                  ? 'key key-pressed text-foreground'
                  : 'text-muted hover:text-foreground',
              )}
            >
              <Shape style={style} />
              <span className="max-w-full truncate">{name}</span>
            </button>
          )
        })}
      </div>
    </div>
  )
}

/** A thumbnail of the layout: a card, in the key's ink. */
function Shape({ style }: { style: LiveActivityStyle }) {
  const line = 'h-[2px] rounded-full bg-current'
  return (
    <span
      aria-hidden="true"
      className="relative flex h-6 w-10 shrink-0 overflow-hidden rounded-[4px] border border-current/40 p-[3px]"
    >
      {style === 'standard' && (
        <span className="flex w-full flex-col justify-between">
          <span className="flex items-center gap-[3px]">
            <span className="size-[6px] rounded-[1.5px] bg-current" />
            <span className="flex flex-1 flex-col gap-[2px]">
              <span className={cn(line, 'w-3/4')} />
              <span className={cn(line, 'w-1/2 opacity-50')} />
            </span>
          </span>
          <span className="h-[2px] w-full rounded-full bg-current/30">
            <span className="block h-full w-2/3 rounded-full bg-current" />
          </span>
        </span>
      )}
      {style === 'ring' && (
        <span className="flex w-full items-center gap-[4px]">
          <span
            className="size-[14px] shrink-0 rounded-full"
            style={{
              background:
                'conic-gradient(currentColor 0 65%, color-mix(in srgb, currentColor 30%, transparent) 0)',
              mask: 'radial-gradient(circle, transparent 3.5px, #000 4px)',
            }}
          />
          <span className="flex flex-1 flex-col gap-[2px]">
            <span className={cn(line, 'w-full')} />
            <span className={cn(line, 'w-2/3 opacity-50')} />
          </span>
        </span>
      )}
      {style === 'hero' && (
        <>
          <span className="flex w-full flex-col gap-[2px]">
            <span className="h-[5px] w-3/4 rounded-[1px] bg-current" />
            <span className={cn(line, 'w-1/2 opacity-50')} />
          </span>
          <span className="absolute inset-x-0 bottom-0 h-[3px] bg-current/30">
            <span className="block h-full w-2/3 bg-current" />
          </span>
        </>
      )}
      {style === 'steps' && (
        <span className="flex w-full flex-col justify-between">
          <span className={cn(line, 'w-3/4')} />
          <span className="flex gap-[2px]">
            {[0, 1, 2, 3, 4].map((i) => (
              <span
                key={i}
                className={cn(
                  'h-[3px] flex-1 rounded-full',
                  i < 3 ? 'bg-current' : 'bg-current/30',
                )}
              />
            ))}
          </span>
        </span>
      )}
      {style === 'terminal' && (
        <span className="flex w-full flex-col justify-center gap-[3px]">
          <span className="flex items-center gap-[3px]">
            {/* The prompt glyph. */}
            <span className="size-[4px] rotate-45 border-t-[1.5px] border-r-[1.5px] border-current" />
            <span className={cn(line, 'w-5')} />
          </span>
          <span className={cn(line, 'ml-[5px] w-3 opacity-50')} />
        </span>
      )}
    </span>
  )
}
