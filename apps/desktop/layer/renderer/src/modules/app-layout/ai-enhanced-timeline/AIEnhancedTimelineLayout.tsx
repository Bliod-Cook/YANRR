import { Spring } from "@follow/components/constants/spring.js"
import { useMobile } from "@follow/components/hooks/useMobile.js"
import { useViewport } from "@follow/components/hooks/useViewport.js"
import { PanelSplitter } from "@follow/components/ui/divider/index.js"
import { FeedViewType } from "@follow/constants"
import { defaultUISettings } from "@follow/shared/settings/defaults"
import { cn } from "@follow/utils"
import { isSafari } from "@follow/utils/utils"
import { AnimatePresence } from "motion/react"
import type { CSSProperties } from "react"
import { lazy, memo, Suspense, useCallback, useEffect, useMemo, useRef } from "react"
import { useResizable } from "react-resizable-layout"

import { AIChatPanelStyle, useAIChatPanelStyle, useAIPanelVisibility } from "~/atoms/settings/ai"
import { getUISettings, setUISetting, useUISettingKey } from "~/atoms/settings/ui"
import { m } from "~/components/common/Motion"
import { ROUTE_ENTRY_PENDING } from "~/constants"
import { useFeature } from "~/hooks/biz/useFeature"
import { useRouteParamsSelector } from "~/hooks/biz/useRouteParams"
import { useShowEntryDetailsColumn } from "~/hooks/biz/useShowEntryDetailsColumn"
import { EntryColumn } from "~/modules/entry-column"
import { EntryContent } from "~/modules/entry-content/components/entry-content"
import { AIEntryHeader } from "~/modules/entry-content/components/entry-header"
import { MainViewHotkeysProvider } from "~/providers/main-view-hotkeys-provider"

import { MobileTimelineLayout } from "./MobileTimelineLayout"

// The AI chat is only loaded with the AI feature on
const AIChatRoot = lazy(() =>
  import("~/modules/ai-chat/components/layouts/AIChatRoot").then((m) => ({
    default: m.AIChatRoot,
  })),
)
const AIChatFixedPanel = lazy(() =>
  import("~/modules/app-layout/ai/AIChatFixedPanel").then((m) => ({
    default: m.AIChatFixedPanel,
  })),
)
const AIIndicator = lazy(() =>
  import("~/modules/app-layout/ai/AISplineButton").then((m) => ({ default: m.AIIndicator })),
)

const selectViewportWidth = ({ w }: { w: number }) => w

const MIN_ENTRY_WIDTH = isSafari() ? 356 : 300
const splitterTitlebarExtension = cn(
  "[--splitter-titlebar-height:max(0px,calc(var(--fo-window-padding-top,0px)_-_10px))]",
  "before:pointer-events-none before:absolute before:bottom-full before:left-0 before:h-[var(--splitter-titlebar-height)] before:w-px before:bg-border",
  "after:pointer-events-none after:absolute after:inset-x-0 after:bottom-full after:h-[var(--splitter-titlebar-height)] after:bg-inherit",
)

const AIEnhancedTimelineLayoutImpl = ({ aiEnabled }: { aiEnabled: boolean }) => {
  const { view, entryId } = useRouteParamsSelector((state) => ({
    view: state.view,
    entryId: state.entryId,
  }))

  const realEntryId = entryId === ROUTE_ENTRY_PENDING ? "" : entryId
  const showEntryDetailsColumn = useShowEntryDetailsColumn()
  const aiPanelStyle = useAIChatPanelStyle()
  const isAIPanelVisible = useAIPanelVisibility()
  const hasSelectedEntry = Boolean(realEntryId)
  const isMobile = useMobile()

  // Compute derived values first
  const showEntryContentOnRight = showEntryDetailsColumn && hasSelectedEntry
  const isFixedPanelStyle = aiPanelStyle === AIChatPanelStyle.Fixed
  const shouldShowFixedAI = aiEnabled && isFixedPanelStyle && isAIPanelVisible
  const showEntryContentOnLeft = !showEntryDetailsColumn && hasSelectedEntry
  const shouldRenderRightColumn = showEntryDetailsColumn || shouldShowFixedAI
  const shouldShowEntryBorder = showEntryDetailsColumn || shouldShowFixedAI

  // Mobile-specific logic: disable resizing and hide splitters
  const shouldDisableResize = isMobile
  const shouldShowSplitter = !isMobile && shouldRenderRightColumn

  const layoutContainerRef = useRef<HTMLDivElement>(null)
  const feedColumnWidth = useUISettingKey("feedColWidth")
  const viewportWidth = useViewport(selectViewportWidth)
  const timelineMaxWidth = Math.max((viewportWidth - feedColumnWidth) / 2, 600)

  const entryColumnInitialWidth = useMemo(() => getUISettings().entryColWidth, [])
  const timelineStartDragPosition = useRef(0)

  const {
    position: timelineColumnWidth,
    separatorProps: timelineSeparatorProps,
    isDragging: isTimelineDragging,
    separatorCursor: timelineSeparatorCursor,
    setPosition: setTimelineColumnWidth,
  } = useResizable({
    axis: "x",
    min: MIN_ENTRY_WIDTH,
    max: timelineMaxWidth,
    initial: entryColumnInitialWidth,
    containerRef: layoutContainerRef as React.RefObject<HTMLElement>,
    disabled: shouldDisableResize,
    onResizeStart({ position }) {
      timelineStartDragPosition.current = position
    },
    onResizeEnd({ position }) {
      if (position === timelineStartDragPosition.current) return
      setUISetting("entryColWidth", position)
      window.dispatchEvent(new Event("resize"))
    },
  })

  const isAllView = view === FeedViewType.All
  const widthRange: [number, number] = isAllView ? [500, timelineMaxWidth] : [300, timelineMaxWidth]
  const [minWidth, maxWidth] = widthRange

  const clampWidth = useCallback(
    (value: number) => Math.max(minWidth, Math.min(maxWidth, Math.round(value))),
    [minWidth, maxWidth],
  )

  const resolvePreferredWidth = useCallback(() => {
    const ui = getUISettings()
    const preferred = ui.aiColWidth ?? defaultUISettings.aiColWidth
    return clampWidth(preferred)
  }, [clampWidth])

  const aiPanelStartDragPosition = useRef(0)
  const {
    position: aiPanelWidth,
    separatorProps: aiSeparatorProps,
    isDragging: isAiPanelDragging,
    separatorCursor: aiSeparatorCursor,
    setPosition: setAiPanelWidth,
  } = useResizable({
    axis: "x",
    min: minWidth,
    max: maxWidth,
    initial: resolvePreferredWidth(),
    reverse: true,
    containerRef: layoutContainerRef as React.RefObject<HTMLElement>,
    disabled: shouldDisableResize,
    onResizeStart({ position }) {
      aiPanelStartDragPosition.current = position
    },
    onResizeEnd({ position }) {
      if (position === aiPanelStartDragPosition.current) return
      setUISetting("aiColWidth", position)
      window.dispatchEvent(new Event("resize"))
    },
  })

  useEffect(() => {
    const width = resolvePreferredWidth()
    setAiPanelWidth(width)
    window.dispatchEvent(new Event("resize"))
  }, [resolvePreferredWidth, setAiPanelWidth])

  const entryColumnStyle: CSSProperties = isMobile
    ? {
        width: "100%",
        minWidth: "100%",
        flexBasis: "100%",
      }
    : showEntryDetailsColumn
      ? {
          flexBasis: timelineColumnWidth,
          minWidth: MIN_ENTRY_WIDTH,
        }
      : {
          minWidth: MIN_ENTRY_WIDTH,
        }

  const rightColumnStyle: CSSProperties = isMobile
    ? {
        width: "100%",
        minWidth: "100%",
        flexBasis: "100%",
      }
    : showEntryDetailsColumn
      ? {
          minWidth: 0,
        }
      : {
          width: aiPanelWidth,
          minWidth: 0,
          flexBasis: aiPanelWidth,
        }

  const resetTimelineWidth = useCallback(() => {
    setUISetting("entryColWidth", defaultUISettings.entryColWidth)
    setTimelineColumnWidth(defaultUISettings.entryColWidth)
    window.dispatchEvent(new Event("resize"))
  }, [setTimelineColumnWidth])

  const resetAiWidth = useCallback(() => {
    const resetWidth = clampWidth(defaultUISettings.aiColWidth)
    setUISetting("aiColWidth", resetWidth)
    setAiPanelWidth(resetWidth)
    window.dispatchEvent(new Event("resize"))
  }, [clampWidth, setAiPanelWidth])

  const splitter = shouldShowSplitter ? (
    shouldRenderRightColumn && showEntryDetailsColumn ? (
      <PanelSplitter
        {...timelineSeparatorProps}
        className={splitterTitlebarExtension}
        cursor={timelineSeparatorCursor}
        isDragging={isTimelineDragging}
        onDoubleClick={resetTimelineWidth}
      />
    ) : shouldShowFixedAI ? (
      <PanelSplitter
        {...aiSeparatorProps}
        className={splitterTitlebarExtension}
        cursor={aiSeparatorCursor}
        isDragging={isAiPanelDragging}
        onDoubleClick={resetAiWidth}
      />
    ) : null
  ) : null

  // Mobile layout: stacked with view switching
  if (isMobile) {
    return <MobileTimelineLayout entryId={realEntryId} hasSelectedEntry={hasSelectedEntry} />
  }

  return (
    <div
      className={cn(
        "relative h-full min-w-0 grow",
        isAllView ? "flex flex-col overflow-y-auto scroll-smooth" : "flex",
      )}
    >
      <div
        className={cn(
          "relative h-full min-w-0",
          isAllView ? "min-h-full w-full flex-none" : "flex-1",
        )}
      >
        <div ref={layoutContainerRef} className="flex h-full min-w-0">
          <div
            data-hide-in-print={showEntryDetailsColumn ? true : undefined}
            className={cn(
              "relative flex h-full flex-col overflow-hidden",
              shouldShowEntryBorder && "border-r",
              showEntryDetailsColumn
                ? "flex-none transition-[flex-basis] duration-200 ease-out will-change-[flex-basis]"
                : "min-w-0 flex-1",
              showEntryDetailsColumn && isTimelineDragging && "transition-none",
            )}
            style={entryColumnStyle}
          >
            <EntryColumn />

            {showEntryContentOnLeft && (
              <>
                <AnimatePresence>
                  {realEntryId && (
                    <m.div
                      key="entry-header"
                      className="absolute inset-x-0 top-0 z-10"
                      initial={{ translateY: "-50px", opacity: 0 }}
                      animate={{ translateY: 0, opacity: 1 }}
                      exit={{ translateY: "-50px", opacity: 0 }}
                      transition={Spring.smooth(0.3)}
                    >
                      <AIEntryHeader entryId={realEntryId} />
                    </m.div>
                  )}
                </AnimatePresence>

                <AnimatePresence>
                  {realEntryId && (
                    <div className="pointer-events-none absolute inset-0 z-[9] flex flex-col overflow-hidden">
                      <m.div
                        key="entry-content"
                        lcpOptimization
                        initial={{ translateY: "50px", opacity: 0, scale: 0.98 }}
                        animate={{ translateY: 0, opacity: 1, scale: 1 }}
                        exit={{ translateY: "50px", opacity: 0, scale: 0.98 }}
                        transition={Spring.smooth(0.3)}
                        className="pointer-events-auto relative flex h-0 flex-1 flex-col bg-theme-background"
                      >
                        <EntryContent entryId={realEntryId} className="h-full" />
                      </m.div>
                    </div>
                  )}
                </AnimatePresence>
              </>
            )}
          </div>

          {shouldRenderRightColumn && (
            <>
              {splitter}

              <div
                data-hide-in-print={showEntryContentOnRight ? undefined : true}
                className={cn(
                  "relative flex h-full min-w-0 flex-col overflow-hidden bg-theme-background",
                  showEntryDetailsColumn ? "flex-1 print:w-full" : "flex-none",
                )}
                style={rightColumnStyle}
              >
                {showEntryContentOnRight && realEntryId ? (
                  <div className="flex h-full flex-col overflow-hidden">
                    <div className="absolute inset-x-0 top-0 z-10">
                      <AIEntryHeader entryId={realEntryId} />
                    </div>
                    <div className="flex h-0 flex-1 flex-col overflow-hidden">
                      <EntryContent entryId={realEntryId} className="h-full" />
                    </div>
                  </div>
                ) : shouldShowFixedAI ? (
                  <div className="flex h-full flex-1 items-center justify-center">
                    <Suspense>
                      <AIChatFixedPanel
                        key="ai-chat-layout"
                        style={
                          {
                            width: showEntryDetailsColumn ? "100%" : aiPanelWidth,
                            "--ai-chat-layout-width": showEntryDetailsColumn
                              ? "100%"
                              : `${aiPanelWidth}px`,
                          } as CSSProperties
                        }
                      />
                    </Suspense>
                  </div>
                ) : null}
              </div>
            </>
          )}
        </div>
      </div>
      {aiEnabled && !shouldShowFixedAI && (
        <Suspense>
          <AIIndicator />
        </Suspense>
      )}
    </div>
  )
}

export const AIEnhancedTimelineLayout = memo(function AIEnhancedTimelineLayout() {
  const aiEnabled = useFeature("ai")
  const layout = (
    <>
      <AIEnhancedTimelineLayoutImpl aiEnabled={aiEnabled} />
      <MainViewHotkeysProvider />
    </>
  )

  if (!aiEnabled) return layout
  return (
    <Suspense>
      <AIChatRoot wrapFocusable={false}>{layout}</AIChatRoot>
    </Suspense>
  )
})
AIEnhancedTimelineLayout.displayName = "AIEnhancedTimelineLayout"
