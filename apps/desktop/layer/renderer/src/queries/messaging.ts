import { useMutation } from "@tanstack/react-query"

import { useAuthQuery } from "~/hooks/common"
import { followClient } from "~/lib/api-client"
import { defineQuery } from "~/lib/defineQuery"

export const messaging = {
  list: () => defineQuery(["messaging"], () => followClient.api.messaging.getTokens()),
}

export const useMessaging = () => useAuthQuery(messaging.list())

export const useTestMessaging = () =>
  useMutation({
    mutationFn: (token: string) =>
      followClient.request("/messaging/test", { method: "POST", body: { token } }),
  })
