// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The view bridge as the player uses it: the one file that talks to the app. The view holds no token
// and reaches nothing itself; every call is one of the module's own routes (api.json), made by the
// host as the person looking.
import type { CdDisc, Id } from './engine.ts'
import type { CdQuality } from './engine.ts'
import { connect } from './witty.js'

type Args = { path?: Record<string, string>; query?: Record<string, string>; body?: unknown }

/** The parts of the bridge (sdk/ts/bridge.js) the player uses. */
export type Bridge = {
  hello: { person: { name?: string; admin: boolean }; theme?: unknown; device?: string }
  params: Record<string, unknown>
  call: (operation: string, args?: Args) => Promise<unknown>
  image: (item: string, opts?: { kind?: string; width?: number }) => Promise<{ url: string }>
  navigate: (to: Record<string, string>) => Promise<unknown>
  play: (item: string, position?: number) => Promise<unknown>
  notify: (text: string, tone?: string) => Promise<unknown>
  close: (result?: unknown) => Promise<unknown>
  on: (name: string, f: (p: unknown) => void) => () => void
  /** A signed address, good for about ten minutes, for one of the module's own GET routes. */
  media: (operation: string, args?: { path?: Record<string, string>; query?: Record<string, string> }) => Promise<string>
}

export type Settings = { quality: CdQuality; insertEffect: boolean; insertSound: boolean }
export const DEFAULT_SETTINGS: Settings = { quality: 'auto', insertEffect: true, insertSound: true }

export type Match = {
  releaseId: string; title: string; artist: string; date?: string; country?: string; barcode?: string; label?: string
  disc: number; discs: number; exact: boolean; hasCover: boolean; tracks: { number: number; title: string; artist?: string }[]; url: string; group?: string
}

/** What the player asks of the app and the module. */
export type Host = {
  admin: boolean
  /** A television: a remote and no keyboard, so no key hints. */
  tv: boolean
  params: { item: string; play: boolean; track?: number }
  disc: (id: Id) => Promise<CdDisc>
  /** The address of the disc's stream for the audio element: lossless, from the stream route. */
  stream: (id: Id, query: Record<string, string>) => Promise<string>
  /** An HLS address of compressed audio the host makes from the stream route. */
  compressed: (id: Id, o: { tracks?: number[]; loops?: number; start?: number }) => Promise<string>
  /** CD+G packets, 96 bytes a sector. */
  graphics: (id: Id, from: number, sectors: number) => Promise<Uint8Array>
  matches: (id: Id) => Promise<Match[]>
  identify: (id: Id, releaseId: string) => Promise<CdDisc>
  cover: (id: Id, release: string) => Promise<string>
  poster: (id: Id) => Promise<string>
  settings: () => Promise<Settings>
  saveSettings: (values: Partial<Settings>) => Promise<void>
  /** Keeps where the person has got to on the disc, as discPlace has it; 0 forgets it. */
  savePosition: (id: Id, positionSec: number, done?: boolean) => Promise<void>
  toast: (text: string) => void
  library: (id: Id) => Promise<void>
  playInApp: (id: Id, positionSec: number) => Promise<void>
}

const s = (id: Id) => String(id)

function decode(b64: string): Uint8Array {
  const bin = atob(b64)
  const out = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return out
}

export function hostOf(b: Bridge): Host {
  const p = b.params ?? {}
  const track = p.track != null && p.track !== '' ? Number(p.track) : undefined
  return {
    admin: !!b.hello.person?.admin,
    tv: b.hello.device === 'tv',
    params: { item: String(p.item ?? ''), play: String(p.play ?? '') === '1', track: Number.isFinite(track) ? track : undefined },
    disc: async (id) => (await b.call('getCd', { path: { id: s(id) } })) as CdDisc,
    // extends.players' stream: the host fills only a parameter named item.
    stream: (id, query) => b.media('cdStream', { path: { item: s(id) }, query }),
    compressed: async (id, o) => ((await b.call('cdCompressed', { path: { id: s(id) }, body: o })) as { url: string }).url,
    graphics: async (id, from, sectors) => {
      const r = (await b.call('cdGraphics', { path: { id: s(id) }, query: { from: String(from), sectors: String(sectors), encoding: 'base64' } })) as { data?: string }
      return decode(r.data ?? '')
    },
    matches: async (id) => ((await b.call('cdMatches', { path: { id: s(id) } })) as { matches?: Match[] }).matches ?? [],
    identify: async (id, releaseId) => (await b.call('identifyCd', { path: { id: s(id) }, body: { releaseId } })) as CdDisc,
    // A cover is an address from witty.media too: the view's img-src allows those.
    cover: (id, release) => b.media('cdCover', { path: { id: s(id) }, query: { release } }),
    poster: async (id) => (await b.image(s(id), { kind: 'poster', width: 600 })).url,
    settings: async () => {
      const r = (await b.call('getMySettings')) as { values?: Partial<Settings> }
      return { ...DEFAULT_SETTINGS, ...(r?.values ?? {}) }
    },
    saveSettings: async (values) => { await b.call('putMySettings', { body: { values } }) },
    savePosition: async (id, positionSec, done) => {
      await b.call('saveCdPosition', { path: { id: s(id) }, body: { positionSec: Math.max(0, positionSec), ...(done && { done }) } })
    },
    toast: (text) => { b.notify(text).catch(() => {}) },
    library: async (id) => { await b.navigate({ library: s(id) }) },
    playInApp: async (id, positionSec) => { await b.play(s(id), Math.max(0, positionSec)) },
  }
}

/** Puts the host's look on the page: the mode, and every token it gives as a custom property. */
export function applyTheme(theme: unknown) {
  const t = theme as { mode?: string; tokens?: Record<string, string | number> } | null
  const root = document.documentElement
  if (t?.mode === 'light' || t?.mode === 'dark') root.dataset.mode = t.mode
  for (const [k, v] of Object.entries(t?.tokens ?? {})) {
    if (/^(--)?[a-z0-9-]{1,40}$/.test(k)) root.style.setProperty(k.startsWith('--') ? k : '--' + k, String(v))
  }
}

/** Connects to the app. */
export async function connectHost(): Promise<{ host: Host; theme: unknown; onTheme: (f: (t: unknown) => void) => void }> {
  const witty = (await connect()) as unknown as Bridge
  return { host: hostOf(witty), theme: witty.hello.theme, onTheme: (f) => { witty.on('theme.changed', f) } }
}
