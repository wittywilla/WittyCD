// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The CD player's arithmetic, with nothing of a page in it, so the node tests read it directly: the
// stream's map, where a sample is, which format to ask for, how many loops, the keys, the display's
// time and the words read out. The player (player.ts) and the page (CdPlayer.tsx) use it.

export const CD_RATE = 44100
export const SECTOR_SAMPLES = 588
export const SECTORS_PER_SEC = 75

/** An item id: a string in module API 7, a number in older answers. */
export type Id = string | number

export type CdIndex = { number: number; lba: number }
export type CdTrack = {
  number: number; itemId?: Id; title: string; artist?: string; audio: boolean
  pregap: number; start: number; end: number // sectors from the start of the disc
  indexes: CdIndex[]; preEmphasis: boolean; isrc?: string
}
export type CdWarning = { code: string; message: string }
export type CdDisc = {
  id: Id; libraryId: Id; title: string; artist: string; year?: number | null; poster: string
  format: string; discId: string; cddbId?: string; toc: string; sizeBytes: number; sessions: number
  samples: number; durationSec: number; positionSec: number; tracks: CdTrack[]; hiddenTrack: boolean; hasGraphics: boolean
  problem?: string; warnings: CdWarning[]; formats: string[]; suggested: string
  lookup?: string; matches?: number; source?: string; releaseId?: string; hasCover?: boolean; attribution?: string
  insertEffect: boolean; insertSound: boolean
}
export type CdRepeat = 'off' | 'all' | 'one'
/** What the player asks the module for. pcm is offered by the route too, but no audio element plays it. */
export type CdFormat = 'flac' | 'wav' | 'aac'
export type CdQuality = 'auto' | 'lossless' | 'compressed'

export type Seg = { start: number; samples: number; lba: number; track: CdTrack }

/** The number of the audio before track 1, as players' displays and the stream route have it. */
export const HIDDEN = 0

/** The audio before track 1's index 1 as a track of its own, on a disc that has some there. */
export function hiddenTrack(disc: CdDisc): CdTrack | null {
  const first = disc.hiddenTrack ? disc.tracks.find((t) => t.audio) : undefined
  if (!first || first.start <= first.pregap) return null
  return { number: HIDDEN, title: 'Hidden track', audio: true, pregap: first.pregap, start: first.pregap, end: first.start, indexes: [], preEmphasis: first.preEmphasis }
}

/** A track that can be played, by its number; 0 is the hidden one. */
export const audioTrack = (disc: CdDisc, n: number): CdTrack | null =>
  n === HIDDEN ? hiddenTrack(disc) : disc.tracks.find((t) => t.number === n && t.audio) ?? null

/**
 * The stream's map. With no program it is the disc as it is, pregaps and all (track 1's is the
 * hidden track, when there is one); a program is each track from its index 1 to where the next one's
 * pregap starts. The module's stream does the same.
 */
export function layout(disc: CdDisc, program: number[] | null): Seg[] {
  const segs: Seg[] = []
  let at = 0
  const push = (lba: number, sectors: number, track: CdTrack) => {
    const samples = sectors * SECTOR_SAMPLES
    segs.push({ start: at, samples, lba, track })
    at += samples
  }
  if (!program) {
    const hidden = hiddenTrack(disc)
    if (hidden) push(hidden.start, hidden.end - hidden.start, hidden)
    for (const t of disc.tracks) {
      if (!t.audio) continue
      const from = hidden && t.start === hidden.end ? t.start : t.pregap
      push(from, t.end - from, t)
    }
    return segs
  }
  for (const n of program) {
    const t = audioTrack(disc, n)
    if (t) push(t.start, t.end - t.start, t)
  }
  return segs
}

export const lengthOf = (segs: Seg[]) => (segs.length ? segs[segs.length - 1].start + segs[segs.length - 1].samples : 0)

/** Where the disc starts playing: index 1 of its first track, past any pregap. */
export const startOfDisc = (first: CdTrack) => (first.start - first.pregap) * SECTOR_SAMPLES

/** The sample of the stream that is a sector of the disc, 0 when it isn't in the stream. */
export function sampleOfLba(segs: Seg[], lba: number): number {
  for (const s of segs) {
    const end = s.lba + s.samples / SECTOR_SAMPLES
    if (lba >= s.lba && lba < end) return s.start + (lba - s.lba) * SECTOR_SAMPLES
  }
  return 0
}

export type Place = { seg: Seg; track: CdTrack; trackSec: number; discSec: number; index: number }

/** What is at a sample of the stream, however many loops in: the track, the time in it (below zero in its pregap) and the index. */
export function placeAt(segs: Seg[], sample: number): Place | null {
  const len = lengthOf(segs)
  if (!len) return null
  const into = ((sample % len) + len) % len
  const seg = segs.find((x) => into < x.start + x.samples) || segs[0]
  const t = seg.track
  const lbaSample = seg.lba * SECTOR_SAMPLES + (into - seg.start)
  const lba = Math.floor(lbaSample / SECTOR_SAMPLES)
  let index = lba < t.start ? 0 : 1
  for (const x of t.indexes) if (lba >= x.lba) index = x.number
  return { seg, track: t, trackSec: (lbaSample - t.start * SECTOR_SAMPLES) / CD_RATE, discSec: lbaSample / CD_RATE, index }
}

/**
 * The format to ask for. AAC only when the disc offers it and the element can play what the host
 * makes of it (HLS); lossless when it can, FLAC before WAV.
 */
export function playableFormat(disc: CdDisc, quality: CdQuality, can: (type: string) => boolean = () => true, hls = true): CdFormat {
  const has = (f: string) => disc.formats.includes(f)
  const aac = has('aac') && hls
  if (quality === 'compressed' && aac) return 'aac'
  if (quality === 'auto' && disc.suggested === 'aac' && aac) return 'aac'
  if (has('flac') && can('audio/flac')) return 'flac'
  if (has('wav') && can('audio/wav')) return 'wav'
  return aac ? 'aac' : 'wav'
}

/** Whether "Always compressed" can be offered. */
export const offersCompressed = (disc: CdDisc, hls: boolean) => disc.formats.includes('aac') && hls

/** The order Repeat goes round: off, the whole disc, this track. */
export const nextRepeat = (r: CdRepeat): CdRepeat => ({ off: 'all', all: 'one', one: 'off' } as const)[r]

/**
 * Several times round in one stream: repeating without a join. WAV has a size limit (an album is
 * 800 MB), so it loops fewer times.
 */
export const loopsFor = (repeat: CdRepeat, format: CdFormat) =>
  repeat === 'off' ? 1 : repeat === 'one' ? (format === 'wav' ? 8 : 32) : (format === 'wav' ? 4 : 8)

/** A random order of the tracks, with the one playing kept first. */
export function shuffled(list: number[], first?: number, random: () => number = Math.random): number[] {
  const out = list.filter((n) => n !== first)
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1))
    ;[out[i], out[j]] = [out[j], out[i]]
  }
  return first != null && list.includes(first) ? [first, ...out] : out
}

/** A program after a track is added, or removed by its place; empty is no program. */
export const programAdd = (p: number[] | null, n: number) => [...(p || []), n]
export const programRemove = (p: number[] | null, at: number) => {
  const out = (p || []).filter((_, i) => i !== at)
  return out.length ? out : null
}

/** What the player does for a key. Arrows stay with spatial navigation, so a remote can move round the deck. */
export type KeyAction = 'toggle' | 'back10' | 'forward10' | 'next' | 'prev' | 'stop' | 'eject' | 'repeat' | 'shuffle'
export const KEYS: Record<string, KeyAction> = {
  ' ': 'toggle', k: 'toggle', MediaPlayPause: 'toggle',
  j: 'back10', MediaRewind: 'back10',
  l: 'forward10', MediaFastForward: 'forward10',
  n: 'next', PageDown: 'next', MediaTrackNext: 'next', ChannelDown: 'next',
  p: 'prev', PageUp: 'prev', MediaTrackPrevious: 'prev', ChannelUp: 'prev',
  s: 'stop', MediaStop: 'stop',
  e: 'eject',
  r: 'repeat',
  h: 'shuffle',
  // V, the visualizer, was the app's plugin: a view has none to show, so there is no V here.
}
export const keyAction = (key: string): KeyAction | null => (Object.prototype.hasOwnProperty.call(KEYS, key) ? KEYS[key] : null)

export const two = (n: number) => String(n).padStart(2, '0')
export const clock = (sec: number) => {
  const s = Math.floor(Math.abs(sec))
  return `${sec < 0 ? '-' : ''}${two(Math.floor(s / 60))}:${two(s % 60)}`
}
export const spoken = (sec: number) => {
  const s = Math.floor(Math.abs(sec))
  return `${Math.floor(s / 60)} minutes ${s % 60} seconds`
}

export type TimeMode = 'elapsed' | 'remain' | 'disc'
export const nextTimeMode = (m: TimeMode): TimeMode => ({ elapsed: 'remain', remain: 'disc', disc: 'elapsed' } as const)[m]

/** The display's time and its label. idle: nothing playing, which shows the disc's whole length. */
export function timeDisplay(durationSec: number, now: { trackSec: number; trackLen: number; discSec: number } | null, idle: boolean, mode: TimeMode) {
  if (idle || !now) return { value: clock(durationSec), label: 'TOTAL', spokenSec: durationSec }
  if (mode === 'remain') return { value: clock(-(now.trackLen - Math.max(0, now.trackSec))), label: 'REMAIN', spokenSec: now.trackSec }
  if (mode === 'disc') return { value: clock(-Math.max(0, durationSec - now.discSec)), label: 'DISC LEFT', spokenSec: now.trackSec }
  return { value: clock(now.trackSec), label: now.trackSec < 0 ? 'PREGAP' : 'ELAPSED', spokenSec: now.trackSec }
}

/** The title line of the display. */
export const displayTitle = (discTitle: string, loaded: boolean, idle: boolean, track: CdTrack | null) =>
  idle ? (loaded ? 'READY  ·  ' : 'LOADING  ·  ') + discTitle : (track?.title || '') + (track?.artist ? ` · ${track.artist}` : '')

/** What a screen reader is told when a track starts, politely. */
export const announcement = (track: CdTrack | null, idle: boolean) =>
  track && !idle ? `${track.number === HIDDEN ? 'Before track 1' : `Track ${track.number}`}: ${track.title}${track.artist ? ` by ${track.artist}` : ''}` : ''

/** The query of the stream route for what is asked. WAV seeks by itself, so it never has start. */
export function streamQuery(o: { format: CdFormat; tracks: number[] | null; loops: number; start: number }): Record<string, string> {
  const q: Record<string, string> = { format: o.format }
  if (o.tracks) q.tracks = o.tracks.join(',')
  if (o.loops > 1) q.loops = String(o.loops)
  if (o.format !== 'wav' && o.start > 0) q.start = String(Math.round(o.start))
  return q
}

/**
 * Where a place in the stream is on the whole disc as laid out, in seconds: what the app's own player
 * is handed, since it plays the disc from cdStream with no program, shuffle or loops. A place in a
 * pregap is its track's index 1.
 */
export function discPlace(disc: CdDisc, track: CdTrack | null, trackSec: number): number {
  if (!track) return 0
  return Math.max(0, sampleOfLba(layout(disc, null), track.start) / CD_RATE + Math.max(0, trackSec))
}

/** Where a disc left at `sec` (as discPlace has it) carries on in the whole-disc stream; null to start it from its beginning. */
export function resumeAt(segs: Seg[], sec: number): number | null {
  const at = Math.round(sec * CD_RATE)
  return sec > 3 && at < lengthOf(segs) ? at : null
}

/** The label of the admin's button for finding the album. */
export const identifyLabel = (disc: Pick<CdDisc, 'lookup' | 'matches'>) =>
  disc.lookup === 'ask' ? `Choose from ${disc.matches} matches` : disc.lookup === 'matched' ? 'Change album' : 'Find this album'

/** The repeat button's spoken label and text. */
export const repeatLabel = (r: CdRepeat) => `Repeat: ${r === 'one' ? 'this track' : r === 'all' ? 'the whole disc' : 'off'}`
export const repeatText = (r: CdRepeat) => `Repeat${r === 'one' ? ' 1' : r === 'all' ? ' all' : ''}`

/** Colours for a disc with no picture, worked out from its ID, so one disc always looks the same. */
export function generatedArt(seed: string) {
  let h = 0
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0
  const a = h % 360, b = (a + 40 + (h >> 9) % 80) % 360, c = (a + 180 + (h >> 17) % 60) % 360
  return `conic-gradient(from ${(h >> 3) % 360}deg, hsl(${a} 62% 42%), hsl(${b} 58% 30%), hsl(${c} 54% 38%), hsl(${a} 62% 42%))`
}
