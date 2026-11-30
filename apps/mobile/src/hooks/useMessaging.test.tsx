// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import * as React from "react"
import { act } from "react"
import type { Root } from "react-dom/client"
import { createRoot } from "react-dom/client"
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest"

import { useUpdateMessagingToken } from "./useMessaging"

interface AlertButton {
  text: string
  style?: string
  onPress?: () => void
}

const mocks = vi.hoisted(() => ({
  whoamiId: "user-1" as string | undefined,
  hasNotificationActions: true,
  isEditingRules: false,
  hasFirebase: true,
  permission: { status: "undetermined", canAskAgain: true },
  kv: new Map<string, string>(),
  kvError: null as Error | null,
  alert: vi.fn<(title: string, message: string, buttons: AlertButton[]) => void>(),
  registerPushToken: vi.fn(async () => {}),
}))

vi.mock("react-native", () => ({ Platform: { OS: "android" }, Alert: { alert: mocks.alert } }))
vi.mock("i18next", () => ({ t: (key: string) => key }))
vi.mock("expo-notifications", () => ({
  AndroidImportance: { MAX: 5 },
  setNotificationChannelAsync: async () => null,
  getPermissionsAsync: async () => mocks.permission,
  // The user answers the system's prompt
  requestPermissionsAsync: async () => {
    mocks.permission = { status: "granted", canAskAgain: true }
    return mocks.permission
  },
}))
vi.mock("@react-native-firebase/app", () => ({
  getApps: () => (mocks.hasFirebase ? [{}] : []),
  getApp: () => ({}),
}))
vi.mock("@react-native-firebase/messaging", () => ({
  getMessaging: () => ({}),
  getToken: async () => "fcm-token",
  getAPNSToken: async () => null,
  registerDeviceForRemoteMessages: async () => {},
  onTokenRefresh: () => () => {},
  getInitialNotification: async () => null,
  onNotificationOpenedApp: () => () => {},
}))
vi.mock("@follow/store/user/hooks", () => ({
  useWhoami: () => (mocks.whoamiId ? { id: mocks.whoamiId } : null),
}))
vi.mock("@follow/store/action/hooks", () => ({
  useHasNotificationActions: () => mocks.hasNotificationActions,
}))
vi.mock("@follow/store/action/store", () => ({
  useActionStore: { getState: () => ({ isDirty: mocks.isEditingRules }) },
}))
vi.mock("@/src/lib/kv", () => ({
  kv: {
    getSync: (key: string) => {
      if (mocks.kvError) throw mocks.kvError
      return mocks.kv.get(key) ?? null
    },
    setSync: (key: string, value: string) => mocks.kv.set(key, value),
  },
}))
vi.mock("@/src/lib/push-token", () => ({ registerPushToken: mocks.registerPushToken }))
vi.mock("@/src/lib/toast", () => ({ toast: { error: vi.fn() } }))
vi.mock("@/src/atoms/settings/ui", () => ({ getUISettings: () => ({}) }))
vi.mock("@/src/lib/navigation/hooks", () => ({ useNavigation: () => ({}) }))
vi.mock("@/src/screens/(stack)/entries/[entryId]/EntryDetailScreen", () => ({
  EntryDetailScreen: () => null,
}))

const Registration = () => {
  useUpdateMessagingToken()
  return null
}

let root: Root | null = null

const renderRegistration = async (instances = 1) => {
  const queryClient = new QueryClient()
  root = createRoot(document.createElement("div"))
  await act(async () => {
    root!.render(
      <QueryClientProvider client={queryClient}>
        {Array.from({ length: instances }, (_, index) => (
          <Registration key={index} />
        ))}
      </QueryClientProvider>,
    )
  })
}

const flush = () => act(async () => {})

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true)
  mocks.whoamiId = "user-1"
  mocks.hasNotificationActions = true
  mocks.isEditingRules = false
  mocks.hasFirebase = true
  mocks.permission = { status: "undetermined", canAskAgain: true }
  mocks.kv.clear()
  mocks.kvError = null
  mocks.alert.mockClear()
  mocks.registerPushToken.mockClear()
})

afterEach(() => {
  act(() => root?.unmount())
  root = null
  vi.unstubAllGlobals()
})

test("offers notification rules synced from another device the permission, then registers", async () => {
  await renderRegistration()

  expect(mocks.alert).toHaveBeenCalledOnce()
  expect(mocks.registerPushToken).not.toHaveBeenCalled()

  const allow = mocks.alert.mock.calls[0]![2].find((button) => button.style !== "cancel")
  await act(async () => allow!.onPress!())
  await flush()

  expect(mocks.registerPushToken).toHaveBeenCalledExactlyOnceWith("user-1", "fcm-token")
})

test("offers the permission once per device", async () => {
  // Two registrations at once check the permission at the same time
  await renderRegistration(2)
  act(() => root?.unmount())
  await renderRegistration()

  expect(mocks.alert).toHaveBeenCalledOnce()
})

test("logs a failed offer instead of leaving it unhandled", async () => {
  const consoleError = vi.spyOn(console, "error").mockImplementation(() => {})
  mocks.kvError = new Error("storage unavailable")
  await renderRegistration()

  expect(mocks.alert).not.toHaveBeenCalled()
  expect(consoleError).toHaveBeenCalledWith(
    "Failed to offer the notification permission",
    mocks.kvError,
  )
  consoleError.mockRestore()
})

describe("does not offer the permission", () => {
  test.each([
    ["without notification rules", () => (mocks.hasNotificationActions = false)],
    ["when signed out", () => (mocks.whoamiId = undefined)],
    ["without Firebase", () => (mocks.hasFirebase = false)],
    ["while the user edits the rules, which ask for it", () => (mocks.isEditingRules = true)],
    [
      "when the system no longer asks",
      () => (mocks.permission = { status: "denied", canAskAgain: false }),
    ],
  ])("%s", async (_, setup) => {
    setup()
    await renderRegistration()

    expect(mocks.alert).not.toHaveBeenCalled()
  })

  test("once granted, registering right away", async () => {
    mocks.permission = { status: "granted", canAskAgain: true }
    await renderRegistration()
    await flush()

    expect(mocks.alert).not.toHaveBeenCalled()
    expect(mocks.registerPushToken).toHaveBeenCalledExactlyOnceWith("user-1", "fcm-token")
  })
})
