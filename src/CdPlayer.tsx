// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The CD player (the view "player"): a panel with the disc, the display, the list of tracks and the
// keys. The disc goes in with a short animation and spins on the stage. It looks the same in every
// app: the view brings its own look (player.css), and takes only the mode and tokens the app gives.
//
// Left out of the old web app's page, with why:
//  - the visualizer (V) and Play On: they are the app's own player's, which a view's frame can't
//    reach; the view hands the disc to that player (Play on another device, or by leaving the view);
//  - the drive's insert sound: the view never makes a sound of its own, so insertSound only says
//    whether the app's own player would;
//  - saving the place on the disc: the Host API has no call for a person's progress.
import { useCallback, useEffect, useRef, useState, type CSSProperties, type RefObject } from 'react'
import {
  SECTORS_PER_SEC, announcement, clock, discPlace, displayTitle, generatedArt, identifyLabel, keyAction, nextRepeat, nextTimeMode, offersCompressed,
  programAdd, programRemove, repeatLabel, repeatText, spoken, timeDisplay, two,
  type CdDisc, type CdQuality, type TimeMode,
} from './engine.ts'
import { DEFAULT_SETTINGS, type Host, type Match, type Settings } from './host.ts'
import { canHls, useCdEngine, type CdActions, type CdNow } from './player.ts'
import { CdGraphics } from './CdGraphics.tsx'
import { IconClose, IconDevices, IconDisc, IconEject, IconFf, IconInfo, IconNext, IconPause, IconPlay, IconPlus, IconPrev, IconRew, IconSearch, IconStop, IconTrash } from './icons.tsx'

const prefersReduced = () => !!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches

// Two level bars, taken from what the audio element is playing. Nothing is wired through it (the
// music must carry on if this stops), and it runs only while on screen.
function useLevels(el: HTMLAudioElement | null, on: boolean, left: RefObject<HTMLElement | null>, right: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const capture = (el as (HTMLAudioElement & { captureStream?: () => MediaStream }) | null)?.captureStream
    const AC = window.AudioContext
    if (!el || !on || !capture || !AC || prefersReduced() || (navigator.hardwareConcurrency || 4) <= 2) return
    let ctx: AudioContext | null = null
    let raf = 0, last = 0, source: MediaStreamAudioSourceNode | null = null
    let la: AnalyserNode, ra: AnalyserNode, split: ChannelSplitterNode
    const buf = new Float32Array(256)
    const connect = () => {
      try {
        if (!ctx) {
          ctx = new AC()
          split = ctx.createChannelSplitter(2)
          la = ctx.createAnalyser(); ra = ctx.createAnalyser()
          la.fftSize = ra.fftSize = 256
          split.connect(la, 0); split.connect(ra, 1)
        }
        source?.disconnect()
        const stream = capture.call(el)
        if (!stream.getAudioTracks().length) return
        source = ctx.createMediaStreamSource(stream)
        source.connect(split)
        ctx.resume().catch(() => {})
      } catch { /* no meter, then: the music is unaffected */ }
    }
    const level = (an: AnalyserNode) => {
      an.getFloatTimeDomainData(buf)
      let peak = 0
      for (let i = 0; i < buf.length; i++) { const v = Math.abs(buf[i]); if (v > peak) peak = v }
      return peak
    }
    const tick = (t: number) => {
      raf = requestAnimationFrame(tick)
      if (t - last < 66 || !ctx) return // about 15 a second is plenty for a bar
      last = t
      if (left.current) left.current.style.transform = `scaleX(${Math.min(1, level(la) * 1.15).toFixed(3)})`
      if (right.current) right.current.style.transform = `scaleX(${Math.min(1, level(ra) * 1.15).toFixed(3)})`
    }
    el.addEventListener('playing', connect)
    if (!el.paused) connect()
    raf = requestAnimationFrame(tick)
    return () => {
      cancelAnimationFrame(raf)
      el.removeEventListener('playing', connect)
      source?.disconnect()
      ctx?.close().catch(() => {})
      if (left.current) left.current.style.transform = 'scaleX(0)'
      if (right.current) right.current.style.transform = 'scaleX(0)'
    }
  }, [el, on]) // eslint-disable-line react-hooks/exhaustive-deps
}

function useVisible() {
  const [visible, setVisible] = useState(!document.hidden)
  useEffect(() => {
    const f = () => setVisible(!document.hidden)
    document.addEventListener('visibilitychange', f)
    return () => document.removeEventListener('visibilitychange', f)
  }, [])
  return visible
}

function Spinner() {
  return <div className="cdp-spinner" role="status" aria-label="Loading"><span /></div>
}

function EmptyState({ title, text, action }: { title: string; text: string; action?: React.ReactNode }) {
  return (
    <div className="cdp-empty">
      <IconDisc />
      <h1>{title}</h1>
      <p>{text}</p>
      {action && <div className="cdp-actions">{action}</div>}
    </div>
  )
}

export function CdPlayer({ host }: { host: Host }) {
  const discId = host.params.item
  const audioRef = useRef<HTMLAudioElement>(null)
  const [audioEl, setAudioEl] = useState<HTMLAudioElement | null>(null)
  const { now, actions, playing, error } = useCdEngine(host, audioRef)
  const [disc, setDisc] = useState<CdDisc | null>(null)
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS)
  const [art, setArt] = useState('')
  const [err, setErr] = useState('')
  const [phase, setPhase] = useState<'loading' | 'confirm' | 'inserting' | 'ready'>('loading')
  const [timeMode, setTimeMode] = useState<TimeMode>('elapsed')
  const [editing, setEditing] = useState(false)
  const [details, setDetails] = useState(false)
  const [identify, setIdentify] = useState(false)
  const [showGraphics, setShowGraphics] = useState(true)
  const [ejecting, setEjecting] = useState(false)
  const playKey = useRef<HTMLButtonElement>(null)
  const meterL = useRef<HTMLElement>(null)
  const meterR = useRef<HTMLElement>(null)
  const visible = useVisible()
  const mine = now && String(now.disc.id) === String(discId) ? now : null
  const autoPlay = host.params.play
  const startTrack = host.params.track
  const keyHint = (label: string, key: string) => (host.tv ? label : `${label} (${key})`)

  useEffect(() => { setAudioEl(audioRef.current) }, [])

  const begin = useCallback((d: CdDisc, s: Settings) => {
    actions.insert(d, { play: autoPlay || startTrack != null, track: startTrack, quality: s.quality })
    setPhase('ready')
  }, [actions, autoPlay, startTrack])

  useEffect(() => {
    let live = true
    setErr('')
    if (!discId) { setErr('No disc was given to play.'); return }
    Promise.all([host.disc(discId), host.settings().catch(() => DEFAULT_SETTINGS)]).then(([d, s]) => {
      if (!live) return
      setDisc(d)
      setSettings(s)
      // The library's own picture, else the cover of the album the disc was found to be.
      const found = () => (d.hasCover && d.releaseId ? host.cover(d.id, d.releaseId) : Promise.reject(new Error('no cover')))
      host.poster(d.id).catch(found).then((u) => { if (live) setArt(u) }, () => {})
      if (d.problem) setPhase('confirm')
      else if (d.insertEffect && s.insertEffect && !prefersReduced()) setPhase('inserting')
      else begin(d, s)
    }).catch((e: unknown) => { if (live) setErr(e instanceof Error ? e.message : 'This disc can’t be read.') })
    return () => { live = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [discId])

  useEffect(() => { if (phase === 'ready') playKey.current?.focus({ preventScroll: true }) }, [phase])

  // Leaving the view while the disc plays hands it to the app's own player (extends.players' stream),
  // at the same place on the disc, so it plays on in the bar along the bottom (CD-051).
  const handOver = useRef<() => void>(() => {})
  handOver.current = () => {
    if (!mine || !playing || mine.stopped) return
    host.playInApp(mine.disc.id, discPlace(mine.disc, mine.track, mine.trackSec)).catch(() => {})
    audioRef.current?.pause()
  }
  useEffect(() => {
    const f = () => handOver.current()
    window.addEventListener('pagehide', f)
    return () => window.removeEventListener('pagehide', f)
  }, [])
  useLevels(audioEl, phase === 'ready' && visible && playing && !!mine, meterL, meterR)

  const eject = () => {
    if (ejecting || !disc) return
    setEjecting(true)
    setTimeout(() => {
      actions.eject()
      host.library(disc.libraryId).catch(() => {})
    }, prefersReduced() ? 0 : 420)
  }

  // Keys. Arrows stay with spatial navigation, so a remote can move round the deck.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement
      if ((t?.tagName === 'INPUT' && (t as HTMLInputElement).type !== 'range') || t?.tagName === 'TEXTAREA' || t?.tagName === 'SELECT') return
      if (document.querySelector('[role=dialog]') || e.ctrlKey || e.metaKey || e.altKey) return
      if (!mine) return
      const name = keyAction(e.key)
      if (!name) return
      // Space on a button presses that button.
      if (e.key === ' ' && t?.tagName === 'BUTTON' && t !== playKey.current) return
      e.preventDefault()
      const run: Record<typeof name, () => void> = {
        toggle: actions.toggle, back10: () => actions.nudge(-10), forward10: () => actions.nudge(10),
        next: actions.next, prev: actions.prev, stop: actions.stop, eject,
        repeat: () => actions.setRepeat(nextRepeat(mine.repeat)), shuffle: () => actions.setShuffle(!mine.shuffle),
      }
      run[name]()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const audio = <audio ref={audioRef} preload="auto" className="cdp-audio" />

  if (err) return <div className="cdp-page">{audio}<EmptyState title="This disc can’t be played" text={err} action={<button className="btn" onClick={() => host.library(disc?.libraryId ?? '').catch(() => {})}>Back</button>} /></div>
  if (!disc) return <div className="cdp-page">{audio}<Spinner /></div>

  const label: CSSProperties = art ? { backgroundImage: `url(${art})` } : { backgroundImage: generatedArt(disc.discId) }
  const audioTracks = disc.tracks.filter((t) => t.audio)
  const spinning = !!mine && playing && visible && !ejecting
  const canCompress = offersCompressed(disc, canHls(audioEl))

  if (phase === 'confirm') {
    return (
      <div className="cdp-page">
        {audio}
        <EmptyState title={disc.title}
          text={disc.warnings.find((w) => w.code === disc.problem)?.message || 'This disc may not sound like music.'}
          action={<><button className="btn primary" onClick={() => begin(disc, settings)}>Play it anyway</button> <button className="btn ghost" onClick={() => host.library(disc.libraryId).catch(() => {})}>Back</button></>} />
      </div>
    )
  }

  return (
    <div className="cdp-page">
      {audio}
      {phase === 'inserting' && (
        <div className="cdp-insert" role="img" aria-label={`Putting in ${disc.title}`}>
          <div className="cdp-insert-disc" style={label} onAnimationEnd={() => begin(disc, settings)}><span>CD</span></div>
        </div>
      )}
      {/* While the disc goes in, the page behind it can't be reached by keys or a screen reader. */}
      <div inert={phase === 'inserting' || undefined}>
      <section className={'cdw' + (ejecting ? ' ejecting' : '')} aria-label="CD player">
        <header className="cdw-title">
          <span className={'cdp-led' + (mine && playing ? ' on' : '')} aria-hidden="true" />
          <span className="cdw-brand" aria-hidden="true">Witty<b>CD</b></span>
          <span className="cdw-now" aria-hidden="true">{mine?.track && !mine.stopped ? `${playing ? 'Now playing' : 'Paused'}: ${mine.track.title}` : disc.title}</span>
        </header>
        {error && <div className="cdp-note error" role="alert">{error}</div>}
        <div className="cdw-body">
          <div className="cdw-main">
            <div className="cdw-stage">
              <div className="cdp-lid">
                <div className="cdp-well">
                  <div className="cdp-plane">
                    <div className={'cdp-disc' + (spinning ? ' spin' : '')}>
                      <div className="cdp-label" style={label}>{!art && <span>{disc.title}</span>}</div>
                      <div className="cdp-hole" />
                    </div>
                  </div>
                </div>
              </div>
              {disc.hasGraphics && showGraphics && mine && <CdGraphics host={host} disc={disc} now={mine} el={audioEl} />}
            </div>
            <Display disc={disc} now={mine} playing={playing} timeMode={timeMode} cycleTime={() => setTimeMode(nextTimeMode(timeMode))} meterL={meterL} meterR={meterR} />
          </div>
          <aside className="cdw-side" aria-label="Disc">
            <header className="cdp-head">
              <div className="cdw-cover" style={art ? undefined : label}>{art ? <img src={art} alt="" /> : <IconDisc />}</div>
              <div className="cdw-head-text">
                <h1>{disc.title}</h1>
                <p className="cdp-artist">{[disc.artist, disc.year].filter(Boolean).join(' · ')}</p>
                <p className="cdp-sum">{audioTracks.length} {audioTracks.length === 1 ? 'track' : 'tracks'} · {runtime(disc.durationSec)}</p>
              </div>
            </header>
            <div className="cdp-actions">
              <button className="btn ghost sm" onClick={() => setDetails(!details)} aria-expanded={details}><IconInfo /> About this disc</button>
              {/* The app's own player has Play On; this hands the disc to it, at the place it is. */}
              <button className="btn ghost sm" onClick={() => { host.playInApp(disc.id, mine ? discPlace(disc, mine.track, mine.trackSec) : 0).catch(() => {}); audioRef.current?.pause() }} title="Opens the disc in the app’s own player, which can send it to another device"><IconDevices /> Play on another device</button>
              {host.admin && <button className={'btn sm ' + (disc.lookup === 'ask' ? 'primary' : 'ghost')} onClick={() => setIdentify(true)}><IconSearch /> {identifyLabel(disc)}</button>}
            </div>
            {disc.warnings.filter((w) => w.code !== 'data-track' && w.code !== 'no-sheet').map((w) => <div key={w.code} className="cdp-note" role="note">{w.message}</div>)}
            {details && <Details disc={disc} now={mine} actions={actions} canCompress={canCompress} />}
            {editing && <ProgramBar program={mine?.program || null} disc={disc} onChange={actions.setProgram} onDone={() => setEditing(false)} />}
            <div className="cdw-list">
              <div className="cdw-list-head" aria-hidden="true"><span>#</span><span>Title</span><span>Length</span></div>
              <TrackRows disc={disc} now={mine} playing={playing} editing={editing}
                onPlay={(n) => { if (mine) actions.goTrack(n, true) }}
                onAdd={(n) => actions.setProgram(programAdd(mine?.program || null, n))}
                onHidden={() => actions.goHidden()} />
            </div>
          </aside>
        </div>
        <footer className="cdw-bar">
          {mine && mine.track ? (
            <input className="range cdp-seek" type="range" min={0} max={Math.max(1, Math.floor(mine.trackLen))} step={1} value={Math.max(0, Math.min(mine.trackSec, mine.trackLen))}
              style={{ '--pct': (mine.trackLen > 0 ? Math.max(0, Math.min(100, (mine.trackSec / mine.trackLen) * 100)) : 0) + '%' } as CSSProperties}
              aria-label="Position in this track" aria-valuetext={spoken(mine.trackSec)} onChange={(e) => actions.seekInTrack(Number(e.target.value))} />
          ) : <div className="cdp-seek-empty" />}
          <div className="cdw-controls">
            <div className="cdw-side-keys" role="group" aria-label="Disc">
              <button className="cdp-key small" onClick={eject} aria-label="Eject" title={keyHint('Eject', 'E')} aria-keyshortcuts="e"><IconEject /></button>
              <button className="cdp-key small" onClick={actions.stop} disabled={!mine || mine.stopped} aria-label="Stop" title={keyHint('Stop: back to the start of the disc', 'S')} aria-keyshortcuts="s"><IconStop /></button>
            </div>
            <div className="cdp-keys" role="group" aria-label="Transport">
              <button className="cdp-key" onClick={actions.prev} disabled={!mine} aria-label="Previous track" title={keyHint('Previous track', 'P')} aria-keyshortcuts="p"><IconPrev /></button>
              <button className="cdp-key" onClick={() => actions.nudge(-10)} disabled={!mine} aria-label="Back 10 seconds" title={keyHint('Back 10 seconds', 'J')} aria-keyshortcuts="j"><IconRew /></button>
              <button ref={playKey} className="cdp-key play" onClick={actions.toggle} disabled={!mine} aria-label={playing && mine ? 'Pause' : 'Play'} title={keyHint('Play or pause', 'Space')} aria-keyshortcuts="Space">{playing && mine ? <IconPause /> : <IconPlay />}</button>
              <button className="cdp-key" onClick={() => actions.nudge(10)} disabled={!mine} aria-label="Forward 10 seconds" title={keyHint('Forward 10 seconds', 'L')} aria-keyshortcuts="l"><IconFf /></button>
              <button className="cdp-key" onClick={actions.next} disabled={!mine} aria-label="Next track" title={keyHint('Next track', 'N')} aria-keyshortcuts="n"><IconNext /></button>
            </div>
            <div className="cdp-modes" role="group" aria-label="Play order and picture">
              <button className={'cdp-mode' + (mine && mine.repeat !== 'off' ? ' on' : '')} disabled={!mine} aria-label={repeatLabel(mine?.repeat ?? 'off')} title={keyHint('Repeat', 'R')}
                onClick={() => mine && actions.setRepeat(nextRepeat(mine.repeat))}>{repeatText(mine?.repeat ?? 'off')}</button>
              <button className={'cdp-mode' + (mine?.shuffle ? ' on' : '')} disabled={!mine} aria-pressed={!!mine?.shuffle} title={keyHint('Shuffle', 'H')} onClick={() => mine && actions.setShuffle(!mine.shuffle)}>Shuffle</button>
              <button className={'cdp-mode' + (editing || mine?.program ? ' on' : '')} disabled={!mine} aria-pressed={editing} title="Choose your own order" onClick={() => setEditing(!editing)}>Program</button>
              {mine?.track && mine.track.indexes.length > 0 && <>
                <button className="cdp-mode" onClick={() => actions.nextIndex(-1)} aria-label="Previous index">Index −</button>
                <button className="cdp-mode" onClick={() => actions.nextIndex(1)} aria-label="Next index">Index +</button>
              </>}
              {disc.hasGraphics && <button className={'cdp-mode' + (showGraphics ? ' on' : '')} aria-pressed={showGraphics} onClick={() => setShowGraphics(!showGraphics)}>Pictures</button>}
            </div>
          </div>
        </footer>
      </section>
      {disc.attribution && <p className="muted cdp-credit">{disc.attribution}{disc.releaseId && <> See this release on MusicBrainz: {disc.releaseId}.</>}</p>}
      {!host.tv && <p className="muted cdp-keyhelp"><kbd>Space</kbd> play or pause, <kbd>N</kbd>/<kbd>P</kbd> next or previous, <kbd>J</kbd>/<kbd>L</kbd> back or forward 10 seconds, <kbd>S</kbd> stop, <kbd>R</kbd> repeat, <kbd>H</kbd> shuffle, <kbd>E</kbd> eject.</p>}
      <p className="muted cdp-legal">Names and pictures of albums belong to their owners, and are shown to tell discs apart.</p>
      </div>
      {identify && <IdentifyDialog host={host} disc={disc} onClose={() => setIdentify(false)} onApplied={(d) => { setDisc(d); actions.refresh(d); setIdentify(false) }} />}
    </div>
  )
}

function runtime(sec: number) {
  const m = Math.round(sec / 60)
  return m >= 60 ? `${Math.floor(m / 60)} hr ${m % 60} min` : `${m} min`
}

function Display({ disc, now, playing, timeMode, cycleTime, meterL, meterR }: { disc: CdDisc; now: CdNow | null; playing: boolean; timeMode: TimeMode; cycleTime: () => void; meterL: RefObject<HTMLElement | null>; meterR: RefObject<HTMLElement | null> }) {
  const tracks = disc.tracks.filter((t) => t.audio)
  const idle = !now || now.stopped
  const t = now?.track ?? null
  const time = timeDisplay(disc.durationSec, now, idle, timeMode)
  const trackNum = idle ? two(tracks.length) : t ? two(t.number) : '--'
  const flag = (on: unknown, text: string) => <span className={on ? 'on' : ''}>{text}</span>
  const mark = (n: number) => (now?.order ? now.order.includes(n) : true)
  return (
    <div className="cdp-display">
      <div className="cdp-lcd">
        <div className="d-cell"><small>{idle ? 'TRACKS' : 'TRACK'}</small><b aria-hidden="true">{trackNum}</b></div>
        <div className="d-cell"><small>INDEX</small><b aria-hidden="true">{idle || !now ? '--' : two(now.index)}</b></div>
        <button className="d-cell d-time" onClick={cycleTime} aria-label={`Time: ${time.label.toLowerCase()} ${spoken(time.spokenSec)}. Change what it shows.`} title="Change what the time shows">
          <small>{time.label}</small><b>{time.value}</b>
        </button>
        <div className="d-title" title={t?.title || disc.title}><span>{displayTitle(disc.title, !!now, idle, t)}</span></div>
        <div className="d-cal" aria-hidden="true">
          {tracks.slice(0, 24).map((x) => <i key={x.number} className={(x.number === t?.number && !idle ? 'cur ' : '') + (mark(x.number) ? '' : 'off')}>{x.number}</i>)}
          {tracks.length > 24 && <i>+</i>}
        </div>
        <div className="d-flags" aria-hidden="true">
          {flag(playing && !idle, '▶')}
          {flag(now?.repeat === 'all', 'RPT')}
          {flag(now?.repeat === 'one', 'RPT 1')}
          {flag(now?.shuffle, 'SHUF')}
          {flag(now?.program, 'PROG')}
          {flag(t?.preEmphasis, 'PRE')}
          {flag(now?.format === 'flac' || now?.format === 'wav', 'LOSSLESS')}
          {flag(now?.format === 'aac', 'AAC')}
        </div>
        <div className="d-meter" aria-hidden="true">
          <span>L</span><div><i ref={meterL as RefObject<HTMLElement>} /></div>
          <span>R</span><div><i ref={meterR as RefObject<HTMLElement>} /></div>
        </div>
      </div>
      <div className="sr-only" role="status" aria-live="polite">{announcement(t, idle)}</div>
    </div>
  )
}

function TrackRows({ disc, now, playing, editing, onPlay, onAdd, onHidden }: { disc: CdDisc; now: CdNow | null; playing: boolean; editing: boolean; onPlay: (n: number) => void; onAdd: (n: number) => void; onHidden: () => void }) {
  const first = disc.tracks.find((t) => t.audio)
  return (
    <ol className="cdp-tracks">
      {disc.hiddenTrack && first && (
        <li>
          <button className="cdp-row" onClick={onHidden} disabled={!now}>
            <span className="n">00</span>
            <span className="t"><b>Hidden track</b><small>Before track 1, where most players never look</small></span>
            <span className="d">{clock((first.start - first.pregap) / SECTORS_PER_SEC)}</span>
          </button>
        </li>
      )}
      {disc.tracks.map((t) => {
        const on = now?.track?.number === t.number && !now.stopped
        const pos = now?.order ? now.order.indexOf(t.number) : -1
        return (
          <li key={t.number} className={on ? 'on' : ''}>
            <button className="cdp-row" onClick={() => t.audio && onPlay(t.number)} disabled={!t.audio || !now} aria-current={on ? 'true' : undefined}>
              <span className="n">{on && playing ? <i className="cdp-eq" aria-hidden="true"><b /><b /><b /></i> : two(t.number)}</span>
              <span className="t"><b>{t.title}</b>{t.artist && <small>{t.artist}</small>}{!t.audio && <small>Not played: this is the disc’s data</small>}</span>
              {pos >= 0 && <span className="p" title="Place in the order">{pos + 1}</span>}
              {t.preEmphasis && <span className="p" title="This track has pre-emphasis, which is being corrected">PRE</span>}
              <span className="d">{t.audio ? clock((t.end - t.start) / SECTORS_PER_SEC) : ''}</span>
            </button>
            {editing && t.audio && <button className="ibtn cdp-add" onClick={() => onAdd(t.number)} aria-label={`Add ${t.title} to the program`}><IconPlus /></button>}
          </li>
        )
      })}
    </ol>
  )
}

function ProgramBar({ program, disc, onChange, onDone }: { program: number[] | null; disc: CdDisc; onChange: (p: number[] | null) => void; onDone: () => void }) {
  const name = (n: number) => disc.tracks.find((t) => t.number === n)?.title || `Track ${n}`
  return (
    <div className="cdp-program" role="group" aria-label="Program">
      <p className="muted">{program?.length ? 'Plays in this order, without gaps between neighbouring tracks of the disc.' : 'Add tracks with the plus buttons below to choose your own order.'}</p>
      {!!program?.length && <ol>{program.map((n, i) => <li key={i}><span>{two(n)} {name(n)}</span><button className="ibtn" onClick={() => onChange(programRemove(program, i))} aria-label={`Remove ${name(n)} from the program`}><IconClose /></button></li>)}</ol>}
      <div className="cdp-actions">
        <button className="btn ghost sm" onClick={() => onChange(null)} disabled={!program?.length}><IconTrash /> Clear</button>
        <button className="btn sm" onClick={onDone}>Done</button>
      </div>
    </div>
  )
}

function Details({ disc, now, actions, canCompress }: { disc: CdDisc; now: CdNow | null; actions: CdActions; canCompress: boolean }) {
  const facts: [string, string][] = [
    ['Image', `${disc.format.toUpperCase()}${disc.sizeBytes ? `, ${(disc.sizeBytes / 1048576).toFixed(0)} MB` : ''}`],
    ['Length', `${clock(disc.durationSec)} (${(disc.samples * 4 / 1048576).toFixed(0)} MB of CD audio)`],
    ['Sessions', String(disc.sessions)],
    ['Disc ID', disc.discId],
    ...(disc.cddbId ? [['CDDB ID', disc.cddbId] as [string, string]] : []),
    ['Names from', ({ musicbrainz: 'MusicBrainz', sheet: 'the disc’s own text', sidecar: 'a saved file beside the image', file: 'the file’s name' } as Record<string, string>)[disc.source || 'file'] || disc.source || ''],
    ['Now sending', now ? { flac: 'FLAC: lossless', wav: 'WAV: lossless, uncompressed', aac: 'AAC: compressed' }[now.format] : '—'],
  ]
  return (
    <div className="cdp-details">
      <dl>{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      {now && (
        <label className="cdp-q">Sound quality{' '}
          <select className="select sm" value={now.quality} onChange={(e) => actions.setQuality(e.target.value as CdQuality)}>
            <option value="auto">Automatic: lossless, compressed if the connection struggles</option>
            <option value="lossless">Always lossless</option>
            {canCompress && <option value="compressed">Always compressed, to save data</option>}
          </select>
        </label>
      )}
      {disc.warnings.filter((w) => w.code === 'data-track' || w.code === 'no-sheet').map((w) => <p key={w.code} className="muted">{w.message}</p>)}
    </div>
  )
}

function Cover({ host, disc, m }: { host: Host; disc: CdDisc; m: Match }) {
  const [url, setUrl] = useState('')
  useEffect(() => {
    let live = true
    if (m.hasCover) host.cover(disc.id, m.releaseId).then((u) => { if (live) setUrl(u) }, () => {})
    return () => { live = false }
  }, [host, disc.id, m.releaseId, m.hasCover])
  return <div className="cdp-thumb">{url ? <img src={url} alt="" loading="lazy" onError={() => setUrl('')} /> : <IconDisc />}</div>
}

function IdentifyDialog({ host, disc, onClose, onApplied }: { host: Host; disc: CdDisc; onClose: () => void; onApplied: (d: CdDisc) => void }) {
  const [matches, setMatches] = useState<Match[] | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState('')
  const [open, setOpen] = useState('')
  useEffect(() => {
    host.matches(disc.id).then(setMatches).catch((e: unknown) => { setMatches([]); setError(e instanceof Error ? e.message : 'MusicBrainz couldn’t be asked just now') })
  }, [host, disc.id])
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose() }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [onClose])
  const choose = async (releaseId: string) => {
    setBusy(releaseId || 'reset')
    try {
      onApplied(await host.identify(disc.id, releaseId))
      host.toast(releaseId ? 'Album updated' : 'Back to the disc’s own names')
    } catch (e) {
      setError(e instanceof Error ? e.message : 'That didn’t work')
      setBusy('')
    }
  }
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal cdp-identify" role="dialog" aria-modal="true" aria-labelledby="cdp-id-h" onClick={(e) => e.stopPropagation()}>
        <div className="cdp-id-head">
          <h2 id="cdp-id-h">Which album is this?</h2>
          <button className="ibtn" onClick={onClose} aria-label="Close"><IconClose /></button>
        </div>
        <p className="muted">Looked up by the disc’s table of contents, the track lengths and nothing else. No names and no audio leave your server.</p>
        {error && <div className="error">{error}</div>}
        {!matches ? <Spinner /> : matches.length === 0 && !error ? <p>Nobody has told MusicBrainz about this disc yet, so it keeps the names it came with.</p> : (
          <ul className="cdp-matches">
            {matches.map((m) => (
              <li key={m.releaseId}>
                <div className="cdp-match">
                  <Cover host={host} disc={disc} m={m} />
                  <div className="cdp-mt">
                    <b>{m.title}</b>
                    <span>{m.artist}</span>
                    <small className="muted">{[m.date?.slice(0, 4), m.country, m.label, m.discs > 1 ? `disc ${m.disc} of ${m.discs}` : '', `${m.tracks.length} tracks`, m.barcode].filter(Boolean).join(' · ')}</small>
                    {!m.exact && <small className="cdp-fuzzy">Close match: its track lengths are similar, but it isn’t listed as this exact disc.</small>}
                    <button className="cdp-link" onClick={() => setOpen(open === m.releaseId ? '' : m.releaseId)} aria-expanded={open === m.releaseId}>{open === m.releaseId ? 'Hide tracks' : 'Show tracks'}</button>
                    {open === m.releaseId && <ol className="cdp-mtracks">{m.tracks.map((t) => <li key={t.number}>{t.title}</li>)}</ol>}
                  </div>
                  <button className="btn sm primary" disabled={!!busy} onClick={() => choose(m.releaseId)}>{busy === m.releaseId ? 'Using…' : 'This one'}</button>
                </div>
              </li>
            ))}
          </ul>
        )}
        <p className="muted cdp-legal">Results come from a public database on the web, and may be wrong.</p>
        <div className="cdp-actions">
          {disc.lookup === 'matched' && <button className="btn ghost sm" disabled={!!busy} onClick={() => choose('')}>Use the disc’s own names</button>}
          {/* A view's frame can't open other sites, so the credit names them without links. */}
          <span className="muted cdp-credit">Album data from MusicBrainz (CC0). Covers from the Cover Art Archive.</span>
        </div>
      </div>
    </div>
  )
}
