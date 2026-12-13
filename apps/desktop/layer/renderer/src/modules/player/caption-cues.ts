import type { Cue } from "../entry-content/components/layouts/shared/useSubtitles"

// Two lines at the largest font size. Prefer a nearby phrase or word boundary.
function splitCaption(text: string, maxWidth: number) {
  const chars = Array.from(text)
  const pages: string[] = []
  let start = 0
  while (start < chars.length) {
    let width = 0
    let boundary = 0
    let end = start
    while (end < chars.length && width < maxWidth) {
      const char = chars[end++]!
      width += char.charCodeAt(0) < 128 ? 1 : 2
      if (width >= maxWidth * 0.6 && /[\s，。？！、；,.!?]/.test(char)) boundary = end
    }
    if (end < chars.length && boundary) end = boundary
    pages.push(chars.slice(start, end).join(""))
    start = end
  }
  return pages
}

// Approximate page changes only inside the overlay. Keep the original transcript intact.
export function captionCues(segments: Cue[]) {
  // The speaker column reserves a quarter of the panel throughout the episode.
  const maxWidth = segments.some((cue) => cue.speaker) ? 60 : 80
  const pagesByTime = segments.flatMap((cue) => {
    const pages = splitCaption(cue.text, maxWidth)
    if (pages.length <= 1) return cue
    let offset = 0
    let endMs = cue.startMs
    return pages.map((text) => {
      const startMs = endMs
      offset += text.length
      endMs = cue.startMs + Math.round(((cue.endMs - cue.startMs) * offset) / cue.text.length)
      return { ...cue, startMs, endMs, text }
    })
  })
  return pagesByTime.sort((a, b) => a.startMs - b.startMs)
}

// Keep the last line visible through pauses, including when scrubbing backwards.
export function currentCaption(cues: Cue[], time: number) {
  if (!cues.length) return -1
  let low = 0
  let high = cues.length
  while (low + 1 < high) {
    const middle = (low + high) >> 1
    if (cues[middle]!.startMs <= time) low = middle
    else high = middle
  }
  return low
}
