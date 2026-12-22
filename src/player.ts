// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// Playing a CD: one <audio> element, one continuous stream. The module sends the whole disc (or a
// chosen order of tracks) as a single run of samples, so there is no join between tracks to get
// wrong. Tracks and indexes are places in that run, worked out from the disc's table the same way
// the module lays the stream out (engine.ts).
//
// The element is the view's own. When someone leaves the view while it plays, the view hands the
// disc to the app's own player (through host.ts), which plays cdStream through extends.players' stream,
// so nothing here needs to outlive the page.
//
// Progress: the place on the disc is saved every 14 seconds while it plays, on a pause and when the
// view is left, and forgotten on Stop, on eject and at the end, so the disc carries on from there
// next time (positionSec).
import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from 'react'
import {
  CD_RATE, HIDDEN, SECTOR_SAMPLES, SECTORS_PER_SEC, audioTrack, discPlace, hiddenTrack, layout, lengthOf, loopsFor, placeAt, playableFormat, resumeAt, sampleOfLba, shuffled, startOfDisc, streamQuery,
  type CdDisc, type CdFormat, type CdQuality, type CdRepeat, type CdTrack, type Seg,
} from './engine.ts'
import type { Host } from './host.ts'

export type CdNow = {
  disc: CdDisc
  track: CdTrack | null
  // trackSec counts up from index 1, and is negative in the pregap before it.
  trackSec: number; trackLen: number; index: number
  discSec: number; discLen: number
  repeat: CdRepeat; shuffle: boolean; program: number[] | null; order: number[] | null
  format: CdFormat; quality: CdQuality; buffering: boolean; stopped: boolean
}

export type CdActions = {
  insert: (disc: CdDisc, opts?: { play?: boolean; track?: number; quality?: CdQuality }) => void
  eject: () => void
  toggle: () => void
  stop: () => void
  next: () => void
  prev: () => void
  nextIndex: (dir: 1 | -1) => void
  seekInTrack: (sec: number) => void
  nudge: (sec: number) => void
  goTrack: (n: number, play?: boolean) => void
  setRepeat: (r: CdRepeat) => void
  setShuffle: (on: boolean) => void
  setProgram: (p: number[] | null) => void
  setQuality: (q: CdQuality) => void
  refresh: (disc: CdDisc) => void
}

/** How long a media address is used before a new one is asked for: they last about ten minutes. */
const URL_LIFE = 9 * 60 * 1000
/** How often the place on the disc is saved while it plays. */
const SAVE_EVERY = 14 * 1000

export const canHls = (a: HTMLAudioElement | null) => !!a && a.canPlayType('application/vnd.apple.mpegurl') !== ''

export function useCdEngine(host: Host, audio: RefObject<HTMLAudioElement | null>) {
  const [now, setNow] = useState<CdNow | null>(null)
  const [playing, setPlaying] = useState(false)
  const [error, setError] = useState('')
  // What a stream is for. Kept in a ref: timeupdate reads it several times a second.
  const e = useRef({
    disc: null as CdDisc | null,
    segs: [] as Seg[],
    program: null as number[] | null, // a chosen order
    order: null as number[] | null, // what is playing: the program, or a shuffle
    shuffle: false,
    repeat: 'off' as CdRepeat,
    loops: 1,
    format: 'flac' as CdFormat,
    quality: 'auto' as CdQuality,
    offset: 0, // the sample a reloaded stream started at
    current: null as CdTrack | null,
    index: 1,
    stopped: true,
    stalls: [] as number[],
    loadedAt: 0,
    shown: '',
    // A slider being dragged: where it is, and the seek that will follow it.
    pendingSec: null as number | null,
    pendingTimer: 0,
    reloads: 0,
    // The stream the element has, and the addresses asked for lately.
    srcKey: '',
    urls: new Map<string, { url: string; at: number }>(),
    gen: 0,
    // When the place was last saved, and what it was.
    savedAt: 0,
    saved: -1,
  })

  // Keeps the place on the disc for the person; 0 forgets it. A place that can't be kept is no
  // reason to stop the music.
  const save = (sec: number, done?: boolean) => {
    const s = e.current
    if (!s.disc) return
    const at = Math.round(sec)
    s.savedAt = performance.now()
    if (at === s.saved && !done) return
    s.saved = at
    host.savePosition(s.disc.id, at, done).catch(() => {})
  }
  const savePlace = () => {
    const s = e.current
    // An element that has just let its stream go has no place to tell.
    const at = s.disc && !s.stopped && audio.current?.readyState ? placeAt(s.segs, sample()) : null
    if (s.disc && at) save(discPlace(s.disc, at.track, at.trackSec))
  }

  const sample = () => {
    const a = audio.current
    return a ? Math.round(a.currentTime * CD_RATE) + e.current.offset : 0
  }
  const streamTracks = (): number[] | null => {
    const s = e.current
    if (s.repeat === 'one' && s.current) return [s.current.number]
    return s.order
  }
  const trackPosition = () => placeAt(e.current.segs, sample())?.trackSec ?? 0

  const publish = useCallback((tick = false) => {
    const s = e.current
    const d = s.disc
    if (!d) { setNow(null); return }
    const at = placeAt(s.segs, sample())
    let trackSec = 0, discSec = 0, index = 1
    if (at) {
      s.current = at.track
      trackSec = at.trackSec; discSec = at.discSec; index = at.index
      s.index = index
      if (s.pendingSec != null) trackSec = s.pendingSec
    }
    const a = audio.current
    const buffering = !!a && !a.paused && a.readyState < 3
    const shown = `${s.current?.number}|${index}|${Math.floor(trackSec)}|${buffering}|${s.stopped}`
    if (tick && shown === s.shown) return
    s.shown = shown
    setNow({
      disc: d, track: s.current, trackSec, trackLen: s.current ? (s.current.end - s.current.start) / SECTORS_PER_SEC : 0, index,
      discSec, discLen: lengthOf(s.segs) / CD_RATE, repeat: s.repeat, shuffle: s.shuffle, program: s.program, order: s.order, format: s.format, quality: s.quality,
      buffering, stopped: s.stopped,
    })
  }, [audio])

  // The address of a stream: asked of the app, and used again while it lasts.
  const addressOf = async (key: string, ask: () => Promise<string>) => {
    const s = e.current
    const had = s.urls.get(key)
    if (had && Date.now() - had.at < URL_LIFE) return had.url
    const url = await ask()
    if (s.urls.size > 16) s.urls.clear()
    s.urls.set(key, { url, at: Date.now() })
    return url
  }

  // loadAt points the element at a place in the stream. WAV carries its own seek table in its size,
  // so it seeks in the element; the others start a new request from that sample.
  const loadAt = (start: number, play: boolean) => {
    const a = audio.current
    const s = e.current
    if (!a || !s.disc) return
    const disc = s.disc
    const tracks = streamTracks()
    s.loops = loopsFor(s.repeat, s.format)
    const q = streamQuery({ format: s.format, tracks, loops: s.loops, start })
    const key = JSON.stringify(q)
    const gen = ++s.gen
    s.loadedAt = performance.now()
    s.stopped = false
    // Until the address comes, the place is where it will start.
    if (s.format !== 'wav' || !a.src) { s.offset = start; if (a.src) { a.pause(); forget(a); a.load() } }
    const ask = s.format === 'aac'
      ? () => host.compressed(disc.id, { ...(tracks && { tracks }), ...(s.loops > 1 && { loops: s.loops }), ...(start > 0 && { start: Math.round(start) }) })
      : () => host.stream(disc.id, q)
    addressOf(key, ask).then((url) => {
      if (gen !== s.gen || !s.disc) return
      setError('')
      if (s.format === 'wav') {
        s.offset = 0
        if (s.srcKey !== key || !a.src) {
          s.srcKey = key
          a.src = url
          if (start > 0) a.addEventListener('loadedmetadata', () => { a.currentTime = start / CD_RATE }, { once: true })
        } else {
          a.currentTime = start / CD_RATE
        }
      } else {
        s.offset = start
        s.srcKey = key
        a.src = url
      }
      if (play) a.play().catch(() => publish())
      publish()
    }, (err: unknown) => {
      if (gen !== s.gen) return
      setError(err instanceof Error ? err.message : 'This disc can’t be played just now')
      publish()
    })
    publish()
  }

  // Where in this stream a track's index 1 is, from the loop now playing.
  const startOf = (n: number): number | null => {
    const s = e.current
    const seg = s.segs.find((x) => x.track.number === n)
    if (!seg) return null
    const len = lengthOf(s.segs) || 1
    const loop = Math.floor(sample() / len) * len
    return loop + seg.start + (seg.track.start - seg.lba) * SECTOR_SAMPLES
  }

  const seekStream = (at: number) => {
    const a = audio.current
    const s = e.current
    if (!a || !s.disc) return
    const was = !a.paused || s.stopped
    if (s.format === 'wav' && a.src) {
      s.loadedAt = performance.now()
      a.currentTime = at / CD_RATE
      s.stopped = false
      if (was) a.play().catch(() => {})
      publish()
    } else {
      loadAt(at, was)
    }
  }

  const forget = (a: HTMLAudioElement) => {
    a.removeAttribute('src')
    e.current.srcKey = ''
  }

  const rebuild = (play: boolean) => {
    // A new stream, at the same place on the same track when it has one.
    const s = e.current
    if (!s.disc) return
    const cur = s.current
    const len = lengthOf(s.segs)
    const into = len ? sample() % len : 0
    const seg = s.segs.find((x) => into < x.start + x.samples)
    const lbaSample = seg ? seg.lba * SECTOR_SAMPLES + (into - seg.start) : 0
    s.segs = layout(s.disc, streamTracks())
    let target = 0
    if (cur) {
      const ns = s.segs.find((x) => x.track.number === cur.number)
      if (ns) target = Math.max(0, ns.start + lbaSample - ns.lba * SECTOR_SAMPLES)
    }
    if (s.format === 'wav' && audio.current) forget(audio.current)
    loadAt(target, play)
  }

  const listOrder = () => {
    const s = e.current
    return s.order || s.disc!.tracks.filter((t) => t.audio).map((t) => t.number)
  }

  const formatFor = (disc: CdDisc, q: CdQuality) => {
    const a = audio.current
    return playableFormat(disc, q, (t) => !a || a.canPlayType(t) !== '', canHls(a))
  }

  const actions = useMemo<CdActions>(() => ({
    insert(disc, opts = {}) {
      const s = e.current
      const a = audio.current
      s.disc = disc
      s.program = null; s.order = null; s.shuffle = false; s.repeat = 'off'
      s.quality = opts.quality ?? 'auto'
      s.format = formatFor(disc, s.quality)
      s.segs = layout(disc, null)
      s.current = null
      s.stalls = []
      s.saved = -1
      const first = disc.tracks.find((t) => t.audio)
      const resume = opts.track == null ? resumeAt(s.segs, disc.positionSec) : null
      let at = resume ?? (first ? startOfDisc(first) : 0)
      if (opts.track != null) {
        const t = audioTrack(disc, opts.track)
        if (t) at = sampleOfLba(s.segs, t.start)
      }
      if (a) { forget(a); a.load() }
      loadAt(at, !!opts.play)
      if (!opts.play) { s.stopped = opts.track == null && resume == null; publish() }
    },
    eject() {
      const s = e.current
      const a = audio.current
      save(0)
      s.gen++
      s.stopped = true
      if (a) { a.pause(); forget(a); a.load() }
      s.disc = null; s.current = null; s.segs = []; s.offset = 0; s.stopped = true
      setNow(null)
    },
    toggle() {
      const s = e.current
      const a = audio.current
      if (!s.disc || !a) return
      if (!a.paused) { a.pause(); return }
      if (!a.src) { loadAt(sample(), true); return }
      s.stopped = false
      a.play().catch(() => publish())
    },
    stop() {
      // As on a real player: back to the start, and the place is forgotten.
      const s = e.current
      const a = audio.current
      if (!s.disc || !a) return
      s.stopped = true // before the pause, which would save the place
      a.pause()
      save(0)
      s.current = null
      s.order = s.program || (s.shuffle ? listOrder() : null)
      s.segs = layout(s.disc, streamTracks())
      const first = s.disc.tracks.find((t) => t.audio)
      const at = s.order ? 0 : first ? startOfDisc(first) : 0
      if (s.format === 'wav') forget(a)
      loadAt(at, false)
      s.stopped = true
      publish()
    },
    next() {
      const s = e.current
      if (!s.disc || !s.current) return
      const list = listOrder()
      const i = list.indexOf(s.current.number)
      const n = list[i + 1] ?? (s.repeat === 'all' || s.repeat === 'one' ? list[0] : null)
      if (n != null) actions.goTrack(n)
    },
    prev() {
      const s = e.current
      if (!s.disc || !s.current) return
      const list = listOrder()
      const i = list.indexOf(s.current.number)
      if (trackPosition() > 3) { actions.goTrack(s.current.number); return }
      // Rewinding off the start finds what is hiding there.
      const before = i > 0 ? list[i - 1] : i === 0 && !s.order && hiddenTrack(s.disc) ? HIDDEN : s.current.number
      actions.goTrack(before)
    },
    nextIndex(dir) {
      const s = e.current
      const t = s.current
      if (!t) return
      const marks = [t.start, ...t.indexes.map((x) => x.lba)]
      const lba = t.start + Math.floor(Math.max(0, trackPosition()) * SECTORS_PER_SEC)
      let pick = dir > 0 ? marks.find((m) => m > lba) : [...marks].reverse().find((m) => m < lba - SECTORS_PER_SEC)
      if (dir < 0 && pick == null) pick = t.start
      if (pick == null) return
      const seg = s.segs.find((x) => x.track.number === t.number)
      if (seg) seekStream(Math.floor(sample() / (lengthOf(s.segs) || 1)) * lengthOf(s.segs) + seg.start + (pick - seg.lba) * SECTOR_SAMPLES)
    },
    seekInTrack(sec) {
      const s = e.current
      if (!s.current) return
      // A slider sends many of these while it moves, and all but the last would each be a new request.
      s.pendingSec = sec
      window.clearTimeout(s.pendingTimer)
      s.pendingTimer = window.setTimeout(() => {
        s.pendingSec = null
        const base = s.current ? startOf(s.current.number) : null
        if (base != null) seekStream(Math.round(base + sec * CD_RATE))
      }, 160)
      publish()
    },
    nudge(sec) {
      const s = e.current
      if (!s.disc) return
      const len = lengthOf(s.segs)
      seekStream(Math.max(0, Math.min(len - 1, sample() + Math.round(sec * CD_RATE))))
    },
    goTrack(n, play) {
      const s = e.current
      const a = audio.current
      if (!s.disc || !a) return
      const t = audioTrack(s.disc, n)
      if (!t) return
      const wasPlaying = play ?? (!a.paused || s.stopped)
      if (s.repeat === 'one') {
        s.current = t
        s.segs = layout(s.disc, [n])
        if (s.format === 'wav') forget(a)
        loadAt(0, wasPlaying)
        return
      }
      const at = startOf(n)
      if (at == null) {
        // Not in this program: it plays from here in disc order.
        s.program = null; s.order = null; s.shuffle = false
        s.segs = layout(s.disc, null)
        s.current = t
        if (s.format === 'wav') forget(a)
        loadAt(sampleOfLba(s.segs, t.start), wasPlaying)
        return
      }
      if (s.format === 'wav' && a.src) {
        s.loadedAt = performance.now()
        a.currentTime = at / CD_RATE
        s.stopped = false
        if (wasPlaying) a.play().catch(() => {})
        publish()
      } else {
        loadAt(at, wasPlaying)
      }
    },
    setRepeat(r) {
      const s = e.current
      if (s.repeat === r) return
      const a = audio.current
      s.repeat = r
      rebuild(!!a && !a.paused)
    },
    setShuffle(on) {
      const s = e.current
      if (!s.disc) return
      const a = audio.current
      s.shuffle = on
      const all = s.disc.tracks.filter((t) => t.audio).map((t) => t.number)
      s.order = on ? shuffled(s.program || all, s.current?.number) : s.program
      rebuild(!!a && !a.paused)
    },
    setProgram(p) {
      const s = e.current
      if (!s.disc) return
      const a = audio.current
      s.program = p && p.length ? p : null
      s.shuffle = false
      s.order = s.program
      rebuild(!!a && !a.paused)
    },
    setQuality(q) {
      const s = e.current
      if (!s.disc) return
      const a = audio.current
      s.quality = q
      // Kept for the person by the module (settings.json), in place of the browser's storage.
      host.saveSettings({ quality: q }).catch(() => {})
      const f = formatFor(s.disc, q)
      if (f === s.format) { publish(); return }
      s.format = f
      rebuild(!!a && !a.paused)
    },
    refresh(disc) {
      const s = e.current
      if (s.disc?.id !== disc.id) return
      s.disc = disc
      s.current = null
      s.segs = layout(disc, streamTracks())
      publish()
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }), [audio, publish])

  // The element's own events.
  useEffect(() => {
    const a = audio.current
    if (!a) return
    const onTime = () => {
      if (!a.paused && performance.now() - e.current.savedAt > SAVE_EVERY) savePlace()
      publish(true)
    }
    const onPlay = () => { e.current.stopped = false; e.current.savedAt = performance.now(); setPlaying(true); publish() }
    const onPause = () => { savePlace(); setPlaying(false); publish() }
    const onEnded = () => {
      const s = e.current
      setPlaying(false)
      // A stream let go of (paused for a long time, or a network that went away) reads as ended too.
      // If there is more disc, carry on from here.
      const total = lengthOf(s.segs) * s.loops
      if (s.disc && sample() < total - CD_RATE && s.reloads < 5) {
        s.reloads++
        s.urls.clear()
        loadAt(sample(), true)
        return
      }
      s.reloads = 0
      if (s.repeat !== 'off' && s.disc) {
        if (s.format === 'wav') forget(a)
        s.segs = layout(s.disc, streamTracks())
        loadAt(0, true)
        return
      }
      actions.stop()
      save(0, true)
    }
    const onLeave = () => savePlace()
    // Keeps stalling: a connection too slow for lossless. Fall back rather than stutter.
    const onWaiting = () => {
      const s = e.current
      if (!s.disc || s.quality !== 'auto' || s.format === 'aac' || !s.disc.formats.includes('aac') || !canHls(a)) { publish(); return }
      const t = performance.now()
      // Waiting after a seek is only a seek, however many of them someone makes.
      if (t - s.loadedAt < 2500 || a.seeking) return
      s.stalls = s.stalls.filter((x) => t - x < 30000)
      s.stalls.push(t)
      if (s.stalls.length >= 3) {
        s.stalls = []
        s.format = 'aac'
        host.toast('This connection is slow, so the disc has switched to compressed audio')
        rebuild(true)
      }
      publish()
    }
    // A format the browser turns out not to play after all: the next one down. A network error asks
    // for a new address, as the old one may have run out.
    const onError = () => {
      const s = e.current
      if (!s.disc || !a.src) return
      if (a.error?.code === MediaError.MEDIA_ERR_NETWORK && s.reloads < 5) {
        s.reloads++
        s.urls.clear()
        loadAt(sample(), !a.paused)
        return
      }
      const order: CdFormat[] = ['flac', 'wav', 'aac']
      const nextFormat = order.slice(order.indexOf(s.format) + 1).find((f) => s.disc!.formats.includes(f) && (f !== 'aac' || canHls(a)))
      if (nextFormat && a.error?.code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED) {
        s.format = nextFormat
        rebuild(true)
        return
      }
      host.toast('This disc can’t be played just now')
      publish()
    }
    const onCanPlay = () => publish()
    a.addEventListener('timeupdate', onTime)
    a.addEventListener('play', onPlay)
    a.addEventListener('pause', onPause)
    a.addEventListener('ended', onEnded)
    a.addEventListener('waiting', onWaiting)
    a.addEventListener('error', onError)
    a.addEventListener('canplay', onCanPlay)
    window.addEventListener('pagehide', onLeave)
    return () => {
      a.removeEventListener('timeupdate', onTime)
      a.removeEventListener('play', onPlay)
      a.removeEventListener('pause', onPause)
      a.removeEventListener('ended', onEnded)
      a.removeEventListener('waiting', onWaiting)
      a.removeEventListener('error', onError)
      a.removeEventListener('canplay', onCanPlay)
      window.removeEventListener('pagehide', onLeave)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [audio, publish, actions])

  // The system's own media keys, a headset's buttons and a lock screen reach whatever is playing
  // through the media session, not as key presses.
  const track = now?.track ?? null
  useEffect(() => {
    const m = navigator.mediaSession
    if (!m) return
    const does: [MediaSessionAction, () => void][] = [
      ['play', () => { if (audio.current?.paused) actions.toggle() }],
      ['pause', () => { if (!audio.current?.paused) actions.toggle() }],
      ['stop', actions.stop],
      ['previoustrack', actions.prev],
      ['nexttrack', actions.next],
      ['seekbackward', () => actions.nudge(-10)],
      ['seekforward', () => actions.nudge(10)],
    ]
    const set = (on: boolean) => {
      for (const [name, f] of does) {
        try { m.setActionHandler(name, on ? f : null) } catch { /* this browser hasn't that one */ }
      }
    }
    set(!!now)
    return () => set(false)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [!!now, actions, audio])
  useEffect(() => {
    const m = navigator.mediaSession
    if (!m || typeof MediaMetadata === 'undefined') return
    m.metadata = now && track ? new MediaMetadata({ title: track.title, artist: track.artist || now.disc.artist, album: now.disc.title }) : null
    m.playbackState = !now || now.stopped ? 'none' : playing ? 'playing' : 'paused'
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [now?.disc, track?.number, track?.title, now?.stopped, playing])

  return { now, actions, playing, error }
}
