import 'package:buzz/shared/agent_placement/agent_placement_provider.dart';
import 'package:buzz/shared/agent_placement/agent_placement_records.dart';
import 'package:buzz/shared/agent_placement/where_agent_works_card.dart';
import 'package:buzz/shared/theme/theme.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hooks_riverpod/hooks_riverpod.dart';

const _agent =
    'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const _owner =
    'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';
AgentPlacement _placement({
  AgentHome home = AgentHome.cloud,
  AgentPlacementStatus? status = AgentPlacementStatus.asleep,
}) => AgentPlacement(
  agent: _agent,
  owner: _owner,
  home: home,
  generation: 4,
  status: status,
  cloudModel: 'deepseek/deepseek-v4.1-flash',
);

Widget _host(AgentPlacement? placement) => ProviderScope(
  overrides: [
    agentPlacementProvider(
      _agent,
    ).overrideWith((ref) => Stream.value(placement)),
  ],
  child: MaterialApp(
    theme: AppTheme.light(mobileTokens: MobileDesignTokens.light),
    home: const Scaffold(
      body: SingleChildScrollView(
        child: WhereAgentWorksCard(agentPubkey: _agent, agentName: 'Scout'),
      ),
    ),
  ),
);

void main() {
  testWidgets('profile shows where the agent works and no lending row', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(390, 844));
    addTearDown(() => tester.binding.setSurfaceSize(null));

    await tester.pumpWidget(_host(_placement()));
    await tester.pumpAndSettle();

    expect(find.text('WHERE SCOUT WORKS'), findsOneWidget);
    expect(find.text('This Mac'), findsOneWidget);
    expect(find.text('Cloud'), findsOneWidget);
    expect(find.text('Colony credits · DeepSeek V4.1 Flash'), findsOneWidget);
    expect(find.text('Asleep'), findsOneWidget);
    expect(find.text('Wakes when you message'), findsOneWidget);
    expect(find.text("Use this Mac when it's on"), findsNothing);
    expect(find.text('Mac connected'), findsNothing);
    expect(find.text('Mac is off'), findsNothing);
    expect(find.byKey(const ValueKey('where-agent-works-mac')), findsNothing);
  });

  testWidgets('an agent on a Mac shows no cloud settings', (tester) async {
    await tester.pumpWidget(
      _host(_placement(home: AgentHome.mac, status: null)),
    );
    await tester.pumpAndSettle();

    expect(find.text('WHERE SCOUT WORKS'), findsOneWidget);
    expect(find.text('Asleep'), findsNothing);
  });

  testWidgets('an agent with no placement head shows nothing', (tester) async {
    await tester.pumpWidget(_host(null));
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('where-agent-works-card')), findsNothing);
    expect(find.text('WHERE SCOUT WORKS'), findsNothing);
  });

  testWidgets('the phone card is read only', (tester) async {
    await tester.pumpWidget(_host(_placement()));
    await tester.pumpAndSettle();

    expect(find.byType(Switch), findsNothing);
    expect(find.byType(InkWell), findsNothing);
    expect(find.byType(GestureDetector), findsNothing);
  });
}
