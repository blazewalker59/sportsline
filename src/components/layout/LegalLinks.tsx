import { cn } from '@/lib/utils'
import { PRIVACY_PATH, SUPPORT_PATH, TERMS_PATH } from '@/lib/legal/paths'

const LINKS = [
  { href: PRIVACY_PATH, label: 'Privacy' },
  { href: TERMS_PATH, label: 'Terms' },
  { href: SUPPORT_PATH, label: 'Support' },
]

/** Plain links: the pages are the Worker's own, outside the app. */
export function LegalLinks({ className }: { className?: string }) {
  return (
    <nav aria-label="About Sportsline" className={cn('flex gap-5', className)}>
      {LINKS.map(({ href, label }) => (
        <a
          key={href}
          href={href}
          className="py-2 text-xs text-muted underline-offset-4 hover:text-foreground hover:underline"
        >
          {label}
        </a>
      ))}
    </nav>
  )
}
