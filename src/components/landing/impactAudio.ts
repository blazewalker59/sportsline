import type { Tier } from './plays'

/** Two short drum voices: the deck's low thump and the snap of the rim.
 * Created only after an explicit button press, with no downloads or autoplay. */
export function impactAudio(context: AudioContext, tier: Tier) {
  const start = context.currentTime
  const hit = (
    hz: number,
    end: number,
    volume: number,
    length: number,
    delay = 0,
  ) => {
    const at = start + delay
    const voice = context.createOscillator()
    const level = context.createGain()
    voice.frequency.setValueAtTime(hz, at)
    voice.frequency.exponentialRampToValueAtTime(end, at + length * 0.48)
    level.gain.setValueAtTime(0, at)
    level.gain.linearRampToValueAtTime(volume, at + 0.006)
    level.gain.exponentialRampToValueAtTime(0.0001, at + length)
    voice.connect(level).connect(context.destination)
    voice.start(at)
    voice.stop(at + length)
  }
  hit(182, 66 - tier * 7, 0.14 + tier * 0.055, 0.25 + tier * 0.12)
  hit(590, 116, 0.098, 0.082)
  if (tier === 3) {
    hit(113, 42, 0.16, 0.79, 0.065)
    hit(335, 149, 0.052, 0.17, 0.144)
  }
}
