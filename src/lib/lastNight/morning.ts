import { zonedParts } from '@/lib/time/format'

/** 6am to noon Eastern: the only time a night's card can be up. Pure. */
export function nightMorning(now: number): boolean {
  const { hour } = zonedParts(now, 'America/New_York')
  return hour >= 6 && hour < 12
}
