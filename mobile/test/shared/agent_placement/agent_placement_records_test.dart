import 'dart:convert';

import 'package:buzz/shared/agent_placement/agent_placement_copy.dart';
import 'package:buzz/shared/agent_placement/agent_placement_records.dart';
import 'package:buzz/shared/relay/nostr_models.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nostr/nostr.dart' as nostr;

const _relaySecret =
    '1111111111111111111111111111111111111111111111111111111111111111';
const _otherSecret =
    '2222222222222222222222222222222222222222222222222222222222222222';
const _agent =
    'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const _owner =
    'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

void main() {
  final relaySelf = _head(const {}).pubkey;

  group('Agent placement heads', () {
    test('reads a cloud head', () {
      final parsed = parseAgentPlacementHead(_head({}), relaySelf);

      expect(parsed, isNotNull);
      expect(parsed!.agent, _agent);
      expect(parsed.home, AgentHome.cloud);
      expect(parsed.status, AgentPlacementStatus.asleep);
      expect(parsed.cloudModel, 'deepseek/deepseek-v4.1-flash');
      expect(agentHeaderStatus(parsed), 'In the cloud');
    });

    test('an older relay head with the Mac lending fields still parses', () {
      final plain = parseAgentPlacementHead(_head({}), relaySelf)!;
      final lending = parseAgentPlacementHead(
        _head({
          'macHands': {
            'deviceId': 'dev-1',
            'deviceName': "Lerato's MacBook Pro",
          },
          'macOnline': true,
        }),
        relaySelf,
      );
      final broken = parseAgentPlacementHead(
        _head({'macHands': 'a string', 'macOnline': 'yes'}),
        relaySelf,
      );

      expect(lending, isNotNull, reason: 'the head is not dropped');
      expect(lending!.home, plain.home);
      expect(lending.generation, plain.generation);
      expect(lending.status, plain.status);
      expect(lending.cloudModel, plain.cloudModel);
      expect(broken, isNotNull, reason: 'the fields are ignored, not read');
    });

    test('a newer relay field this build does not know is ignored', () {
      final parsed = parseAgentPlacementHead(
        _head({'somethingNew': 7}),
        relaySelf,
      );

      expect(parsed, isNotNull);
    });

    test('a head not signed by the relay is ignored', () {
      final forged = _head({}, secret: _otherSecret);

      expect(parseAgentPlacementHead(forged, relaySelf), isNull);
    });

    test('a tampered head is ignored', () {
      final valid = _head({});
      final tampered = NostrEvent(
        id: valid.id,
        pubkey: valid.pubkey,
        createdAt: valid.createdAt,
        kind: valid.kind,
        tags: valid.tags,
        content: valid.content.replaceFirst('cloud', 'mac'),
        sig: valid.sig,
      );

      expect(parseAgentPlacementHead(tampered, relaySelf), isNull);
    });

    test('a head at another agent coordinate is ignored', () {
      final event = _head({}, dTag: _owner);

      expect(parseAgentPlacementHead(event, relaySelf), isNull);
    });

    test('the highest generation wins, then the later write', () {
      final older = _head({'generation': 2}, createdAt: 3000);
      final newer = _head({'generation': 3, 'status': 'working'});
      final sameGenerationLater = _head({
        'generation': 3,
        'status': 'failed',
      }, createdAt: 2000);

      final byGeneration = newestAgentPlacements([
        newer,
        older,
      ], relaySelf)[_agent]!;
      final byWrite = newestAgentPlacements([
        newer,
        sameGenerationLater,
      ], relaySelf)[_agent]!;

      expect(byGeneration.generation, 3);
      expect(byWrite.status, AgentPlacementStatus.failed);
    });
  });

  group('Chat header status', () {
    AgentPlacement placement({AgentHome home = AgentHome.cloud}) =>
        AgentPlacement(agent: _agent, owner: _owner, home: home, generation: 1);

    test('says where the agent works', () {
      expect(agentHeaderStatus(null), isNull);
      expect(agentHeaderStatus(placement(home: AgentHome.mac)), isNull);
      expect(agentHeaderStatus(placement()), 'In the cloud');
    });
  });

  group('Copy', () {
    test('uses the exact words from the plan', () {
      expect(whereAgentWorksTitle('Scout'), 'Where Scout works');
    });

    test('writes a model the way the desktop does', () {
      expect(
        cloudSetupLabel('deepseek/deepseek-v4.1-flash'),
        'Colony credits · DeepSeek V4.1 Flash',
      );
      expect(cloudSetupLabel('colony-free'), 'Free AI');
      expect(cloudSetupLabel(null), isNull);
    });

    test('names a free OpenCode model the way the desktop does', () {
      expect(cloudModelLabel('colony-free'), 'Free (OpenCode first)');
      expect(cloudModelLabel('opencode/big-pickle'), 'OpenCode · Big Pickle');
      expect(
        cloudModelLabel('opencode/deepseek-v4.1-flash-free'),
        'OpenCode · DeepSeek V4.1 Flash',
      );
      expect(
        cloudSetupLabel('opencode/big-pickle'),
        'Free AI · OpenCode · Big Pickle',
      );
      expect(
        cloudSetupLabel('opencode/mimo-v2.6-flash-free'),
        'Free AI · OpenCode · MiMo V2.6 Flash',
      );
    });

    test('has no em dashes', () {
      final words = [
        whereAgentWorksTitle('Scout'),
        inTheCloudLabel,
        inTheCloudStep,
        moreSteps(2),
      ];
      for (final word in words) {
        expect(word.contains('—'), isFalse, reason: word);
      }
    });
  });
}

NostrEvent _head(
  Map<String, Object?> overrides, {
  String secret = _relaySecret,
  String dTag = _agent,
  int createdAt = 1000,
}) => NostrEvent.fromJson(
  nostr.Event.from(
    kind: EventKind.agentPlacementHead,
    content: jsonEncode({
      'schema': 1,
      'agent': _agent,
      'owner': _owner,
      'home': 'cloud',
      'generation': 1,
      'cloudReady': true,
      'configVersion': 1,
      'cloudModel': 'deepseek/deepseek-v4.1-flash',
      'status': 'asleep',
      'updatedAt': 1758700000,
      ...overrides,
    }),
    tags: [
      ['d', dTag],
    ],
    secretKey: secret,
    createdAt: createdAt,
    verify: false,
  ).toMap(),
);
