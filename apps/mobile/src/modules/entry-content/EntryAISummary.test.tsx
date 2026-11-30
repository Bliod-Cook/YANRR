// @vitest-environment happy-dom
import type { ServerConfigs } from "@follow/store/api-contract"
import { SummaryGeneratingStatus } from "@follow/store/summary/enum"
import { atom } from "jotai"
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest"

import { setServerConfigs } from "@/src/atoms/server-configs"

import { EntryContentContext } from "./ctx"
import { EntryAISummary } from "./EntryAISummary"

interface AISummaryProps {
  summary?: React.ReactNode
  pending?: boolean
  error?: unknown
  onRetry?: () => void
}

const mocks = vi.hoisted(() => ({
  summarySetting: true,
  summaries: {} as Record<string, Record<string, { summary: string; readabilitySummary: null }>>,
  status: undefined as string | undefined,
  prefetchError: null as unknown,
  prefetchEnabled: [] as Array<boolean | undefined>,
  aiSummaryProps: [] as AISummaryProps[],
}))

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }))
vi.mock("@follow/store/entry/hooks", () => ({ useEntry: () => ({ target: "content" }) }))
vi.mock("@follow/store/summary/hooks", () => ({
  useSummary: (entryId: string, language: string) => mocks.summaries[entryId]?.[language],
  useSummaryStatus: () => mocks.status,
  usePrefetchSummary: ({ enabled }: { enabled?: boolean }) => {
    mocks.prefetchEnabled.push(enabled)
    return { error: mocks.prefetchError, refetch: vi.fn() }
  },
}))
vi.mock("@/src/atoms/settings/general", () => ({
  useActionLanguage: () => "en",
  useGeneralSettingKey: () => mocks.summarySetting,
}))
vi.mock("@/src/components/common/ErrorBoundary", () => ({
  ErrorBoundary: ({ children }: { children: React.ReactNode }) => children,
}))
vi.mock("@/src/components/ui/typography/Text", () => ({ Text: () => null }))
vi.mock("@/src/lib/markdown", () => ({ renderMarkdown: (source: string) => source }))
vi.mock("../ai/summary", () => ({
  AISummary: (props: AISummaryProps) => {
    mocks.aiSummaryProps.push(props)
    return <div>{props.summary}</div>
  },
}))

const ctx = {
  showAISummaryAtom: atom(false),
  showAITranslationAtom: atom(false),
  showReadabilityAtom: atom(false),
  showSourceContentAtom: atom(false),
  titleHeightAtom: atom(0),
}

let root: Root | null = null
let container: HTMLDivElement

const renderSummary = () => {
  container = document.createElement("div")
  root = createRoot(container)
  act(() =>
    root!.render(
      <EntryContentContext value={ctx}>
        <EntryAISummary entryId="entry-1" />
      </EntryContentContext>,
    ),
  )
}

const lastAISummaryProps = () => mocks.aiSummaryProps.at(-1)

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true)
  vi.stubGlobal("React", React)
  mocks.summarySetting = true
  mocks.summaries = { "entry-1": { en: { summary: "Cached summary", readabilitySummary: null } } }
  mocks.status = undefined
  mocks.prefetchError = null
  mocks.prefetchEnabled = []
  mocks.aiSummaryProps = []
  setServerConfigs(null)
})

afterEach(() => {
  act(() => root?.unmount())
  root = null
  vi.unstubAllGlobals()
})

describe("EntryAISummary before the server configs are known", () => {
  test("shows the cached summary without requesting, loading or retrying", () => {
    mocks.status = SummaryGeneratingStatus.Error
    mocks.prefetchError = new Error("offline")
    renderSummary()

    expect(container.textContent).toBe("Cached summary")
    expect(mocks.prefetchEnabled).not.toContain(true)
    expect(lastAISummaryProps()).toMatchObject({ pending: false, error: null, onRetry: undefined })
  })

  test("stays hidden without a cached summary in the action language", () => {
    mocks.summaries = { "entry-1": { ja: { summary: "Other language", readabilitySummary: null } } }
    mocks.status = SummaryGeneratingStatus.Pending
    renderSummary()

    expect(container.textContent).toBe("")
    expect(mocks.prefetchEnabled).not.toContain(true)
  })

  test("stays hidden when the user has not asked for summaries", () => {
    mocks.summarySetting = false
    renderSummary()

    expect(container.textContent).toBe("")
  })
})

test("stays hidden with a cached summary when the server has AI off", () => {
  setServerConfigs({ ai: false } as ServerConfigs)
  renderSummary()

  expect(container.textContent).toBe("")
  expect(mocks.prefetchEnabled).not.toContain(true)
})

test("requests the summary when the server has AI on", () => {
  setServerConfigs({ ai: true } as ServerConfigs)
  mocks.status = SummaryGeneratingStatus.Error
  renderSummary()

  expect(container.textContent).toBe("Cached summary")
  expect(mocks.prefetchEnabled).toContain(true)
  expect(lastAISummaryProps()?.onRetry).toBeTypeOf("function")
})
