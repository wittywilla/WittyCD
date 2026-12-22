// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The sound of a disc going in: the tray's click, then the motor taking the disc up to speed. It is
// worked out here, so there is no recording to load, and it is quiet beside the music. A browser that
// lets a page make no sound before somebody touches it plays nothing.

/** How long the sound is, about as long as the animation. */
export const INSERT_SEC = 1.1

/** Its samples, -1 to 1. */
export function insertSamples(rate: number, random: () => number = Math.random): Float32Array<ArrayBuffer> {
  const out = new Float32Array(Math.round(rate * INSERT_SEC))
  let phase = 0
  let low = 0
  for (let i = 0; i < out.length; i++) {
    const t = i / rate
    const noise = random() * 2 - 1
    // Two clicks of the tray: a short burst of noise with a low knock under it.
    let v = 0
    for (const at of [0.02, 0.3]) {
      const c = t - at
      if (c >= 0) v += (noise * 0.5 + Math.sin(2 * Math.PI * 130 * c)) * Math.exp(-c * 70) * 0.5
    }
    // The motor: a hum that rises as the disc speeds up, and the air it moves.
    const m = Math.max(0, t - 0.35) / (INSERT_SEC - 0.35)
    phase += (2 * Math.PI * (60 + 240 * m)) / rate
    low += (noise - low) * 0.08
    const swell = Math.sin(Math.PI * Math.min(1, m)) ** 2
    v += (Math.sin(phase) * 0.12 + low * 0.5) * swell
    out[i] = Math.max(-1, Math.min(1, v))
  }
  return out
}

/** Plays it once. The answer stops it. */
export function playInsert(): () => void {
  if (typeof AudioContext === 'undefined') return () => {}
  try {
    const ctx = new AudioContext()
    const samples = insertSamples(ctx.sampleRate)
    const buffer = ctx.createBuffer(1, samples.length, ctx.sampleRate)
    buffer.copyToChannel(samples, 0)
    const source = ctx.createBufferSource()
    const gain = ctx.createGain()
    gain.gain.value = 0.2
    source.buffer = buffer
    source.connect(gain).connect(ctx.destination)
    let open = true
    const close = () => { if (open) { open = false; ctx.close().catch(() => {}) } }
    source.onended = close
    // Not allowed yet: it isn't kept for later, when it would sound in the middle of the music.
    if (ctx.state === 'suspended') ctx.resume().catch(close)
    source.start()
    return close
  } catch {
    return () => {} // no sound, then: the disc goes in all the same
  }
}
