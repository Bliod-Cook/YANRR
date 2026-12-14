import { Button } from "@follow/components/ui/button/index.js"
import { Checkbox } from "@follow/components/ui/checkbox/index.js"
import { Divider } from "@follow/components/ui/divider/index.js"
import { Input } from "@follow/components/ui/input/index.js"
import { Label } from "@follow/components/ui/label/index.js"
import { env } from "@follow/shared/env.desktop"
import type {
  InboxPermission,
  McpPermissions,
  McpScope,
  McpToken,
} from "@follow/store/api-contract"
import { useInboxList, usePrefetchInboxList } from "@follow/store/inbox/hooks"
import { getApiUrl } from "@follow/utils/server-url"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import { useTranslation } from "react-i18next"

import { useServerCapability } from "~/atoms/server-configs"
import { CopyButton } from "~/components/ui/button/CopyButton"
import { RelativeTime } from "~/components/ui/datetime"
import { useCurrentModal, useDialog, useModalStack } from "~/components/ui/modal/stacked/hooks"
import { followApi } from "~/lib/api-client"
import { toastFetchError } from "~/lib/error-parser"

import { SettingSectionTitle } from "../../section"

const SCOPE_LABELS = {
  "feeds:read": "integration.mcp_server.scope.feeds",
  "entries:read": "integration.mcp_server.scope.entries",
  "history:read": "integration.mcp_server.scope.history",
} as const satisfies Record<McpScope, string>
const INBOX_LABELS = {
  read: "integration.mcp_server.inbox_read",
  add: "integration.mcp_server.inbox_add",
  edit: "integration.mcp_server.inbox_edit",
} as const satisfies Record<InboxPermission, string>
const inboxActions = Object.keys(INBOX_LABELS) as InboxPermission[]

const SCOPES = Object.keys(SCOPE_LABELS) as McpScope[]
const TOKENS_QUERY_KEY = ["mcp-tokens"]
// Where agents reach the server, rather than where the desktop app's requests go
const ENDPOINT = `${getApiUrl(env.VITE_WEB_URL)}/mcp`

const toggled = <T,>(list: T[], item: T, checked: boolean) =>
  checked ? [...list, item] : list.filter((other) => other !== item)

const grantsAnything = ({ scopes, inboxPermissions }: McpPermissions) =>
  scopes.length > 0 || Object.values(inboxPermissions).some((permissions) => permissions.length > 0)

/** The tokens agents reach the server's MCP endpoint with, when the server offers one */
export const McpSection = () => {
  const enabled = useServerCapability("mcp")
  if (!enabled) return null
  return (
    <>
      <Divider />
      <McpTokens />
    </>
  )
}

const CopyableCode = ({ value }: { value: string }) => (
  <div className="flex items-center gap-2">
    <code className="min-w-0 flex-1 rounded bg-fill px-2 py-1 font-mono text-xs break-all">
      {value}
    </code>
    <CopyButton value={value} variant="outline" />
  </div>
)

const McpTokens = () => {
  const { t } = useTranslation("settings")
  const { present } = useModalStack()
  const { ask } = useDialog()
  const queryClient = useQueryClient()
  const { data: tokens } = useQuery({
    queryKey: TOKENS_QUERY_KEY,
    queryFn: async () => (await followApi.mcpTokens.list()).data,
  })
  const revoke = useMutation({
    mutationFn: (id: string) => followApi.mcpTokens.delete({ id }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: TOKENS_QUERY_KEY }),
    onError: (error) => toastFetchError(error),
  })

  const handleRevoke = async (token: McpToken) => {
    // An agent using the token stops working at once
    const confirmed = await ask({
      title: t("integration.mcp_server.revoke_title"),
      message: t("integration.mcp_server.revoke_message", { name: token.name }),
      confirmText: t("integration.mcp_server.revoke"),
      cancelText: t("words.cancel", { ns: "common" }),
      variant: "danger",
    })
    if (confirmed) revoke.mutate(token.id)
  }

  const handleCreate = () =>
    present({
      title: t("integration.mcp_server.create"),
      content: () => <CreateTokenModalContent />,
    })

  const handleEdit = (token: McpToken) =>
    present({
      title: t("integration.mcp_server.edit"),
      content: () => <EditTokenModalContent token={token} />,
    })

  return (
    <div className="space-y-4">
      <SettingSectionTitle title={t("integration.mcp_server.title")} />
      <p className="text-sm text-text-secondary">{t("integration.mcp_server.description")}</p>
      <CopyableCode value={ENDPOINT} />
      <div className="flex items-center justify-between">
        <span className="text-sm leading-none font-medium">
          {t("integration.mcp_server.tokens")}
        </span>
        <Button
          size="sm"
          variant="outline"
          onClick={handleCreate}
          buttonClassName="flex items-center"
        >
          <i className="mr-2 i-mgc-add-cute-re" />
          {t("integration.mcp_server.create")}
        </Button>
      </div>
      {tokens?.length === 0 && (
        <p className="text-sm text-text-tertiary">{t("integration.mcp_server.empty")}</p>
      )}
      {tokens?.map((token) => (
        <div
          key={token.id}
          className="flex items-center gap-4 border-b border-fill-secondary pb-4 last:border-b-0 last:pb-0"
        >
          <div className="min-w-0 flex-1">
            <div className="font-medium text-text">{token.name}</div>
            <div className="text-xs text-text-tertiary">
              {token.scopes.length > 0 && `${token.scopes.join(", ")} · `}
              {Object.entries(token.inboxPermissions ?? {}).map(([handle, permissions]) => (
                <span key={handle}>
                  {handle} ({permissions.map((p) => t(INBOX_LABELS[p])).join(", ")}) ·{" "}
                </span>
              ))}
              {token.lastUsedAt ? (
                <>
                  {t("integration.mcp_server.last_used")} <RelativeTime date={token.lastUsedAt} />
                </>
              ) : (
                t("integration.mcp_server.never_used")
              )}
            </div>
          </div>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => handleEdit(token)}
            buttonClassName="size-8 p-0"
            aria-label={t("integration.mcp_server.edit")}
          >
            <i className="i-mgc-edit-cute-re" />
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => handleRevoke(token)}
            buttonClassName="size-8 p-0"
            aria-label={t("integration.mcp_server.revoke")}
          >
            <i className="i-mgc-delete-2-cute-re" />
          </Button>
        </div>
      ))}
    </div>
  )
}

const PermissionFields = ({
  value,
  onChange,
}: {
  value: McpPermissions
  onChange: (value: McpPermissions) => void
}) => {
  const { t } = useTranslation("settings")
  usePrefetchInboxList()
  const inboxes = useInboxList()

  const toggleInbox = (id: string, action: InboxPermission, checked: boolean) => {
    const inboxPermissions = { ...value.inboxPermissions }
    let permissions = toggled(inboxPermissions[id] ?? [], action, checked)
    if (action === "read" && !checked) permissions = permissions.filter((p) => p !== "edit")
    if (permissions.length) inboxPermissions[id] = permissions
    else delete inboxPermissions[id]
    onChange({ ...value, inboxPermissions })
  }
  return (
    <>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-2 text-sm font-medium">{t("integration.mcp_server.scopes")}</legend>
        {SCOPES.map((scope) => (
          <label key={scope} className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={value.scopes.includes(scope)}
              onCheckedChange={(checked) =>
                onChange({ ...value, scopes: toggled(value.scopes, scope, checked === true) })
              }
            />
            {t(SCOPE_LABELS[scope])}
          </label>
        ))}
      </fieldset>
      {inboxes.length > 0 && (
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-2 text-sm font-medium">
            {t("integration.mcp_server.inboxes")}
          </legend>
          <div className="max-h-[34vh] overflow-y-auto">
            <table className="w-full table-fixed text-sm">
              <thead className="sticky top-0 z-10 bg-material-opaque text-xs text-text-secondary">
                <tr>
                  <th aria-label={t("integration.mcp_server.inboxes")} />
                  {inboxActions.map((action) => (
                    <th key={action} className="w-16 py-2 font-medium">
                      {t(INBOX_LABELS[action])}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {inboxes.map((inbox) => {
                  const permissions = value.inboxPermissions[inbox.id] ?? []
                  return (
                    <tr key={inbox.id} className="border-t border-fill-tertiary">
                      <th
                        scope="row"
                        className="truncate py-2 text-left font-medium"
                        title={inbox.title || inbox.id}
                      >
                        {inbox.title || inbox.id}
                        {inbox.title && (
                          <span className="ml-1.5 font-normal text-text-tertiary">{inbox.id}</span>
                        )}
                      </th>
                      {inboxActions.map((action) => (
                        <td key={action} className="text-center">
                          <Checkbox
                            className="mx-auto"
                            aria-label={`${inbox.id} ${t(INBOX_LABELS[action])}`}
                            checked={permissions.includes(action)}
                            disabled={action === "edit" && !permissions.includes("read")}
                            onCheckedChange={(checked) =>
                              toggleInbox(inbox.id, action, checked === true)
                            }
                          />
                        </td>
                      ))}
                    </tr>
                  )
                })}
              </tbody>
            </table>
          </div>
        </fieldset>
      )}
    </>
  )
}

const CreateTokenModalContent = () => {
  const { t } = useTranslation("settings")
  const queryClient = useQueryClient()
  const [name, setName] = useState("")
  const [permissions, setPermissions] = useState<McpPermissions>({
    scopes: SCOPES,
    inboxPermissions: {},
  })
  const create = useMutation({
    mutationFn: () => followApi.mcpTokens.create({ name: name.trim(), ...permissions }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: TOKENS_QUERY_KEY }),
    onError: (error) => toastFetchError(error),
  })

  const token = create.data?.data.token
  if (token) return <IssuedToken token={token} />

  return (
    <form
      className="flex w-[400px] max-w-full flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        create.mutate()
      }}
    >
      <div className="flex flex-col gap-2">
        <Label htmlFor="mcp-token-name">{t("integration.mcp_server.name")}</Label>
        <Input
          id="mcp-token-name"
          value={name}
          onChange={(event) => setName(event.target.value)}
          autoFocus
        />
      </div>
      <PermissionFields value={permissions} onChange={setPermissions} />
      <Button
        type="submit"
        disabled={!name.trim() || !grantsAnything(permissions)}
        isLoading={create.isPending}
      >
        {t("words.create", { ns: "common" })}
      </Button>
    </form>
  )
}

const EditTokenModalContent = ({ token }: { token: McpToken }) => {
  const { t } = useTranslation("settings")
  const { dismiss } = useCurrentModal()
  const queryClient = useQueryClient()
  const [permissions, setPermissions] = useState<McpPermissions>({
    scopes: token.scopes,
    inboxPermissions: token.inboxPermissions ?? {},
  })
  const update = useMutation({
    mutationFn: () => followApi.mcpTokens.update({ id: token.id, ...permissions }),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: TOKENS_QUERY_KEY })
      dismiss()
    },
    onError: (error) => toastFetchError(error),
  })

  return (
    <form
      className="flex w-[400px] max-w-full flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        update.mutate()
      }}
    >
      <PermissionFields value={permissions} onChange={setPermissions} />
      <Button type="submit" disabled={!grantsAnything(permissions)} isLoading={update.isPending}>
        {t("words.save", { ns: "common" })}
      </Button>
    </form>
  )
}

const IssuedToken = ({ token }: { token: string }) => {
  const { t } = useTranslation("settings")
  const { dismiss } = useCurrentModal()
  const command = `claude mcp add --transport http yanrr ${ENDPOINT} --header "Authorization: Bearer ${token}"`
  return (
    <div className="flex w-[480px] max-w-full flex-col gap-4">
      <p className="text-sm text-text-secondary">{t("integration.mcp_server.issued")}</p>
      <CopyableCode value={token} />
      <p className="text-sm text-text-secondary">{t("integration.mcp_server.example")}</p>
      <CopyableCode value={command} />
      <Button onClick={dismiss}>{t("words.done", { ns: "common" })}</Button>
    </div>
  )
}
