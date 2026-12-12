/**
 * The live hero stage, loaded after first paint (HeroStage): key plays
 * drop onto the floor and land with weight. Boom, boom, BOOM: every third
 * is a game-turner that falls from higher, hangs for a beat, slams harder,
 * shakes the stage and throws confetti in both Teams' colors.
 *
 * One requestAnimationFrame loop owns the motion and writes transforms
 * straight to the DOM; React only adds and removes cards. The loop stops
 * while the stage is off screen or the tab is hidden, and the drops wait
 * while a play is hovered, focused, turned over or held, or the visitor
 * pauses. Plays can be turned over (click, tap, Enter), lifted, and flung
 * into each other.
 */

import { useCallback, useEffect, useRef, useState } from 'react'
import { impactAudio } from './impactAudio'
import { PlayFaces } from './PlayCard'
import {
  COMPACT,
  WIDE,
  WIDE_QUERY,
  floorX,
  floorY,
  focusPoint,
  laneOf,
  slotAngle,
  slotFog,
  slotPoint,
  slotScale,
} from './stageLayout'
import { FloorSurface, Scoreboard } from './stageParts'
import type { DemoPlay, Tier } from './plays'
import type { Lane, StageLayout } from './stageLayout'
import { cn } from '@/lib/utils'

type Mode = 'drop' | 'slot' | 'free' | 'drag' | 'exit'

interface Body {
  key: string
  play: DemoPlay
  el: HTMLElement | null
  shadow: HTMLElement | null
  slot: number
  lane: Lane
  mode: Mode
  x: number
  y: number
  z: number
  vx: number
  vy: number
  vz: number
  /** Drawn size beyond perspective: smaller the farther back. */
  scale: number
  scaleV: number
  /** The haze last written, so it's only written when it changes. */
  fogShown: number
  frontShown: boolean
  /** Squash (positive) and stretch (negative). */
  q: number
  qv: number
  flip: number
  flipV: number
  roll: number
  rollV: number
  /** Seconds a big play hangs before it falls. */
  hang: number
  bounces: number
  landed: boolean
  flipped: boolean
  hovered: boolean
  focused: boolean
  fade: number
  lastTransform: string
}

/** Per tier: drop height, start speed, gravity, rest after, impact. */
const DROP: Record<
  Tier,
  {
    height: number
    speed: number
    gravity: number
    hang: number
    rest: number
    squash: number
    trauma: number
    rings: number
    dust: number
    bits: number
    hop: number
  }
> = {
  1: {
    height: 680,
    speed: 300,
    gravity: 4600,
    hang: 0,
    rest: 1.47,
    squash: 0.27,
    trauma: 0.42,
    rings: 2,
    dust: 14,
    bits: 0,
    hop: 170,
  },
  2: {
    height: 820,
    speed: 380,
    gravity: 5600,
    hang: 0.06,
    rest: 1.57,
    squash: 0.33,
    trauma: 0.64,
    rings: 2,
    dust: 18,
    bits: 14,
    hop: 240,
  },
  3: {
    height: 980,
    speed: 120,
    gravity: 7200,
    hang: 0.22,
    rest: 3.35,
    squash: 0.4,
    trauma: 0.95,
    rings: 3,
    dust: 18,
    bits: 46,
    hop: 360,
  },
}

const RINGS = 8
const DUST = 36
const BITS = 48
const STAMPS = 2

interface Particle {
  el: HTMLElement | null
  life: number
  dur: number
  delay: number
  x: number
  y: number
  z: number
  vx: number
  vy: number
  vz: number
  size: number
  spin: number
  spinV: number
}

const particle = (): Particle => ({
  el: null,
  life: 1,
  dur: 1,
  delay: 0,
  x: 0,
  y: 0,
  z: 0,
  vx: 0,
  vy: 0,
  vz: 0,
  size: 1,
  spin: 0,
  spinV: 0,
})

/** Smooth noise for the shake: a few incommensurate sines. */
const wobble = (t: number) =>
  Math.sin(t * 1.0) * 0.5 +
  Math.sin(t * 2.3 + 1.3) * 0.3 +
  Math.sin(t * 4.7) * 0.2

const rand = (a: number, b: number) => a + Math.random() * (b - a)

/** Spring a value toward a target; returns the new [value, velocity]. */
function spring(
  x: number,
  v: number,
  target: number,
  k: number,
  c: number,
  dt: number,
): [number, number] {
  const a = -k * (x - target) - c * v
  const nv = v + a * dt
  return [x + nv * dt, nv]
}

class Sim {
  layout: StageLayout
  bodies = new Map<string, Body>()
  rings = Array.from({ length: RINGS }, particle)
  dust = Array.from({ length: DUST }, particle)
  bits = Array.from({ length: BITS }, particle)
  stamps = Array.from({ length: STAMPS }, particle)
  stampText: Array<string> = []
  floor: HTMLElement | null = null
  shake: HTMLElement | null = null

  clock = 0
  nextDrop = 1.65
  index: number
  bigIndex = 1
  count = 0
  lastForced = -1
  audio: AudioContext | null = null

  tilt: number
  tiltV = 0
  yaw = 0
  yawV = 0
  tiltTarget: number
  yawTarget = 0
  pointerAt = -10
  trauma = 0

  userPaused = false
  held: Body | null = null
  frameId = 0
  last = 0
  visible = true
  running = false

  constructor(
    layout: StageLayout,
    readonly plays: ReadonlyArray<DemoPlay>,
    start: number,
    readonly spawn: (key: string, play: DemoPlay) => void,
    readonly remove: (key: string) => void,
    readonly score: (play: DemoPlay) => void,
  ) {
    this.layout = layout
    this.index = start
    this.tilt = layout.tilt
    this.tiltTarget = layout.tilt
  }

  // ── Lifecycle ──────────────────────────────────────────────────────────

  start() {
    if (this.running) return
    this.running = true
    this.last = performance.now()
    this.frameId = requestAnimationFrame(this.frame)
  }

  stop() {
    this.running = false
    cancelAnimationFrame(this.frameId)
  }

  setActive(active: boolean) {
    if (active) this.start()
    else this.stop()
  }

  frame = (now: number) => {
    if (!this.running) return
    const dt = Math.min(1 / 30, Math.max(0, (now - this.last) / 1000))
    this.last = now
    this.step(dt)
    this.write()
    this.frameId = requestAnimationFrame(this.frame)
  }

  // ── Bodies ─────────────────────────────────────────────────────────────

  body(
    key: string,
    play: DemoPlay,
    slot: number,
    lane: Lane,
    dropping: boolean,
  ): Body {
    const tier = DROP[play.tier]
    const p = slotPoint(this.layout, slot, lane)
    const b: Body = {
      key,
      play,
      el: null,
      shadow: null,
      slot,
      lane,
      mode: dropping ? 'drop' : 'slot',
      x: p.x,
      y: p.y,
      z: dropping ? tier.height : 0,
      vx: 0,
      vy: 0,
      vz: dropping ? -tier.speed : 0,
      scale: slotScale(this.layout, slot),
      scaleV: 0,
      fogShown: -1,
      frontShown: false,
      q: 0,
      qv: 0,
      flip: 0,
      flipV: 0,
      roll: dropping ? rand(-6, 6) : 0,
      rollV: 0,
      hang: dropping ? tier.hang : 0,
      bounces: 0,
      landed: !dropping,
      flipped: false,
      hovered: false,
      focused: false,
      fade: 1,
      lastTransform: '',
    }
    this.bodies.set(key, b)
    return b
  }

  attach(key: string, el: HTMLElement | null, part: 'card' | 'shadow') {
    const b = this.bodies.get(key)
    if (!b) return
    if (part === 'card') {
      b.el = el
      if (el) {
        if (b.landed) el.setAttribute('data-landed', '')
        el.setAttribute('aria-pressed', String(b.flipped))
        // Placed before the first frame, so it never shows at the floor.
        el.style.transform = this.cardTransform(b)
      }
    } else {
      b.shadow = el
      if (el) el.setAttribute('data-tier', String(b.play.tier))
    }
  }

  /** Where a play rests: its slot, or in front of everything when turned over. */
  target(b: Body) {
    return b.flipped
      ? focusPoint(this.layout)
      : slotPoint(this.layout, b.slot, b.lane)
  }

  anyFlipped(): boolean {
    for (const b of this.bodies.values()) if (b.flipped) return true
    return false
  }

  /** Waiting on the visitor: nothing new drops. */
  waiting(): boolean {
    if (this.userPaused || this.held) return true
    for (const b of this.bodies.values()) {
      if (b.flipped || b.hovered || b.focused) return true
    }
    return false
  }

  drop(forced?: DemoPlay) {
    const play = forced ?? this.plays[this.index++ % this.plays.length]
    // Push the rail back a slot; a free play is pulled back into line.
    for (const b of this.bodies.values()) {
      if (b.mode === 'exit') continue
      b.slot += 1
      if (b.slot >= this.layout.slots) {
        b.mode = 'exit'
        continue
      }
      if (b.mode === 'free') b.mode = 'slot'
      if (b.flipped) this.setFlipped(b, false)
    }
    const key = `${play.id}-${++this.count}`
    this.body(key, play, 0, laneOf(this.count), true)
    this.spawn(key, play)
    this.nextDrop = this.clock + DROP[play.tier].rest + DROP[play.tier].hang
  }

  /** The visitor's "drop a big play": the next game-turner, now. */
  dropBig() {
    if (this.clock - this.lastForced < 0.6) return
    this.lastForced = this.clock
    const big = this.plays.filter((p) => p.tier === 3)
    this.drop(big[this.bigIndex++ % big.length])
    this.start()
  }

  setFlipped(b: Body, flipped: boolean) {
    b.flipped = flipped
    b.el?.setAttribute('aria-pressed', String(flipped))
  }

  toggle(key: string) {
    const b = this.bodies.get(key)
    if (!b || b.mode === 'exit' || b.mode === 'drop') return
    const flip = !b.flipped
    // One at a time: the play turned over comes forward on its own.
    if (flip) this.unflipAll()
    this.setFlipped(b, flip)
    if (b.mode === 'free') b.mode = 'slot'
    if (flip) b.rollV += rand(-60, 60)
  }

  unflipAll() {
    for (const b of this.bodies.values()) this.setFlipped(b, false)
  }

  setLayout(layout: StageLayout) {
    this.layout = layout
    this.tiltTarget = layout.tilt
    for (const b of this.bodies.values()) {
      if (b.slot >= layout.slots && b.mode !== 'exit') b.mode = 'exit'
      else if (b.mode === 'free') b.mode = 'slot'
    }
  }

  // ── Input ──────────────────────────────────────────────────────────────

  point(nx: number, ny: number) {
    this.pointerAt = performance.now() / 1000
    this.yawTarget = (nx - 0.5) * (this.layout === WIDE ? -10 : -4)
    this.tiltTarget = this.layout.tilt + (ny - 0.5) * -8
  }

  /** A screen-space drag, turned into the floor's plane (perspective aside). */
  toFloor(dx: number, dy: number): [number, number] {
    const t = (this.tilt * Math.PI) / 180
    const y = (this.yaw * Math.PI) / 180
    const a = dx
    const b = dy / Math.max(0.3, Math.cos(t))
    return [
      a * Math.cos(y) + b * Math.sin(y),
      -a * Math.sin(y) + b * Math.cos(y),
    ]
  }

  grab(key: string): Body | null {
    const b = this.bodies.get(key)
    if (!b || b.mode === 'exit' || b.mode === 'drop') return null
    b.mode = 'drag'
    b.vx = 0
    b.vy = 0
    this.held = b
    return b
  }

  release(vx: number, vy: number) {
    const b = this.held
    if (!b) return
    this.held = null
    const max = 3200
    const speed = Math.hypot(vx, vy)
    const scale = speed > max ? max / speed : 1
    b.mode = 'free'
    b.vx = vx * scale
    b.vy = vy * scale
  }

  // ── Effects ────────────────────────────────────────────────────────────

  claim(pool: Array<Particle>): Particle {
    let oldest = pool[0]
    for (const p of pool) {
      if (p.life >= p.dur) return p
      if (p.life / p.dur > oldest.life / oldest.dur) oldest = p
    }
    return oldest
  }

  impact(b: Body, first: boolean) {
    const tier = DROP[b.play.tier]
    const scale = first ? 1 : 0.35
    b.q = tier.squash * scale
    b.qv = 0
    b.rollV += rand(-1, 1) * 120 * scale * b.play.tier
    this.trauma = Math.min(1, this.trauma + tier.trauma * scale)
    if (!first) return

    b.landed = true
    b.el?.setAttribute('data-landed', '')
    if (b.slot === 0) {
      this.score(b.play)
      if (this.audio?.state === 'running') impactAudio(this.audio, b.play.tier)
    }
    const big = b.play.tier === 3

    for (let i = 0; i < tier.rings; i++) {
      const r = this.claim(this.rings)
      Object.assign(r, {
        life: 0,
        dur: 0.7 + i * 0.12,
        delay: i * 0.09,
        x: b.x,
        y: b.y,
        size: (big ? 7.5 : 5) + i * 1.8,
      })
      r.el?.toggleAttribute('data-big', big && i === 0)
    }
    for (let i = 0; i < tier.dust; i++) {
      const d = this.claim(this.dust)
      const a = (i / tier.dust) * Math.PI * 2 + rand(-0.2, 0.2)
      const v = rand(260, 620) * (big ? 1.4 : 1)
      Object.assign(d, {
        life: 0,
        dur: rand(0.55, 0.9),
        delay: 0,
        x: b.x + Math.cos(a) * this.layout.cardW * 0.3,
        y: b.y + Math.sin(a) * 26,
        vx: Math.cos(a) * v,
        vy: Math.sin(a) * v * 0.55,
        size: rand(0.8, 1.6) * (big ? 1.3 : 1),
      })
    }
    const colors = [
      b.play.away.color,
      b.play.home.color,
      'var(--signal)',
      'var(--foreground)',
    ]
    for (let i = 0; i < tier.bits; i++) {
      const c = this.claim(this.bits)
      Object.assign(c, {
        life: 0,
        dur: rand(1.2, 1.9),
        delay: rand(0, 0.06),
        x: b.x + rand(-0.5, 0.5) * this.layout.cardW,
        y: b.y + rand(-20, 20),
        z: rand(20, 90),
        vx: rand(-420, 420),
        vy: rand(-380, 160),
        vz: rand(520, 1150) * (big ? 1 : 0.7),
        spin: rand(0, 360),
        spinV: rand(-900, 900),
        size: rand(0.8, 1.3),
      })
      if (c.el) c.el.style.background = colors[i % colors.length]
    }
    if (b.play.tier >= 2) {
      const s = this.claim(this.stamps)
      Object.assign(s, {
        life: 0,
        dur: big ? 1.9 : 1.3,
        delay: 0,
        x: b.x,
        y: b.y - this.layout.gap * 0.85,
        size: big ? 1 : 0.7,
      })
      if (s.el) s.el.textContent = b.play.label
    }
    // The floor jumps: everything resting near it hops.
    for (const o of this.bodies.values()) {
      if (o === b || o.mode === 'drop' || o.mode === 'exit') continue
      const d = Math.hypot(o.x - b.x, o.y - b.y)
      const k = Math.max(0, 1 - d / (this.layout.gap * 4.5))
      o.vz += tier.hop * k
      o.rollV += rand(-1, 1) * 70 * k * b.play.tier
    }
  }

  // ── Step ───────────────────────────────────────────────────────────────

  step(dt: number) {
    // While waiting the clock holds, so the next drop waits too.
    const waiting = this.waiting()
    if (!waiting) {
      this.clock += dt
      if (this.clock >= this.nextDrop) this.drop()
    }

    // Parallax: the pointer, else a slow sway. The sway holds while the
    // visitor reads or holds a play, and stops when they pause.
    const t = performance.now() / 1000
    if (t - this.pointerAt > 2.5 && !(waiting && !this.userPaused)) {
      const sway = this.layout === WIDE ? 3.5 : 1.5
      this.yawTarget = this.userPaused ? 0 : Math.sin(t * 0.35) * sway
      this.tiltTarget =
        this.layout.tilt + (this.userPaused ? 0 : Math.sin(t * 0.27) * 1.5)
    }
    ;[this.yaw, this.yawV] = spring(
      this.yaw,
      this.yawV,
      this.yawTarget,
      40,
      11,
      dt,
    )
    ;[this.tilt, this.tiltV] = spring(
      this.tilt,
      this.tiltV,
      this.tiltTarget,
      40,
      11,
      dt,
    )

    this.trauma = Math.max(0, this.trauma - dt * 1.5)

    for (const b of this.bodies.values()) this.stepBody(b, dt)
    this.collide()
    this.stepParticles(dt)
  }

  stepBody(b: Body, dt: number) {
    const l = this.layout
    ;[b.flip, b.flipV] = spring(
      b.flip,
      b.flipV,
      b.flipped ? 180 : 0,
      170,
      19,
      dt,
    )
    ;[b.roll, b.rollV] = spring(b.roll, b.rollV, 0, 120, 9, dt)

    if (b.mode === 'drop') {
      if (b.hang > 0) {
        b.hang -= dt
        b.z += Math.sin(b.hang * 80) * 0.6
        return
      }
      b.vz -= DROP[b.play.tier].gravity * dt
      b.z += b.vz * dt
      // Stretch as it falls fast, squash on contact.
      b.q = Math.max(-0.16, b.vz / 9000)
      if (b.z <= 0) {
        b.z = 0
        const speed = -b.vz
        this.impact(b, b.bounces === 0)
        b.bounces += 1
        if (b.bounces >= 2 || speed < 200) {
          b.mode = 'slot'
          b.vz = 0
        } else {
          b.vz = speed * 0.14
        }
      }
      return
    }

    ;[b.q, b.qv] = spring(b.q, b.qv, 0, 900, 20, dt)

    if (b.mode === 'exit') {
      b.fade -= dt / 0.45
      b.y -= 160 * dt
      b.z -= 60 * dt
      if (b.fade <= 0) {
        this.bodies.delete(b.key)
        this.remove(b.key)
      }
      return
    }

    const size = b.flipped ? 1.04 : slotScale(l, b.slot)
    ;[b.scale, b.scaleV] = spring(b.scale, b.scaleV, size, 90, 16, dt)

    if (b.mode === 'slot') {
      const p = this.target(b)
      ;[b.x, b.vx] = spring(b.x, b.vx, p.x, 90, 15, dt)
      ;[b.y, b.vy] = spring(b.y, b.vy, p.y, 90, 15, dt)
    } else if (b.mode === 'free') {
      b.x += b.vx * dt
      b.y += b.vy * dt
      const f = Math.exp(-2.2 * dt)
      b.vx *= f
      b.vy *= f
      if (Math.hypot(b.vx, b.vy) < 6) {
        b.vx = 0
        b.vy = 0
      }
      // The walls: as far as the rail runs back, a little in front of NOW.
      const mx = l.lanes[l.lanes.length - 1] + l.cardW * 0.4
      const minY = l.front - l.back - l.slots * l.gap
      const maxY = l.front + 110
      if (Math.abs(b.x) > mx) {
        b.x = Math.sign(b.x) * mx
        this.bump(Math.abs(b.vx))
        b.vx *= -0.55
      }
      if (b.y < minY || b.y > maxY) {
        b.y = b.y < minY ? minY : maxY
        this.bump(Math.abs(b.vy))
        b.vy *= -0.55
      }
    }

    // Height: lifted when looked at or held, else resting; hops fall back.
    const lift =
      b.mode === 'drag' ? 80 : b.flipped ? 46 : b.hovered || b.focused ? 30 : 0
    if (b.z > lift + 0.5 || b.vz > 0) {
      b.vz -= 3400 * dt
      b.z += b.vz * dt
      if (b.z <= lift) {
        b.z = lift
        b.vz = Math.abs(b.vz) > 90 ? -b.vz * 0.28 : 0
        if (b.vz > 0) b.q = Math.min(0.12, b.vz / 2400)
      }
    } else {
      b.z += (lift - b.z) * Math.min(1, dt * 14)
      b.vz = 0
    }
  }

  /** A wall or a play hit hard enough to feel. */
  bump(speed: number) {
    if (speed > 700) this.trauma = Math.min(1, this.trauma + speed / 9000)
  }

  collide() {
    const r = this.layout.cardW * 0.46
    const list = [...this.bodies.values()].filter(
      (b) => b.mode === 'free' || b.mode === 'drag' || b.mode === 'slot',
    )
    for (let i = 0; i < list.length; i++) {
      for (let j = i + 1; j < list.length; j++) {
        const a = list[i]
        const b = list[j]
        const movingA = a.mode !== 'slot'
        const movingB = b.mode !== 'slot'
        if (!movingA && !movingB) continue
        // A play turned over floats clear of the rest.
        if (a.flipped || b.flipped) continue
        const dx = b.x - a.x
        const dy = (b.y - a.y) * 1.6
        const d = Math.hypot(dx, dy)
        if (d >= 2 * r || d === 0) continue
        const nx = dx / d
        const ny = dy / d
        const rel = (a.vx - b.vx) * nx + (a.vy - b.vy) * ny
        // Knocked out of line: the play hit goes free.
        for (const o of [a, b]) if (o.mode === 'slot') o.mode = 'free'
        const overlap = (2 * r - d) / 2
        if (a.mode !== 'drag') {
          a.x -= nx * overlap
          a.y -= (ny * overlap) / 1.6
        }
        if (b.mode !== 'drag') {
          b.x += nx * overlap
          b.y += (ny * overlap) / 1.6
        }
        if (rel <= 0) continue
        const j2 = rel * 0.8
        if (a.mode !== 'drag') {
          a.vx -= j2 * nx
          a.vy -= j2 * ny
        }
        if (b.mode !== 'drag') {
          b.vx += j2 * nx * (a.mode === 'drag' ? 1.6 : 1)
          b.vy += j2 * ny * (a.mode === 'drag' ? 1.6 : 1)
        }
        const hop = Math.min(320, rel * 0.22)
        a.vz += a.mode === 'drag' ? 0 : hop * 0.5
        b.vz += b.mode === 'drag' ? 0 : hop
        b.rollV += rand(-1, 1) * Math.min(200, rel * 0.15)
        if (rel > 450) {
          this.bump(rel)
          this.puff((a.x + b.x) / 2, (a.y + b.y) / 2, Math.min(8, rel / 150))
        }
      }
    }
  }

  puff(x: number, y: number, n: number) {
    for (let i = 0; i < n; i++) {
      const d = this.claim(this.dust)
      const a = rand(0, Math.PI * 2)
      const v = rand(120, 320)
      Object.assign(d, {
        life: 0,
        dur: rand(0.4, 0.7),
        delay: 0,
        x,
        y,
        vx: Math.cos(a) * v,
        vy: Math.sin(a) * v * 0.6,
        size: rand(0.6, 1.1),
      })
    }
  }

  stepParticles(dt: number) {
    const live = (p: Particle) => p.life < p.dur
    for (const p of this.rings) if (live(p)) p.life += dt
    for (const p of this.stamps) if (live(p)) p.life += dt
    for (const p of this.dust) {
      if (!live(p)) continue
      p.life += dt
      p.x += p.vx * dt
      p.y += p.vy * dt
      const f = Math.exp(-4 * dt)
      p.vx *= f
      p.vy *= f
    }
    for (const p of this.bits) {
      if (!live(p)) continue
      if (p.delay > 0) {
        p.delay -= dt
        continue
      }
      p.life += dt
      p.vz -= 1700 * dt
      const drag = Math.exp(-1.6 * dt)
      p.vx *= drag
      p.vy *= drag
      p.vz = Math.max(p.vz, -340)
      p.x += p.vx * dt
      p.y += p.vy * dt
      p.z = Math.max(0, p.z + p.vz * dt)
      p.spin += p.spinV * dt
    }
  }

  // ── Write ──────────────────────────────────────────────────────────────

  cardTransform(b: Body): string {
    const l = this.layout
    const X = floorX(l, b.x)
    const Y = floorY(l, b.y)
    const sx = (1 + b.q * 0.55) * b.scale
    const sy = (1 - b.q) * b.scale
    return (
      `translate3d(calc(${X.toFixed(1)}px - 50%), calc(${Y.toFixed(1)}px - 100%), ${b.z.toFixed(1)}px) ` +
      `rotateZ(${(slotAngle(l, b.x) - this.yaw).toFixed(2)}deg) rotateX(${(-this.tilt).toFixed(2)}deg) ` +
      `rotateZ(${b.roll.toFixed(2)}deg) rotateY(${b.flip.toFixed(1)}deg) ` +
      `scale(${sx.toFixed(3)}, ${sy.toFixed(3)})`
    )
  }

  write() {
    const l = this.layout
    const flipped = this.anyFlipped()
    if (this.floor) {
      this.floor.style.transform = `rotateX(${this.tilt.toFixed(2)}deg) rotateZ(${this.yaw.toFixed(2)}deg)`
    }
    if (this.shake) {
      const s = this.trauma * this.trauma
      const t = performance.now() / 1000
      this.shake.style.transform =
        s > 0.001
          ? `translate(${(wobble(t * 41) * 22 * s).toFixed(2)}px, ${(wobble(t * 37 + 9) * 16 * s).toFixed(2)}px) rotate(${(wobble(t * 29 + 4) * 1.1 * s).toFixed(3)}deg)`
          : ''
    }

    for (const b of this.bodies.values()) {
      if (b.el) {
        const tr = this.cardTransform(b)
        if (tr !== b.lastTransform) {
          b.el.style.transform = tr
          b.lastTransform = tr
        }
        if (b.fade < 1) b.el.style.opacity = Math.max(0, b.fade).toFixed(3)
        // Haze with distance; everything else hazes behind a turned play.
        const fog = b.flipped
          ? 0
          : Math.max(slotFog(l, b.slot), flipped ? 0.55 : 0)
        if (fog !== b.fogShown) {
          b.el.style.setProperty('--hs-fog', String(fog))
          b.fogShown = fog
        }
        const front = b.slot === 0 && b.landed && b.mode !== 'exit'
        if (front !== b.frontShown) {
          b.el.toggleAttribute('data-front', front)
          b.frontShown = front
        }
      }
      if (b.shadow) {
        const h = Math.max(0, b.z)
        const spread = (1 + h / 420) * b.scale
        const o = Math.max(0.06, 1 - h / 650) * Math.max(0, b.fade)
        b.shadow.style.transform = `translate3d(${floorX(l, b.x).toFixed(1)}px, ${floorY(l, b.y).toFixed(1)}px, 1px) translate(-50%, -50%) scale(${spread.toFixed(3)})`
        b.shadow.style.opacity = o.toFixed(3)
        b.shadow.toggleAttribute('data-falling', b.mode === 'drop')
      }
    }

    const at = (p: Particle) =>
      `${floorX(l, p.x).toFixed(1)}px, ${floorY(l, p.y).toFixed(1)}px`
    for (const p of this.rings) {
      if (!p.el) continue
      const k = Math.max(0, p.life - p.delay) / (p.dur - p.delay)
      if (p.life >= p.dur || p.life < p.delay) {
        p.el.style.opacity = '0'
        continue
      }
      const e = 1 - Math.pow(1 - k, 3)
      p.el.style.transform = `translate3d(${at(p)}, 2px) translate(-50%, -50%) scale(${(0.3 + e * p.size).toFixed(3)})`
      p.el.style.opacity = ((1 - k) * 0.9).toFixed(3)
    }
    for (const p of this.dust) {
      if (!p.el) continue
      if (p.life >= p.dur) {
        p.el.style.opacity = '0'
        continue
      }
      const k = p.life / p.dur
      p.el.style.transform = `translate3d(${at(p)}, 3px) translate(-50%, -50%) scale(${(p.size * (0.5 + k * 1.4)).toFixed(3)})`
      p.el.style.opacity = ((1 - k) * 0.7).toFixed(3)
    }
    for (const p of this.bits) {
      if (!p.el) continue
      if (p.life >= p.dur || p.delay > 0) {
        p.el.style.opacity = '0'
        continue
      }
      const k = p.life / p.dur
      p.el.style.transform = `translate3d(${at(p)}, ${p.z.toFixed(1)}px) rotateX(${(-this.tilt).toFixed(1)}deg) rotateZ(${p.spin.toFixed(0)}deg) rotateY(${(p.spin * 1.7).toFixed(0)}deg) scale(${p.size.toFixed(2)})`
      p.el.style.opacity = (k > 0.75 ? (1 - k) / 0.25 : 1).toFixed(3)
    }
    for (const p of this.stamps) {
      if (!p.el) continue
      if (p.life >= p.dur) {
        p.el.style.opacity = '0'
        continue
      }
      const k = p.life / p.dur
      const s = p.size * (1 + 0.35 * Math.pow(1 - Math.min(1, k * 5), 3))
      p.el.style.transform = `translate3d(${at(p)}, 1px) translate(-50%, -50%) scale(${s.toFixed(3)})`
      p.el.style.opacity = (k < 0.1 ? k / 0.1 : 1 - (k - 0.1) / 0.9).toFixed(3)
    }
  }
}

interface Card {
  key: string
  play: DemoPlay
}

export interface StageEngineProps {
  plays: ReadonlyArray<DemoPlay>
  /** What the still showed, newest first, so the hand-over doesn't jump. */
  still: ReadonlyArray<DemoPlay>
  /** The index in `plays` the drops continue from. */
  next: number
}

export function StageEngine({ plays, still, next }: StageEngineProps) {
  const [cards, setCards] = useState<Array<Card>>(() =>
    still.map((play, i) => ({ key: `${play.id}-still${i}`, play })),
  )
  const [latest, setLatest] = useState(still[0])
  const [audible, setAudible] = useState(false)
  const [paused, setPaused] = useState(false)
  const simRef = useRef<Sim | null>(null)
  const rootRef = useRef<HTMLDivElement>(null)

  if (!simRef.current) {
    const wide =
      typeof window !== 'undefined' && window.matchMedia(WIDE_QUERY).matches
    const sim = new Sim(
      wide ? WIDE : COMPACT,
      plays,
      next,
      (key, play) => setCards((c) => [...c, { key, play }]),
      (key) => setCards((c) => c.filter((x) => x.key !== key)),
      setLatest,
    )
    // As the still placed them (HeroStage); the drops carry on the turns.
    still.forEach((play, i) =>
      sim.body(
        `${play.id}-still${i}`,
        play,
        i,
        laneOf(still.length - i),
        false,
      ),
    )
    sim.count = still.length
    simRef.current = sim
  }
  const sim = simRef.current

  // Run only while the stage is on screen and the tab is visible.
  useEffect(() => {
    const root = rootRef.current
    if (!root) return
    let onScreen = true
    const update = () => sim.setActive(onScreen && !document.hidden)
    const io = new IntersectionObserver(([entry]) => {
      onScreen = entry.isIntersecting
      update()
    })
    io.observe(root)
    document.addEventListener('visibilitychange', update)
    const mq = window.matchMedia(WIDE_QUERY)
    const onLayout = () => sim.setLayout(mq.matches ? WIDE : COMPACT)
    mq.addEventListener('change', onLayout)
    update()
    return () => {
      io.disconnect()
      document.removeEventListener('visibilitychange', update)
      mq.removeEventListener('change', onLayout)
      sim.stop()
    }
  }, [sim])

  useEffect(
    () => () => {
      if (sim.audio) void sim.audio.close()
      sim.audio = null
    },
    [sim],
  )

  const toggleAudio = () => {
    if (sim.audio) {
      void sim.audio.close()
      sim.audio = null
      setAudible(false)
    } else if (typeof AudioContext !== 'undefined') {
      sim.audio = new AudioContext()
      void sim.audio.resume()
      setAudible(true)
      impactAudio(sim.audio, 1)
    }
  }

  // Turned-over plays turn back a while after the pointer leaves.
  const unflipTimer = useRef(0)
  const onStageLeave = useCallback(() => {
    window.clearTimeout(unflipTimer.current)
    unflipTimer.current = window.setTimeout(() => {
      if (!rootRef.current?.contains(document.activeElement)) sim.unflipAll()
    }, 3500)
  }, [sim])
  useEffect(() => () => window.clearTimeout(unflipTimer.current), [])

  const onStageMove = (e: React.PointerEvent) => {
    if (e.pointerType !== 'mouse') return
    window.clearTimeout(unflipTimer.current)
    const r = e.currentTarget.getBoundingClientRect()
    sim.point((e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height)
  }

  return (
    <div
      ref={rootRef}
      className="absolute inset-0"
      onPointerMove={onStageMove}
      onPointerLeave={onStageLeave}
      onKeyDown={(e) => {
        if (e.key === 'Escape') sim.unflipAll()
      }}
    >
      <div
        ref={(el) => {
          sim.shake = el
        }}
        className="hs-shake"
      >
        <div
          ref={(el) => {
            sim.floor = el
          }}
          className="hs-floor"
        >
          <FloorSurface />
          {sim.stamps.map((p, i) => (
            <span
              key={`s${i}`}
              ref={(el) => {
                p.el = el
              }}
              aria-hidden="true"
              className="hs-stamp"
            />
          ))}
          {sim.rings.map((p, i) => (
            <span
              key={`r${i}`}
              ref={(el) => {
                p.el = el
              }}
              aria-hidden="true"
              className="hs-ring"
            />
          ))}
          {sim.dust.map((p, i) => (
            <span
              key={`d${i}`}
              ref={(el) => {
                p.el = el
              }}
              aria-hidden="true"
              className="hs-dust"
            />
          ))}
          {cards.map((c) => (
            <PlayBody key={c.key} card={c} sim={sim} />
          ))}
          {sim.bits.map((p, i) => (
            <span
              key={`b${i}`}
              ref={(el) => {
                p.el = el
              }}
              aria-hidden="true"
              className="hs-bit"
            />
          ))}
        </div>
      </div>
      <Scoreboard play={latest} />
      <div className="hs-controls">
        <button
          type="button"
          aria-label="Drop a big play"
          className="key inline-flex h-9 items-center gap-2 rounded-control px-3 text-3xs font-bold uppercase"
          onClick={() => sim.dropBig()}
        >
          <span aria-hidden="true" className="led" />
          <span>
            <span className="hidden sm:inline">Drop a </span>big play
          </span>
        </button>
        <button
          type="button"
          aria-label="Impact sound"
          aria-pressed={audible}
          title={audible ? 'Mute impact sound' : 'Enable impact sound'}
          className="key inline-flex size-9 items-center justify-center rounded-control"
          onClick={toggleAudio}
        >
          <svg
            aria-hidden="true"
            width="17"
            height="17"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            fill="none"
          >
            <path d="M3 9h4l5-4v14l-5-4H3z" fill="currentColor" />
            <path
              d={audible ? 'M16 8q4 4 0 8M19 5q7 7 0 14' : 'M16 9l6 6m0-6-6 6'}
            />
          </svg>
        </button>
        <button
          type="button"
          aria-pressed={paused}
          aria-label={paused ? 'Play the demo' : 'Pause the demo'}
          className="key inline-flex size-9 items-center justify-center rounded-control"
          onClick={() => {
            sim.userPaused = !sim.userPaused
            setPaused(sim.userPaused)
          }}
        >
          <PauseGlyph paused={paused} />
        </button>
      </div>
    </div>
  )
}

function PlayBody({ card, sim }: { card: Card; sim: Sim }) {
  const drag = useRef<{
    id: number
    x0: number
    y0: number
    bx: number
    by: number
    lx: number
    ly: number
    lt: number
    vx: number
    vy: number
    moved: boolean
  } | null>(null)
  const suppressClick = useRef(false)

  const onPointerDown = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return
    const b = sim.bodies.get(card.key)
    if (!b) return
    drag.current = {
      id: e.pointerId,
      x0: e.clientX,
      y0: e.clientY,
      bx: b.x,
      by: b.y,
      lx: e.clientX,
      ly: e.clientY,
      lt: e.timeStamp,
      vx: 0,
      vy: 0,
      moved: false,
    }
  }
  const onPointerMove = (e: React.PointerEvent<HTMLButtonElement>) => {
    const d = drag.current
    if (!d || d.id !== e.pointerId) return
    if (!d.moved) {
      if (Math.hypot(e.clientX - d.x0, e.clientY - d.y0) < 7) return
      const b = sim.grab(card.key)
      if (!b) {
        drag.current = null
        return
      }
      d.moved = true
      d.bx = b.x
      d.by = b.y
      e.currentTarget.setPointerCapture(e.pointerId)
    }
    const b = sim.bodies.get(card.key)
    if (!b) return
    const [fx, fy] = sim.toFloor(e.clientX - d.x0, e.clientY - d.y0)
    b.x = d.bx + fx
    b.y = d.by + fy
    const dt = Math.max(1, e.timeStamp - d.lt) / 1000
    const [sx, sy] = sim.toFloor(e.clientX - d.lx, e.clientY - d.ly)
    d.vx = d.vx * 0.6 + (sx / dt) * 0.4
    d.vy = d.vy * 0.6 + (sy / dt) * 0.4
    b.rollV += (sx / dt) * -0.02
    d.lx = e.clientX
    d.ly = e.clientY
    d.lt = e.timeStamp
  }
  const onPointerUp = (e: React.PointerEvent<HTMLButtonElement>) => {
    const d = drag.current
    drag.current = null
    if (!d?.moved) return
    suppressClick.current = true
    // A release after the pointer stopped is a drop, not a fling.
    const still = e.timeStamp - d.lt > 80
    sim.release(still ? 0 : d.vx, still ? 0 : d.vy)
  }

  return (
    <>
      <span
        ref={(el) => sim.attach(card.key, el, 'shadow')}
        aria-hidden="true"
        className="hs-shadow"
      />
      <button
        ref={(el) => sim.attach(card.key, el, 'card')}
        type="button"
        className={cn('hs-card', card.play.kind === 'scoring' && 'is-scoring')}
        onClick={() => {
          if (suppressClick.current) {
            suppressClick.current = false
            return
          }
          sim.toggle(card.key)
        }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={() => {
          drag.current = null
          sim.release(0, 0)
        }}
        onPointerEnter={(e) => {
          if (e.pointerType !== 'mouse') return
          const b = sim.bodies.get(card.key)
          if (b) b.hovered = true
        }}
        onPointerLeave={() => {
          const b = sim.bodies.get(card.key)
          if (b) b.hovered = false
        }}
        onFocus={() => {
          const b = sim.bodies.get(card.key)
          if (b) b.focused = true
        }}
        onBlur={() => {
          const b = sim.bodies.get(card.key)
          if (b) b.focused = false
        }}
      >
        <PlayFaces play={card.play} />
      </button>
    </>
  )
}

function PauseGlyph({ paused }: { paused: boolean }) {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
      {paused ? (
        <path d="M3 1.5v9l7.5-4.5z" fill="currentColor" />
      ) : (
        <path d="M2.5 1.5h2.5v9H2.5zM7 1.5h2.5v9H7z" fill="currentColor" />
      )}
    </svg>
  )
}
