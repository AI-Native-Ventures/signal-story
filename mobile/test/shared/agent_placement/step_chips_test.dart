import 'package:buzz/shared/agent_placement/step_chips.dart';
import 'package:buzz/shared/theme/theme.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Widget _host(Widget child) => MaterialApp(
  theme: AppTheme.light(mobileTokens: MobileDesignTokens.light),
  home: Scaffold(body: SizedBox(width: 390, child: child)),
);

void main() {
  group('stepChipsFromTags', () {
    test('reads up to three steps in order, and the extra count', () {
      final chips = stepChipsFromTags(const [
        ['h', 'channel'],
        ['colony_step', 'Ran ls Downloads', 'cloud'],
        ['colony_step', 'Read notes.md', 'cloud'],
        ['colony_step', 'Edited plan.md', 'cloud'],
        ['colony_step', 'Looked at logo.png', 'cloud'],
        ['colony_steps_more', '2'],
      ])!;

      expect(chips.steps.map((s) => s.label), [
        'Ran ls Downloads',
        'Read notes.md',
        'Edited plan.md',
      ]);
      expect(chips.more, 2);
    });

    test('skips tags that break the shape', () {
      final chips = stepChipsFromTags(const [
        ['colony_step', '', 'cloud'],
        ['colony_step', 'Ran x', 'moon'],
        ['colony_step', 'Ran y'],
        ['colony_step', 'Ran z', 'cloud'],
        ['colony_steps_more', 'many'],
      ])!;

      expect(chips.steps.single.label, 'Ran z');
      expect(chips.more, 0);
    });

    test('skips a step of the scrapped Mac lending', () {
      expect(
        stepChipsFromTags(const [
          ['colony_step', 'Read notes.md', 'mac'],
        ]),
        isNull,
      );
    });

    test('is null for a message without steps', () {
      expect(
        stepChipsFromTags(const [
          ['h', 'channel'],
        ]),
        isNull,
      );
      expect(
        stepChipsFromTags(const [
          ['colony_steps_more', '3'],
        ]),
        isNull,
      );
    });
  });

  testWidgets('draws label, place and +N more like board 10.4', (tester) async {
    await tester.pumpWidget(
      _host(
        const StepChipWrap(
          chips: StepChips(
            steps: [
              StepChip(label: 'Made a PDF'),
              StepChip(label: 'Read notes.md'),
            ],
            more: 2,
          ),
        ),
      ),
    );

    expect(find.text('Made a PDF'), findsOneWidget);
    expect(find.text('Read notes.md'), findsOneWidget);
    expect(find.text('in the cloud'), findsNWidgets(2));
    expect(find.text('+2 more'), findsOneWidget);
  });

  testWidgets('a long label shortens instead of overflowing', (tester) async {
    await tester.pumpWidget(
      _host(
        StepChipWrap(
          chips: StepChips(steps: [StepChip(label: 'Ran ${'x' * 200}')]),
        ),
      ),
    );

    expect(tester.takeException(), isNull);
  });
}
