import type { CSSProperties } from "react"

export const panelStyles = (opacity: number): CSSProperties => ({
  backgroundColor: `rgb(20 20 22 / ${opacity})`,
  // Draw the outline behind the glyphs so thin strokes survive on bright desktops.
  paintOrder: "stroke fill",
  WebkitTextStroke: "2px rgb(0 0 0 / 0.72)",
  textShadow: "0 1px 3px #000, 0 2px 8px #0008",
})

export const speakerColors = [
  "text-orange",
  "text-teal",
  "text-pink",
  "text-mint",
  "text-yellow",
  "text-purple",
]
