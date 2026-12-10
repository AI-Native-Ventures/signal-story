import { isTauri } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { router } from "@/app/router";
import {
  completeCommunityViewTransition,
  replaceCommunityDestinationRoute,
} from "@/app/communityViewTransition";
import { deriveShellRoute } from "@/app/AppShell.helpers";
import { ThemeGrainientBackground } from "@/app/ThemeGrainientBackground";
import { CommunityThemeController } from "@/shared/theme/CommunityThemeController";
import { useReloadShortcut } from "@/app/useReloadShortcut";
import { useCloseWindowShortcut } from "@/app/useCloseWindowShortcut";
import { KnownAgentPubkeysProvider } from "@/features/agents/useKnownAgentPubkeys";
import { useAppOnboardingState } from "@/features/onboarding/hooks";
import { useMachineOnboardingState } from "@/features/onboarding/machineOnboarding";
import { AccountClaimPrompt } from "@/features/account/AccountClaimPrompt";
import { getAccountAuthClient } from "@/features/onboarding/accountAuthAdapter";
import { useCommunityOnboarding } from "@/features/onboarding/communityOnboarding";
import { CommunityOnboardingFlow } from "@/features/onboarding/ui/CommunityOnboardingFlow";
import { MachineOnboardingFlow } from "@/features/onboarding/ui/MachineOnboardingFlow";
import { NativeUnavailableScreen } from "@/features/onboarding/ui/NativeUnavailableScreen";
import { OnboardingFlow } from "@/features/onboarding/ui/OnboardingFlow";
import { PendingInviteGate } from "@/features/onboarding/ui/PendingInviteGate";
import { useInvitePasteCapture } from "@/features/onboarding/useInvitePasteCapture";
import { KeyringLockedScreen } from "@/features/onboarding/ui/KeyringLockedScreen";
import { RelaunchRequiredScreen } from "@/features/onboarding/ui/RelaunchRequiredScreen";
import { retryPendingBrowserForgets } from "@/shared/api/browserProfiles";
import { ResetFailedScreen } from "@/features/onboarding/ui/ResetFailedScreen";
import { loadCommunityDiscoveryAfterLeave } from "@/features/communities/communityStorage";
import { useCommunityInit } from "@/features/communities/useCommunityInit";
import { useNestNotifications } from "@/features/communities/useNestNotifications";
import { useCommunities } from "@/features/communities/useCommunities";
import {
  loadCommunityDestination,
  markPendingCommunityRestore,
  saveCommunityDestination,
} from "@/features/communities/communityNavigationStorage";
import {
  onAddCommunityPrefillAvailable,
  requestAddCommunityPrefill,
} from "@/features/communities/addCommunityPrefill";
import { WelcomeSetup } from "@/features/communities/ui/WelcomeSetup";
import { CommunityApplyErrorScreen } from "@/features/communities/ui/CommunityApplyErrorScreen";
import {
  getMembershipDenial,
  subscribeMembershipDenial,
} from "@/features/communities/membershipDenialGate";
import { CommunityChangeOverlay } from "@/features/communities/ui/CommunityChangeOverlay";
import { prepareCommunitySwitchFromFailure } from "@/app/prepareCommunitySwitch";
import { setAvatarProfileSyncQueryClient } from "@/features/profile/avatarProfileSync";
import { createBuzzQueryClient } from "@/shared/api/queryClient";
import { hydrateChannelHeads } from "@/features/messages/lib/channelHeadCache";
import { useIdentityQuery } from "@/shared/api/hooks";
import {
  getSharedIdentity,
  supportsNativeCapability,
} from "@/shared/api/nativeBridge";
import {
  type AddCommunityDeepLinkPayload,
  listenForDeepLinks,
} from "@/shared/deep-link";
import { cn } from "@/shared/lib/cn";
import { ScoutAvatar } from "@/features/onboarding/ui/ScoutAvatar";
import { StartupWindowDragRegion } from "@/shared/ui/StartupWindowDragRegion";
import { SsAuthGate } from "@/ss/auth/SsAuthGate";

const LOADING_TEXT = "Setting up your community...";

// Minimum time the cold-boot splash stays on screen. A real boot resolves the
// community in well under 100ms, and the native window setup plus first paint
// can take longer than that , without a hold, the bee is unmounted before it is
// ever visible. The hold runs as an overlay above the already-mounted app, so
// time-to-interactive is unchanged; only the reveal waits.
const BOOT_SPLASH_MIN_VISIBLE_MS = 1_200;
const BOOT_SPLASH_FADE_MS = 200;
const INITIAL_RENDER_READY_EVENT = "initial-render-ready";

type BootSplashPhase = "holding" | "fading" | "done";

function useInitialRenderReady() {
  useLayoutEffect(() => {
    if (!isTauri()) {
      return;
    }

    void emit(INITIAL_RENDER_READY_EVENT);
  }, []);
}

// E2E runs skip the hold (it would slow every spec's boot and block pointer
// actionability); a spec can opt back in via __BUZZ_E2E__.bootSplashHoldMs.
function bootSplashHoldMs(): number {
  const e2e = (
    window as Window & {
      __BUZZ_E2E__?: { bootSplashHoldMs?: number };
    }
  ).__BUZZ_E2E__;
  if (e2e) {
    return e2e.bootSplashHoldMs ?? 0;
  }
  return BOOT_SPLASH_MIN_VISIBLE_MS;
}

function useBootSplashHold(): BootSplashPhase {
  const [phase, setPhase] = useState<BootSplashPhase>(() =>
    bootSplashHoldMs() > 0 ? "holding" : "done",
  );

  useEffect(() => {
    const holdMs = bootSplashHoldMs();
    if (holdMs <= 0) {
      return;
    }
    const fadeTimer = window.setTimeout(() => setPhase("fading"), holdMs);
    const doneTimer = window.setTimeout(
      () => setPhase("done"),
      holdMs + BOOT_SPLASH_FADE_MS,
    );
    return () => {
      window.clearTimeout(fadeTimer);
      window.clearTimeout(doneTimer);
    };
  }, []);

  return phase;
}

// Scout keeps startup presence consistent with first run.
function ScoutLoader({ className }: { className?: string }) {
  return <ScoutAvatar className={cn("block", className)} pose="working" />;
}

// Cold boot gate with the approved Scout avatar.
function AppLoadingGate() {
  return (
    <div
      className="buzz-setup-loading-shell flex min-h-dvh flex-col items-center justify-center overflow-hidden px-6 py-10"
      data-testid="app-loading-gate"
      role="status"
    >
      <StartupWindowDragRegion />
      <ThemeGrainientBackground />
      <span className="sr-only">{LOADING_TEXT}</span>
      <ScoutLoader className="relative z-10 h-28 w-28" />
    </div>
  );
}

// Quiet gate for switching between already-set-up communities: visually empty
// unless the switch takes long, so fast switches don't flash the boot splash.
function CommunitySwitchGate() {
  const [showSpinner, setShowSpinner] = useState(false);

  useEffect(() => {
    const timer = window.setTimeout(() => setShowSpinner(true), 300);
    return () => window.clearTimeout(timer);
  }, []);

  return (
    <div
      className="flex min-h-dvh items-center justify-center bg-background"
      data-testid="community-switch-gate"
      role="status"
    >
      <StartupWindowDragRegion />
      <span className="sr-only">Switching community…</span>
      {showSpinner ? <ScoutLoader className="h-auto w-20" /> : null}
    </div>
  );
}

function CommunityQueryProvider({
  children,
  pubkey,
  relayUrl,
}: {
  children: ReactNode;
  pubkey: string | null;
  relayUrl: string | null;
}) {
  // Seeding persisted channel heads is part of constructing the client, not a
  // gate in front of the app: the splash, AppReady, and relay preconnect mount
  // immediately, and only the channel query waits on the cache load (see
  // channelHeadHydration). It must start here rather than in an effect ,
  // React Query fires a child's queryFn when it subscribes, before any parent
  // effect runs , and StrictMode's dev-only double initializer just issues one
  // redundant read on a discarded client. The provider is keyed on the
  // community, so one client maps to one {pubkey, relayUrl} scope.
  const [queryClient] = useState(() => {
    const client = createBuzzQueryClient();
    if (pubkey && relayUrl) {
      void hydrateChannelHeads(client, { pubkey, relayUrl });
    }
    return client;
  });

  useEffect(() => setAvatarProfileSyncQueryClient(queryClient), [queryClient]);

  useEffect(() => {
    const e2eWindow = window as Window & {
      __BUZZ_E2E__?: unknown;
      __BUZZ_E2E_QUERY_CLIENT__?: typeof queryClient;
    };
    if (!e2eWindow.__BUZZ_E2E__) {
      return;
    }

    e2eWindow.__BUZZ_E2E_QUERY_CLIENT__ = queryClient;
    return () => {
      if (e2eWindow.__BUZZ_E2E_QUERY_CLIENT__ === queryClient) {
        delete e2eWindow.__BUZZ_E2E_QUERY_CLIENT__;
      }
    };
  }, [queryClient]);

  return (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
}

/**
 * Watches the community-scoped identity query and fires once the active
 * pubkey changes after mount , i.e. an in-app key import through the
 * relay-scoped onboarding flow, which writes the new identity to the
 * community query client only. The parent uses the signal to rebuild the
 * entire community boundary (query client, AppReady subtree, module
 * singletons via useCommunityInit) so a replacement identity never inherits
 * the previous identity's cached queries or draft-store bucket.
 */
function CommunityIdentityReplacementSentinel({
  onIdentityReplaced,
}: {
  onIdentityReplaced: () => void;
}) {
  const identityQuery = useIdentityQuery();
  const pubkey = identityQuery.data?.pubkey ?? null;
  const baselinePubkeyRef = useRef<string | null>(null);

  useEffect(() => {
    if (!pubkey) return;
    if (baselinePubkeyRef.current === null) {
      baselinePubkeyRef.current = pubkey;
      return;
    }
    if (baselinePubkeyRef.current !== pubkey) {
      baselinePubkeyRef.current = pubkey;
      onIdentityReplaced();
    }
  }, [pubkey, onIdentityReplaced]);

  return null;
}

function AppReady({
  continueOnboarding,
  isSharedIdentity,
  isCommunitySwitch,
  skipLegacyProfile = false,
}: {
  skipLegacyProfile?: boolean;
  continueOnboarding: boolean;
  isSharedIdentity: boolean;
  isCommunitySwitch: boolean;
}) {
  const onboarding = useAppOnboardingState(isSharedIdentity);
  const authClient = getAccountAuthClient();

  if (onboarding.stage === "reset-failed") {
    return <ResetFailedScreen />;
  }

  if (onboarding.stage === "keyring-locked") {
    return <KeyringLockedScreen />;
  }

  if (onboarding.stage === "relaunch-required") {
    return <RelaunchRequiredScreen />;
  }

  if (
    (onboarding.stage === "onboarding" && !skipLegacyProfile) ||
    (continueOnboarding && onboarding.stage === "blocking")
  ) {
    return (
      <OnboardingFlow
        actions={onboarding.flow.actions}
        identityLost={onboarding.identityLost}
        initialProfile={onboarding.flow.initialProfile}
        initialProfileDecisionSettled={
          onboarding.flow.initialProfileDecisionSettled
        }
        key={onboarding.currentPubkey ?? "anonymous"}
      />
    );
  }

  if (onboarding.stage === "blocking") {
    return isCommunitySwitch ? <CommunitySwitchGate /> : <AppLoadingGate />;
  }

  return (
    <KnownAgentPubkeysProvider>
      <RouterProvider router={router} />
      <AccountClaimPrompt authClient={authClient} />
    </KnownAgentPubkeysProvider>
  );
}

function CommunityApp({
  continueOnboarding,
  currentPubkey,
  onIdentityRecovered,
  sharedIdentity,
}: {
  continueOnboarding: boolean;
  currentPubkey: string | null;
  onIdentityRecovered: (pubkey: string) => void;
  sharedIdentity: boolean;
}) {
  const {
    activeCommunity,
    communities,
    reinitKey,
    addCommunity,
    switchCommunity,
    reconnectCommunity,
  } = useCommunities();
  const communityOnboarding = useCommunityOnboarding();
  const connectingTransactionRef = useRef<string | null>(null);
  // Tracks the ID of the profile-check request that has been launched for the
  // current connecting transaction. Prevents the effect from launching a
  // second request if it re-runs while a fetch is in flight.
  const profileCheckTransactionRef = useRef<string | null>(null);
  // Always reflects the live transaction object so async callbacks can perform
  // an atomic check of both ID and stage before mutating state.
  const transactionRef = useRef(communityOnboarding.transaction);
  transactionRef.current = communityOnboarding.transaction;
  const [isCommunityChangeOpen, setIsCommunityChangeOpen] = useState(false);
  const isFindingCommunityAfterLeave =
    activeCommunity === null && loadCommunityDiscoveryAfterLeave();

  // Surface nest-related backend events (repos-dir errors, legacy migration)
  // as toasts. Mounted before useCommunityInit so the listeners are registered
  // ahead of the first apply_workspace call.
  useNestNotifications();

  // Increments when the community-scoped identity is replaced in-app (key
  // import through the relay onboarding flow). Machine-level identity changes
  // already reach this component through the currentPubkey prop; this covers
  // imports that only the community query client observes.
  const [signerEpoch, bumpSignerEpoch] = useReducer(
    (epoch: number) => epoch + 1,
    0,
  );

  // Composite key: changes when the community ID changes, when the active
  // community's config is updated (relayUrl/token), or when the signing
  // identity is replaced. Keying CommunityQueryProvider and AppReady on the
  // signer guarantees a replacement identity never sees the previous
  // identity's query cache, React state, or draft-store bucket.
  const communityKey = `${activeCommunity?.id ?? "none"}-${reinitKey}-${currentPubkey ?? "anonymous"}-${signerEpoch}`;

  // Latch once the community key deviates from its cold-boot value: from then
  // on, loading phases are in-app switches and get the quiet gate instead of
  // the full "Setting up your community" splash.
  const initialCommunityKeyRef = useRef(communityKey);
  const hasSwitchedCommunityRef = useRef(false);
  if (communityKey !== initialCommunityKeyRef.current) {
    hasSwitchedCommunityRef.current = true;
  }
  const isCommunitySwitch = hasSwitchedCommunityRef.current;
  const isContinuingOnboarding = continueOnboarding && !isCommunitySwitch;

  const community = useCommunityInit(
    activeCommunity,
    communityKey,
    sharedIdentity,
    isFindingCommunityAfterLeave,
    communities,
  );

  const transitionCommunity = useCallback(
    async (targetCommunityId: string) => {
      const activeCommunityId = activeCommunity?.id;
      if (targetCommunityId === activeCommunityId) return;
      if (activeCommunityId) {
        const route = deriveShellRoute(router.state.location.pathname);
        saveCommunityDestination(
          activeCommunityId,
          route.selectedView === "channel" && route.selectedChannelId
            ? { kind: "channel", channelId: route.selectedChannelId }
            : { kind: "home" },
        );
        await router.navigate({ to: "/", replace: true });
        markPendingCommunityRestore(targetCommunityId);
        const destination = loadCommunityDestination(targetCommunityId);
        if (destination?.kind === "channel") {
          replaceCommunityDestinationRoute(
            destination.channelId,
            router.history,
          );
        }
      }
      switchCommunity(targetCommunityId);
    },
    [activeCommunity?.id, switchCommunity],
  );

  // The router is not mounted on failure screens, so leaving a failed
  // community edits history directly instead of navigating.
  const prepareLanding = useCallback(
    (communityId: string) =>
      prepareCommunitySwitchFromFailure(communityId, router.history),
    [],
  );

  const handleCommunityOnboardingConnect = useCallback(async () => {
    const transaction = communityOnboarding.transaction;
    if (transaction?.stage !== "connecting") return;
    if (connectingTransactionRef.current === transaction.id) return;
    connectingTransactionRef.current = transaction.id;
    if (transaction.communityId) {
      await transitionCommunity(transaction.communityId);
      return;
    }
    const previousCommunityId = activeCommunity?.id;
    const relayAlreadyExists = communities.some(
      (community) => community.relayUrl === transaction.relayUrl,
    );
    const id = addCommunity({
      id: crypto.randomUUID(),
      name: transaction.communityName,
      relayUrl: transaction.relayUrl,
      token: transaction.token,
      reposDir: transaction.reposDir,
      businessCommunityId: transaction.businessCommunityId,
      clientChannelId: transaction.clientChannelId,
      pubkey: currentPubkey ?? undefined,
      addedAt: new Date().toISOString(),
    });
    communityOnboarding.update({
      communityId: id,
      previousCommunityId,
      addedCommunity: !relayAlreadyExists,
      error: undefined,
    });
    await transitionCommunity(id);
    reconnectCommunity();
  }, [
    activeCommunity?.id,
    addCommunity,
    communities,
    communityOnboarding,
    currentPubkey,
    reconnectCommunity,
    transitionCommunity,
  ]);

  const bootSplashPhase = useBootSplashHold();

  const transaction = communityOnboarding.transaction;
  useEffect(() => {
    if (transaction?.stage !== "connecting") {
      connectingTransactionRef.current = null;
      profileCheckTransactionRef.current = null;
    }
  }, [transaction?.stage]);
  const targetIsReady =
    transaction?.communityId === activeCommunity?.id &&
    community.isReady &&
    community.appliedKey === communityKey;
  // If applying the community to the backend fails, the joining screen used to
  // keep saying "Connecting securely" forever. Show the reason with a Retry.
  const communityInitError = "error" in community ? community.error : undefined;
  useEffect(() => {
    if (
      transaction?.stage !== "connecting" ||
      !communityInitError ||
      transaction.communityId !== activeCommunity?.id ||
      transaction.error === communityInitError
    ) {
      return;
    }
    communityOnboarding.update({ error: communityInitError }, transaction.id);
  }, [
    activeCommunity?.id,
    communityInitError,
    communityOnboarding,
    transaction?.communityId,
    transaction?.error,
    transaction?.id,
    transaction?.stage,
  ]);
  useEffect(() => {
    if (transaction?.stage !== "connecting" || !targetIsReady) return;
    const transactionId = transaction.id;
    if (profileCheckTransactionRef.current === transactionId) return;
    profileCheckTransactionRef.current = transactionId;
    communityOnboarding.update(
      { stage: "profile", error: undefined },
      transactionId,
    );
  }, [communityOnboarding, targetIsReady, transaction?.stage, transaction?.id]);
  // During "entering" the transaction stays alive as a curtain: the app mounts
  // underneath (already pointed at the Welcome channel route) while the
  // onboarding screen covers it, then fades once Welcome reports ready.
  //
  // The flow must keep ONE stable position in the element tree across every
  // stage. Rendering it from a different slot when the stage flips to
  // "entering" would remount it , React state resets and the "Meet your
  // starter team" screen visibly restarts mid-handoff.
  const isEnteringCurtain = transaction?.stage === "entering";
  const isDeferredEntry = transaction?.stage === "deferred";

  // The app mounts (and starts loading data) beneath the splash overlay; the
  // overlay just keeps the bee on screen long enough to be seen, then fades.
  // Community switches keep their quiet gate.
  const showBootSplashOverlay =
    bootSplashPhase !== "done" && !isCommunitySwitch && !isContinuingOnboarding;

  // A denial is only this community's while it is the active one, so a late
  // refusal from the community the person just left never shows here.
  const membershipDenial = useSyncExternalStore(
    subscribeMembershipDenial,
    getMembershipDenial,
    getMembershipDenial,
  );
  const failureError =
    "error" in community && community.error
      ? community.error
      : membershipDenial && membershipDenial.communityId === activeCommunity?.id
        ? membershipDenial.detail
        : null;

  let appContent: ReactNode = null;
  if (!transaction) {
    if (community.needsSetup) {
      // Show welcome setup for first-run users with no communities
      appContent = <WelcomeSetup />;
    } else if (failureError !== null) {
      // Surface apply failures, and a membership refusal that reached the open
      // workspace, so the user can retry, switch, or drop this community.
      appContent = (
        <>
          <CommunityApplyErrorScreen
            error={failureError}
            onEditCommunity={() => setIsCommunityChangeOpen(true)}
            onPrepareLanding={prepareLanding}
            onRetry={reconnectCommunity}
          />
          {isCommunityChangeOpen ? (
            <CommunityChangeOverlay
              onClose={() => setIsCommunityChangeOpen(false)}
            />
          ) : null}
        </>
      );
    }
  }
  // Wait for this exact community config to be applied to the backend before
  // rendering anything that connects to the relay. The appliedKey check avoids
  // a one-render race where React sees the new active community while the
  // Tauri backend is still configured for the previous one.
  const communityApplied =
    community.isReady && community.appliedKey === communityKey;
  useLayoutEffect(() => {
    if (communityApplied) {
      completeCommunityViewTransition();
    }
  }, [communityApplied]);
  if (
    appContent === null &&
    (!transaction || isEnteringCurtain || isDeferredEntry)
  ) {
    appContent = communityApplied ? (
      <CommunityQueryProvider
        key={communityKey}
        pubkey={community.identityPubkey}
        relayUrl={activeCommunity?.relayUrl ?? null}
      >
        <CommunityIdentityReplacementSentinel
          onIdentityReplaced={bumpSignerEpoch}
        />
        <CommunityThemeController />
        <AppReady
          continueOnboarding={isContinuingOnboarding}
          skipLegacyProfile={isDeferredEntry}
          isCommunitySwitch={isCommunitySwitch}
          key={communityKey}
          isSharedIdentity={sharedIdentity}
        />
        {showBootSplashOverlay ? (
          <div
            aria-hidden="true"
            className={cn(
              "fixed inset-0 z-50 transition-opacity",
              bootSplashPhase === "fading" ? "opacity-0" : "opacity-100",
            )}
            data-testid="boot-splash-overlay"
            style={{ transitionDuration: `${BOOT_SPLASH_FADE_MS}ms` }}
          >
            <AppLoadingGate />
          </div>
        ) : null}
      </CommunityQueryProvider>
    ) : isCommunitySwitch || isContinuingOnboarding ? (
      <CommunitySwitchGate />
    ) : (
      <AppLoadingGate />
    );
  }

  return (
    <>
      {appContent}
      {isCommunityChangeOpen && transaction ? (
        <CommunityChangeOverlay
          escape={{
            onPrepareLanding: prepareLanding,
            onEscaped: communityOnboarding.clear,
          }}
          onClose={() => setIsCommunityChangeOpen(false)}
          onUpdated={(communityName, relayUrl) => {
            communityOnboarding.update({
              communityName,
              relayUrl,
              stage: "connecting",
              error: undefined,
            });
            reconnectCommunity();
          }}
        />
      ) : null}
      {transaction ? (
        <div
          className={isEnteringCurtain ? "fixed inset-0 z-50" : undefined}
          data-testid={
            isEnteringCurtain ? "onboarding-entering-curtain" : undefined
          }
        >
          <CommunityOnboardingFlow
            onIdentityRecovered={onIdentityRecovered}
            onChangeCommunity={() => setIsCommunityChangeOpen(true)}
            onConnect={handleCommunityOnboardingConnect}
            onRetryConnect={reconnectCommunity}
          />
        </div>
      ) : null}
    </>
  );
}

function MachineBootstrap({ sharedIdentity }: { sharedIdentity: boolean }) {
  const { activeCommunity } = useCommunities();
  const communityOnboarding = useCommunityOnboarding();
  const machine = useMachineOnboardingState({
    activeCommunityPubkey: activeCommunity
      ? (activeCommunity.pubkey ?? null)
      : undefined,
    isSharedIdentity: sharedIdentity,
  });
  const [continueOnboarding, setContinueOnboarding] = useState(false);
  const authClient = getAccountAuthClient();

  const completeMachineOnboarding = useCallback(
    (
      pubkey?: string,
      options?: { continueToProfile?: boolean; openAiSettings?: boolean },
    ) => {
      setContinueOnboarding(options?.continueToProfile === true);
      machine.complete(pubkey);
      if (options?.openAiSettings)
        void router.navigate({
          to: "/settings",
          search: { section: "agent-defaults" },
        });
    },
    [machine.complete],
  );

  const openAddCommunity = useCallback(
    (payload: AddCommunityDeepLinkPayload & { requestId: string }) =>
      activeCommunity
        ? requestAddCommunityPrefill(payload)
        : communityOnboarding.start({
            source: "add-community",
            relayUrl: payload.relayUrl,
            communityName: payload.name,
          }),
    [activeCommunity, communityOnboarding.start],
  );

  useEffect(() => {
    if (!supportsNativeCapability("deep-links")) return;

    const unlisten = listenForDeepLinks({
      startCommunityOnboarding: communityOnboarding.start,
      openAddCommunity,
      onAddCommunityAvailable: onAddCommunityPrefillAvailable,
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [communityOnboarding.start, openAddCommunity]);

  useInvitePasteCapture(communityOnboarding.start, machine.stage === "ready");

  if (machine.stage === "reset-failed") return <ResetFailedScreen />;
  if (machine.stage === "keyring-locked") return <KeyringLockedScreen />;
  if (machine.stage === "relaunch-required") return <RelaunchRequiredScreen />;
  if (machine.stage === "identity-error") {
    return (
      <NativeUnavailableScreen
        body="Colony could not read the startup identity through its native bridge. Nothing was sent to the relay, and no fallback identity was created. Check the desktop host and try again."
        onRetry={() => window.location.reload()}
        title="Colony could not start"
        testId="machine-identity-error"
        details={
          machine.identityError instanceof Error
            ? machine.identityError.message
            : null
        }
      />
    );
  }
  if (machine.stage === "blocking") return <AppLoadingGate />;
  if (machine.stage === "ready") {
    if (!supportsNativeCapability("workspace-events")) {
      return (
        <MachineOnboardingFlow
          complete={completeMachineOnboarding}
          continueWithIdentity={machine.continueWithIdentity}
          continueWithRecoveredIdentity={machine.continueWithRecoveredIdentity}
          identityLost={machine.identityLost}
          initialPage={undefined}
          queryClient={machine.queryClient}
          authClient={authClient}
        />
      );
    }
    return (
      <CommunityApp
        continueOnboarding={continueOnboarding}
        currentPubkey={machine.currentPubkey}
        onIdentityRecovered={machine.complete}
        sharedIdentity={sharedIdentity}
      />
    );
  }

  // A community deep link that arrived before machine onboarding finished is
  // persisted immediately and acknowledged here. Invite claiming waits until
  // setup completes so it is signed only by the user's final identity.
  const transaction = communityOnboarding.transaction;
  const isDeepLink =
    transaction?.source === "deep-link-join" ||
    transaction?.source === "deep-link-connect";
  // Links that carry an invite code are presented by the invite scene during
  // first run; the gate remains for links with nothing to confirm.
  const shouldAcknowledgeDeepLink =
    isDeepLink && !transaction.acknowledged && !transaction.inviteCode;

  return (
    <>
      <MachineOnboardingFlow
        complete={completeMachineOnboarding}
        continueWithIdentity={machine.continueWithIdentity}
        continueWithRecoveredIdentity={machine.continueWithRecoveredIdentity}
        identityLost={machine.identityLost}
        initialPage={undefined}
        queryClient={machine.queryClient}
        authClient={authClient}
      />
      {shouldAcknowledgeDeepLink ? <PendingInviteGate /> : null}
    </>
  );
}

/** Signal Story sign-in comes first: nothing of the app (Colony's onboarding included) shows until a computer is signed in. */
export function App() {
  return (
    <SsAuthGate>
      <ColonyApp />
    </SsAuthGate>
  );
}

function ColonyApp() {
  useReloadShortcut();
  useCloseWindowShortcut();
  useInitialRenderReady();
  const [sharedIdentity, setSharedIdentity] = useState<boolean | null>(null);
  const [startupError, setStartupError] = useState<string | null>(null);
  const [queryClient] = useState(createBuzzQueryClient);

  useEffect(() => {
    // A browser profile that could not be cleared before the last quit (sign
    // out, removed community) is cleared now, before any page is opened.
    void retryPendingBrowserForgets();
  }, []);

  useEffect(() => {
    getSharedIdentity()
      .then(setSharedIdentity)
      .catch((cause) => {
        // The shell must fail closed. A bridge failure is not proof of a
        // non-shared identity and must never unlock the workspace path.
        setStartupError(cause instanceof Error ? cause.message : String(cause));
      });
  }, []);

  if (startupError !== null) {
    return (
      <NativeUnavailableScreen
        body="Colony could not connect to the native startup bridge. Nothing was sent to the relay, and no fallback identity was created. Check the desktop host and try again."
        onRetry={() => window.location.reload()}
        title="Colony could not start"
        testId="native-startup-error"
        details={startupError}
      />
    );
  }

  if (sharedIdentity === null) return <AppLoadingGate />;

  return (
    <QueryClientProvider client={queryClient}>
      <MachineBootstrap sharedIdentity={sharedIdentity} />
    </QueryClientProvider>
  );
}
