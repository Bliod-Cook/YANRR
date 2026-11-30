import { EventBus } from "@follow/utils/event-bus"
import * as Notifications from "expo-notifications"
import { t } from "i18next"
import { Alert, Platform } from "react-native"

import { getUISettings } from "../atoms/settings/ui"
import { kv } from "./kv"
import { toast } from "./toast"

const NOTIFICATION_PERMISSION_OFFERED_KEY = "notification:permission-offered"

declare module "@follow/utils/event-bus" {
  interface CustomEvent {
    /** The user granted the notification permission when the app asked for it */
    NOTIFICATION_PERMISSION_GRANTED: never
  }
}

function ensureNotificationChannel() {
  if (Platform.OS !== "android") return
  void Notifications.setNotificationChannelAsync("default", {
    name: "default",
    importance: Notifications.AndroidImportance.MAX,
    vibrationPattern: [0, 250, 250, 250],
    lightColor: "#FF231F7C",
  })
}

/** Checks the notification permission without asking for it */
export async function hasNotificationPermission() {
  ensureNotificationChannel()
  const { status } = await Notifications.getPermissionsAsync()
  return status === "granted"
}

/** Asks for the notification permission, which only the user's own action may do */
export async function requestNotificationPermission() {
  if (await hasNotificationPermission()) return true

  const { status } = await Notifications.requestPermissionsAsync()
  if (status !== "granted") {
    toast.error(t("permission.notification_denied"))
    return false
  }
  // Push notifications register the device once they may be shown
  EventBus.dispatch("NOTIFICATION_PERMISSION_GRANTED")
  return true
}

/**
 * Offers, once per device, to ask for the notification permission that notification actions need,
 * as for actions that came from another device. The system asks only once the user taps to allow.
 */
export async function offerNotificationPermission() {
  if (kv.getSync(NOTIFICATION_PERMISSION_OFFERED_KEY)) return

  const { status, canAskAgain } = await Notifications.getPermissionsAsync()
  // Checked again after the wait, so of offers that overlapped only the first prompts
  if (status === "granted" || !canAskAgain || kv.getSync(NOTIFICATION_PERMISSION_OFFERED_KEY)) {
    return
  }

  kv.setSync(NOTIFICATION_PERMISSION_OFFERED_KEY, "1")
  Alert.alert(
    t("permission.notification_prompt_title"),
    t("permission.notification_prompt_message"),
    [
      { text: t("words.cancel", { ns: "common" }), style: "cancel" },
      {
        text: t("permission.notification_prompt_allow"),
        onPress: () => void requestNotificationPermission(),
      },
    ],
  )
}

/**
 * Only checks the notification permission; asking for it is left to the user's own action,
 * see the badge setting.
 */
export async function setBadgeCountAsyncWithPermission(
  badgeCount: number,
  { skipSettingCheck = false }: { skipSettingCheck?: boolean } = {},
) {
  const { showUnreadCountBadgeMobile } = getUISettings()
  if (!showUnreadCountBadgeMobile && !skipSettingCheck) {
    return false
  }

  const { status } = await Notifications.getPermissionsAsync()
  if (status !== "granted") {
    return false
  }

  const currentBadgeCount = await Notifications.getBadgeCountAsync()
  if (badgeCount === currentBadgeCount) {
    return false
  }

  return await Notifications.setBadgeCountAsync(badgeCount)
}
