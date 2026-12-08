import 'dart:async';

import 'package:hooks_riverpod/hooks_riverpod.dart';

import '../company/goals/goal_repository.dart';
import '../relay/relay.dart';
import 'agent_placement_records.dart';

/// How often an open profile or chat refreshes where the agent works.
const agentPlacementRefresh = Duration(seconds: 60);

/// Loads the relay-signed placement head of [agent].
abstract interface class AgentPlacementSource {
  Future<AgentPlacement?> load(String agent);
}

class RelayAgentPlacementSource implements AgentPlacementSource {
  const RelayAgentPlacementSource({
    required this.session,
    required this.relaySelf,
  });

  final RelaySessionNotifier session;
  final Future<String?> Function() relaySelf;

  @override
  Future<AgentPlacement?> load(String agent) async {
    final self = await relaySelf();
    if (self == null) return null;
    final events = await session.fetchHistory(
      NostrFilter(
        kinds: const [EventKind.agentPlacementHead],
        authors: [self.toLowerCase()],
        tags: {
          '#d': [agentPlacementDTag(agent)],
        },
        limit: 5,
      ),
      timeout: const Duration(seconds: 8),
    );
    return newestAgentPlacements(events, self)[agent.toLowerCase()];
  }
}

final agentPlacementSourceProvider = Provider<AgentPlacementSource>(
  (ref) => RelayAgentPlacementSource(
    session: ref.read(relaySessionProvider.notifier),
    relaySelf: () => ref.read(goalRelaySelfProvider.future),
  ),
);

/// The placement of one agent, refreshed while something watches it. Null for
/// an agent with no head (it works on a Mac). A load that fails keeps the last
/// value, so the profile and the chat header keep their usual look, and the
/// next refresh tries again.
final agentPlacementProvider = StreamProvider.autoDispose
    .family<AgentPlacement?, String>((ref, agent) {
      final source = ref.watch(agentPlacementSourceProvider);
      final controller = StreamController<AgentPlacement?>();
      var closed = false;
      var loading = false;

      Future<void> refresh() async {
        if (closed || loading) return;
        loading = true;
        try {
          final placement = await source.load(agent);
          if (!closed) controller.add(placement);
        } on Object {
          // Keep the last value; the next tick tries again.
        } finally {
          loading = false;
        }
      }

      final timer = Timer.periodic(agentPlacementRefresh, (_) => refresh());
      ref.onDispose(() {
        closed = true;
        timer.cancel();
        unawaited(controller.close());
      });
      unawaited(refresh());
      return controller.stream;
    });
