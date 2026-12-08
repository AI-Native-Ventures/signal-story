export type BrowserSendRulesChange = {
  businessId: string;
  origins: string[];
};

export type BrowserSendRulesBridge = {
  list(businessId: string): Promise<string[]>;
  remove(businessId: string, origin: string): Promise<string[]>;
  confirmSend(
    actionId: string,
    businessId: string,
    origin: string,
  ): Promise<{ resolved: boolean; origins?: string[] }>;
  onChange(callback: (change: BrowserSendRulesChange) => void): () => void;
};

declare global {
  interface Window {
    colonyBrowserSendRules?: BrowserSendRulesBridge;
  }
}

function bridge(): BrowserSendRulesBridge {
  if (!window.colonyBrowserSendRules)
    throw new Error("Browser send rules are unavailable in this runtime.");
  return window.colonyBrowserSendRules;
}

export const browserSendRules = {
  list(businessId: string) {
    return bridge().list(businessId);
  },
  remove(businessId: string, origin: string) {
    return bridge().remove(businessId, origin);
  },
  confirmSend(actionId: string, businessId: string, origin: string) {
    return bridge().confirmSend(actionId, businessId, origin);
  },
  onChange(callback: (change: BrowserSendRulesChange) => void) {
    return window.colonyBrowserSendRules?.onChange(callback) ?? (() => {});
  },
};
