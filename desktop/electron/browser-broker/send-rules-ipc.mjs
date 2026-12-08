import { normalizeBrowserSendRuleOrigin } from "./send-rules.mjs";

export const BROWSER_SEND_RULES_CHANNEL = "colony:browser-send-rules";
export const BROWSER_SEND_RULES_CHANGED_CHANNEL =
  "colony:browser-send-rules-changed";

function isRecord(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function checkedBusinessId(value) {
  const hasControlCharacter =
    typeof value === "string" &&
    Array.from(value).some((character) => {
      const point = character.codePointAt(0) ?? 0;
      return point < 32 || point === 127;
    });
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    value.length > 256 ||
    value.trim() !== value ||
    hasControlCharacter
  )
    throw new TypeError("Invalid browser send-rule business id.");
  return value;
}

function checkedActionId(value) {
  if (
    typeof value !== "string" ||
    !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/iu.test(
      value,
    )
  )
    throw new TypeError("Invalid browser confirmation id.");
  return value;
}

/** UI-only bridge. The browser broker and agent request APIs do not use it. */
export function createBrowserSendRulesIpcHandler({
  windows,
  trusted,
  getHost,
  sendRules,
  onChange = () => {},
}) {
  return async (event, action, payload = {}) => {
    const entry = windows.get(event.sender.id);
    if (
      entry?.label !== "main" ||
      event.senderFrame !== entry.window.webContents.mainFrame ||
      !trusted(event.senderFrame.url)
    )
      throw new Error("Untrusted browser send-rule caller");
    if (!isRecord(payload))
      throw new TypeError("Invalid browser send-rule request.");

    if (action === "list") {
      return sendRules.list(checkedBusinessId(payload.businessId));
    }
    if (action === "remove") {
      const businessId = checkedBusinessId(payload.businessId);
      const origin = normalizeBrowserSendRuleOrigin(payload.origin);
      const origins = await sendRules.remove(businessId, origin);
      onChange({ businessId, origins });
      return origins;
    }
    if (action === "confirm-send") {
      const businessId = checkedBusinessId(payload.businessId);
      const origin = normalizeBrowserSendRuleOrigin(payload.origin);
      const actionId = checkedActionId(payload.actionId);
      const host = getHost();
      if (typeof host?.confirmWithSendRule !== "function")
        throw new Error("Browser send confirmation is unavailable.");
      const result = await host.confirmWithSendRule({
        actionId,
        businessId,
        origin,
        senderId: event.sender.id,
      });
      if (Array.isArray(result?.origins))
        onChange({ businessId, origins: result.origins });
      return result;
    }
    throw new Error("Unsupported browser send-rule operation.");
  };
}
