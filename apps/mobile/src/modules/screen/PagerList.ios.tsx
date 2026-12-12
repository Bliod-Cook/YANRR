import type { FeedViewType } from "@follow/constants"
import { useTypeScriptHappyCallback } from "@follow/hooks/shared"
import { useViewWithSubscription } from "@follow/store/subscription/hooks"
import { EventBus } from "@follow/utils/event-bus"
import * as Haptics from "expo-haptics"
import { useCallback, useId, useLayoutEffect, useMemo, useRef, useState } from "react"
import { Freeze } from "react-freeze"
import type { StyleProp, ViewStyle } from "react-native"
import { clamp, withTiming } from "react-native-reanimated"

import { PagerView } from "@/src/components/native/PagerView"
import type { PagerRef } from "@/src/components/native/PagerView/specs"

import { selectTimeline, useSelectedFeed, useTimelineSelectorDragProgress } from "./atoms"
import { PagerListVisibleContext, PagerListWillVisibleContext } from "./PagerListContext"

// Let children commit their inactive state and unsubscribe before suspending the page.
const FreezeAfterChildrenUpdate = ({
  freeze,
  children,
}: {
  freeze: boolean
  children: React.ReactNode
}) => {
  const [committedFreeze, setCommittedFreeze] = useState(freeze)

  useLayoutEffect(() => {
    setCommittedFreeze(freeze)
  }, [freeze])

  return <Freeze freeze={committedFreeze}>{children}</Freeze>
}

export function PagerList({
  renderItem,
  style,
}: {
  renderItem: (view: FeedViewType, active: boolean) => React.ReactNode
  style?: StyleProp<ViewStyle> | undefined
}) {
  const selectedFeed = useSelectedFeed()
  const viewId = selectedFeed.type === "view" ? selectedFeed.viewId : undefined

  const activeViews = useViewWithSubscription()
  const activeViewIndex = useMemo(
    () => activeViews.indexOf(viewId as FeedViewType),
    [activeViews, viewId],
  )
  const [initialPageIndex] = useState(Math.max(0, activeViewIndex))
  const pagerRef = useRef<PagerRef>(null)
  const lastProgressRef = useRef(activeViewIndex)
  const rid = useId()
  const dragProgress = useTimelineSelectorDragProgress()
  useLayoutEffect(() => {
    const first = activeViews[0]
    if (viewId === undefined || activeViewIndex >= 0 || first === undefined) return
    lastProgressRef.current = 0
    dragProgress.set(0)
    pagerRef.current?.setPage(0)
    selectTimeline({ type: "view", viewId: first }, rid)
  }, [activeViewIndex, activeViews, dragProgress, rid, viewId])

  useLayoutEffect(() => {
    return EventBus.subscribe("SELECT_TIMELINE", (data) => {
      if (data.target !== rid) {
        const targetIndex = activeViews.indexOf(data.view.viewId)
        if (targetIndex < 0) return
        pagerRef.current?.setPage(targetIndex)
        lastProgressRef.current = targetIndex
        dragProgress.set(withTiming(targetIndex))
      }
    })
  }, [activeViews, dragProgress, pagerRef, rid])
  const [dragging, setDragging] = useState(false)
  const updateDragProgress = useCallback(
    (nextProgress: number) => {
      if (Math.abs(nextProgress - lastProgressRef.current) < 0.001) {
        return
      }
      lastProgressRef.current = nextProgress
      dragProgress.set(nextProgress)
    },
    [dragProgress],
  )

  return (
    <PagerView
      ref={pagerRef}
      initialPageIndex={initialPageIndex}
      onScroll={(percent, direction, position) => {
        if (!dragging) return
        const progress = clamp(
          percent * (direction === "left" ? -1 : direction === "right" ? 1 : 0) + position,
          0,
          activeViews.length - 1,
        )
        updateDragProgress(progress)
      }}
      onScrollBegin={useCallback(() => {
        setDragging(true)
        lastProgressRef.current = activeViewIndex
      }, [activeViewIndex])}
      onScrollEnd={useCallback(
        (index: number) => {
          setDragging(false)
          lastProgressRef.current = index
          dragProgress.set(withTiming(index))
        },
        [dragProgress],
      )}
      pageContainerClassName="flex-1"
      containerClassName="flex-1 absolute inset-0"
      containerStyle={style}
      onPageChange={useTypeScriptHappyCallback(
        (targetIndex) => {
          const target = activeViews[targetIndex]
          if (target !== undefined) selectTimeline({ type: "view", viewId: target }, rid)
          Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light)
        },
        [activeViews, rid],
      )}
      renderPage={useTypeScriptHappyCallback(
        (index) => {
          const isActive = index === activeViewIndex
          const willVisible =
            (index === activeViewIndex + 1 || index === activeViewIndex - 1) && dragging
          const freeze = !(isActive || willVisible)
          return (
            <PagerListVisibleContext value={isActive} key={activeViews[index]!}>
              <PagerListWillVisibleContext value={willVisible}>
                <FreezeAfterChildrenUpdate freeze={freeze}>
                  {renderItem(activeViews[index]!, isActive)}
                </FreezeAfterChildrenUpdate>
              </PagerListWillVisibleContext>
            </PagerListVisibleContext>
          )
        },

        [activeViews, activeViewIndex, dragging, renderItem],
      )}
      pageTotal={activeViews.length}
    />
  )
}
