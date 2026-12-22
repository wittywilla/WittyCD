// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The player's icons, drawn here: a view loads nothing from outside its own files.
import type { ReactNode } from 'react'

const svg = (d: ReactNode) => () => (
  <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{d}</svg>
)
const solid = (d: string) => () => (
  <svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor" aria-hidden="true"><path d={d} /></svg>
)

export const IconPlay = solid('M8 5v14l11-7z')
export const IconPause = solid('M7 5h4v14H7zM13 5h4v14h-4z')
export const IconStop = solid('M6 6h12v12H6z')
export const IconNext = solid('M6 6l8.5 6L6 18zM16 6h2v12h-2z')
export const IconPrev = solid('M18 6l-8.5 6L18 18zM6 6h2v12H6z')
export const IconFf = solid('M4 6l8 6-8 6zM12 6l8 6-8 6z')
export const IconRew = solid('M20 6l-8 6 8 6zM12 6l-8 6 8 6z')
export const IconEject = solid('M12 5l7 8H5zM5 16h14v3H5z')
export const IconClose = svg(<path d="M6 6l12 12M18 6L6 18" />)
export const IconPlus = svg(<path d="M12 5v14M5 12h14" />)
export const IconTrash = svg(<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" />)
export const IconInfo = svg(<><circle cx="12" cy="12" r="9" /><path d="M12 11v6M12 7.5v.5" /></>)
export const IconSearch = svg(<><circle cx="11" cy="11" r="6" /><path d="M20 20l-4.5-4.5" /></>)
export const IconDisc = svg(<><circle cx="12" cy="12" r="9" /><circle cx="12" cy="12" r="2.5" /></>)
export const IconDevices = svg(<><rect x="3" y="5" width="13" height="10" rx="1" /><path d="M7 19h5M18 9h3v10h-3z" /></>)
