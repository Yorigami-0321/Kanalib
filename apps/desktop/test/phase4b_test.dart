import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:kanalib_desktop/src/app.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/views/import_lab_modal.dart';
import 'package:kanalib_desktop/src/views/tag_vocab_workspace.dart';
import 'package:kanalib_desktop/src/views/tagging_workspace.dart';

import 'app_controller_test.dart' as fixtures;

void main() {
  group('Phase 4B tagging workspace', () {
    testWidgets(
      'Ctrl+Shift+A toggles workspace, reviews candidates, keeps token secret',
      (tester) async {
        final item = _wallItem('a');
        final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[item]);
        backend.localTaggerHealth = const LocalTaggerHealthDto(
          running: true,
          status: 'ready',
          device: 'cuda:0',
          classCount: 9081,
          detail: 'health ok',
        );
        backend.tagQueueStatus = TagQueueStatusDto(
          paused: false,
          cancelling: false,
          pending: 3,
          running: 1,
          error: 0,
          done: 9,
          total: 13,
          completed: 9,
          failed: 1,
          elapsedSecs: 4,
          throughputPerSec: 2.5,
          etaSecs: BigInt.from(6),
          lastError: null,
          lastErrorPath: null,
          device: 'cuda:0',
          gpuAvailable: true,
          message: null,
        );
        backend.tagThresholds = const TagThresholdsDto(
          categories: <TagThresholdOverrideDto>[
            TagThresholdOverrideDto(name: 'general', threshold: 0.55),
          ],
          overrides: <TagThresholdOverrideDto>[
            TagThresholdOverrideDto(name: 'sunset', threshold: 0.7),
          ],
        );
        backend.pendingTagReviews = <TagReviewAssetDto>[
          TagReviewAssetDto(
            path: item.path,
            title: item.title,
            candidates: const <TagCandidateDto>[
              TagCandidateDto(
                tag: 'sunset',
                category: 'general',
                score: 0.42,
                threshold: 0.7,
                state: 'pending',
              ),
            ],
          ),
        ];
        backend.tagJobErrors = <TagJobErrorDto>[
          TagJobErrorDto(
            jobId: 7,
            path: item.path,
            attempts: 2,
            lastError: 'CUDA out of memory',
            priority: 1,
          ),
        ];
        backend.ingestConfig = const IngestConfigDto(
          endpoint: 'https://box.local',
          hasToken: true,
        );
        backend.ingestSnapshot = IngestSnapshotDto(
          enabled: true,
          configured: true,
          endpoint: 'https://box.local',
          pending: 2,
          pendingItems: const <IngestReviewItemDto>[],
          taggerRequestsTotal: BigInt.from(12),
          modelErrorsTotal: BigInt.zero,
          modelErrorStreak: BigInt.zero,
          taggerUnavailableReviews: 0,
          reviewTotal: 4,
          sources: <IngestSourceDto>[
            IngestSourceDto(
              id: 'box',
              kind: 'immich',
              enabled: true,
              active: true,
              items: 12,
              bookmarkUsers: 2,
              lastSyncAt: null,
              lastError: null,
              targets: const <String>['/library'],
            ),
          ],
        );
        backend.ingestReviews = <IngestReviewItemDto>[
          IngestReviewItemDto(
            id: 'review-1',
            reason: 'low-confidence',
            width: 1920,
            height: 1080,
            updatedAt: 1700000000,
            source: 'immich',
            title: 'box review',
            authorName: null,
            score: 0.41,
            tags: const <String>['sunset'],
          ),
        ];
        final controller = await _pumpShell(tester, backend);

        await _sendCtrlShift(tester, LogicalKeyboardKey.keyA);
        expect(controller.taggingOpen, isTrue);
        expect(find.byType(TaggingWorkspace), findsOneWidget);
        expect(find.text('AI 打标与盒子后台'), findsOneWidget);
        expect(find.text('cuda:0'), findsWidgets);
        expect(find.text('9081'), findsOneWidget);

        await tester.tap(
          find.byKey(const ValueKey<String>('tagging-tab-review')),
        );
        await tester.pumpAndSettle();
        expect(
          find.byKey(ValueKey<String>('tag-review-${item.path}')),
          findsOneWidget,
        );
        await tester.tap(
          find.byKey(ValueKey<String>('tag-accept-${item.path}-sunset')),
        );
        await tester.pumpAndSettle();
        expect(
          backend.log.any(
            (entry) =>
                entry == 'reviewTagCandidate:${item.path}:sunset:accepted',
          ),
          isTrue,
        );
        expect(backend.pendingTagReviews, isEmpty);

        await tester.tap(find.byKey(const ValueKey<String>('tagging-tab-box')));
        await tester.pumpAndSettle();
        expect(find.text('已配置密钥'), findsOneWidget);
        expect(find.text('secret-token'), findsNothing);
        expect(find.text('https://box.local'), findsOneWidget);

        await tester.tap(find.byKey(const ValueKey<String>('ingest-fetch')));
        await tester.pumpAndSettle();
        expect(backend.log, contains('fetchIngestSnapshot'));
        expect(
          find.byKey(const ValueKey<String>('ingest-source-box')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey<String>('ingest-review-review-1')),
          findsOneWidget,
        );

        await tester.enterText(
          find.byKey(const ValueKey<String>('ingest-endpoint')),
          'https://box.local/next',
        );
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(controller.taggingOpen, isFalse);
        expect(find.byType(TaggingWorkspace), findsNothing);
      },
    );
  });

  group('Phase 4B vocabulary workspace', () {
    testWidgets(
      'Ctrl+Shift+T toggles workspace, filters, block and rename actions',
      (tester) async {
        final backend = fixtures.FakeLibraryBackend(
          items: <WallItemDto>[
            _wallItem(
              'a',
              tags: const <TagItemDto>[
                TagItemDto(
                  name: '低频标签',
                  category: 'general',
                  score: 0.8,
                  manual: false,
                ),
              ],
            ),
          ],
        );
        backend.tagVocabulary = const <TagVocabularyItemDto>[
          TagVocabularyItemDto(
            name: '零使用标签',
            category: 'general',
            count: 0,
            manualCount: 0,
            blocked: false,
          ),
          TagVocabularyItemDto(
            name: '低频标签',
            category: 'general',
            count: 2,
            manualCount: 0,
            blocked: false,
          ),
          TagVocabularyItemDto(
            name: '自动标签',
            category: 'character',
            count: 8,
            manualCount: 0,
            blocked: false,
          ),
          TagVocabularyItemDto(
            name: '手动标签',
            category: 'manual',
            count: 5,
            manualCount: 5,
            blocked: false,
          ),
          TagVocabularyItemDto(
            name: '已屏蔽标签',
            category: 'general',
            count: 1,
            manualCount: 0,
            blocked: true,
          ),
        ];
        final controller = await _pumpShell(tester, backend);

        await _sendCtrlShift(tester, LogicalKeyboardKey.keyT);
        expect(controller.tagVocabOpen, isTrue);
        expect(find.byType(TagVocabWorkspace), findsOneWidget);
        expect(find.text('标签词表管理'), findsOneWidget);
        expect(find.text('零使用标签'), findsOneWidget);
        expect(find.text('已屏蔽标签'), findsOneWidget);

        await tester.tap(
          find.byKey(const ValueKey<String>('vocab-filter-unused')),
        );
        await tester.pumpAndSettle();
        expect(find.text('零使用标签'), findsOneWidget);
        expect(find.text('低频标签'), findsNothing);

        await tester.tap(
          find.byKey(const ValueKey<String>('vocab-filter-low')),
        );
        await tester.pumpAndSettle();
        expect(find.text('低频标签'), findsOneWidget);
        expect(find.text('零使用标签'), findsOneWidget);
        expect(find.text('自动标签'), findsNothing);

        await tester.tap(
          find.byKey(const ValueKey<String>('vocab-filter-all')),
        );
        await tester.pumpAndSettle();
        await tester.tap(
          find.byKey(const ValueKey<String>('vocab-block-手动标签')),
        );
        await tester.pumpAndSettle();
        expect(backend.log, contains('setTagBlocked:手动标签:true'));
        expect(
          find.byKey(const ValueKey<String>('vocab-unblock-手动标签')),
          findsOneWidget,
        );

        await tester.tap(
          find.byKey(const ValueKey<String>('vocab-rename-手动标签')),
        );
        await tester.pumpAndSettle();
        await tester.enterText(
          find.byKey(const ValueKey<String>('vocab-rename-field')),
          '重命名标签',
        );
        await tester.tap(
          find.byKey(const ValueKey<String>('vocab-rename-confirm')),
        );
        await tester.pumpAndSettle();
        expect(backend.log, contains('renameTag:手动标签:重命名标签'));
        expect(find.text('重命名标签'), findsOneWidget);

        await tester.enterText(
          find.byKey(const ValueKey<String>('vocab-search')),
          '重命名',
        );
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(controller.tagVocabOpen, isFalse);
        expect(find.byType(TagVocabWorkspace), findsNothing);
      },
    );
  });

  group('Phase 4B import lab modal', () {
    testWidgets('scanning status pill opens the cold-import lightbox', (
      tester,
    ) async {
      final a = _wallItem('import-a', title: '最近导入 A');
      final b = _wallItem('import-b', title: '最近导入 B');
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[a, b]);
      backend.scanning = true;
      backend.importLabStatus = ImportLabStatusDto(
        scanning: true,
        phase: 'import',
        discovered: BigInt.from(20),
        processed: BigInt.from(10),
        total: BigInt.from(20),
        throughput: 3.2,
        etaSecs: BigInt.from(4),
        sourceName: 'inbox',
        sourceIndex: 1,
        sourceTotal: 2,
        statusText: '正在导入 inbox',
        hasSummary: false,
        imported: 0,
        updated: 0,
        skipped: 0,
        removed: 0,
        failed: 0,
        elapsedSecs: 3.2,
        cancelled: false,
      );
      backend.recentImports = <WallItemDto>[a, b];
      final controller = await _pumpShell(tester, backend);

      expect(find.byKey(const ValueKey<String>('status-pill')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey<String>('status-pill')));
      await tester.pumpAndSettle();

      expect(controller.importLabOpen, isTrue);
      expect(find.byType(ImportLabModal), findsOneWidget);
      expect(find.text('冷导入灯箱'), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('import-lab-progress')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('import-tile-import-a')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('import-tile-import-b')),
        findsOneWidget,
      );
      expect(find.text('最近导入 A'), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey<String>('import-fav-import-a')),
      );
      await tester.pumpAndSettle();
      expect(backend.log, contains('setFavorite'));

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump(const Duration(milliseconds: 250));
      expect(controller.importLabOpen, isFalse);
      expect(find.byType(ImportLabModal), findsNothing);
    });

    testWidgets('cancelled scan offers a resume action and no spinner', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('resume-a')],
      );
      backend.importLabStatus = ImportLabStatusDto(
        scanning: false,
        phase: 'cancelled',
        discovered: BigInt.zero,
        processed: BigInt.zero,
        total: BigInt.zero,
        throughput: 0,
        etaSecs: null,
        sourceName: 'inbox',
        sourceIndex: 0,
        sourceTotal: 1,
        statusText: '扫描已取消',
        hasSummary: false,
        imported: 0,
        updated: 0,
        skipped: 0,
        removed: 0,
        failed: 0,
        elapsedSecs: 0,
        cancelled: true,
      );
      final controller = await _pumpShell(tester, backend);
      controller.openImportLab();
      await tester.pumpAndSettle();

      expect(
        find.byKey(const ValueKey<String>('import-lab-progress')),
        findsNothing,
      );
      final resume = find.byKey(
        const ValueKey<String>('import-lab-resume'),
      );
      expect(resume, findsOneWidget);
      expect(find.text('继续扫描'), findsOneWidget);

      backend.importLabStatus = ImportLabStatusDto(
        scanning: true,
        phase: 'import',
        discovered: BigInt.from(4),
        processed: BigInt.zero,
        total: BigInt.from(4),
        throughput: 1,
        etaSecs: BigInt.from(4),
        sourceName: 'inbox',
        sourceIndex: 0,
        sourceTotal: 1,
        statusText: '正在导入 inbox',
        hasSummary: false,
        imported: 0,
        updated: 0,
        skipped: 0,
        removed: 0,
        failed: 0,
        elapsedSecs: 0,
        cancelled: false,
      );
      await tester.tap(resume);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(backend.log, contains('triggerScan'));
    });
  });

  group('Phase 4B tagging busy guard', () {
    testWidgets('start/stop/pause always releases the busy lock', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('busy-a')],
      );
      final controller = await _pumpShell(tester, backend);
      controller.toggleTagging();
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey<String>('tagging-start')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('startTaggerSupervisor'));

      await tester.tap(find.byKey(const ValueKey<String>('tagging-stop')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('stopTaggerSupervisor'));

      await tester.tap(find.byKey(const ValueKey<String>('tagging-pause')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('pauseTagQueue'));

      await tester.tap(find.byKey(const ValueKey<String>('tagging-resume')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('resumeTagQueue'));

      final startButton = tester.widget<InkWell>(
        find.descendant(
          of: find.byKey(const ValueKey<String>('tagging-start')),
          matching: find.byType(InkWell),
        ),
      );
      expect(startButton.onTap, isNotNull);
    });
  });
}

Future<void> _sendCtrlShift(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyEvent(key);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

Future<AppController> _pumpShell(
  WidgetTester tester,
  fixtures.FakeLibraryBackend backend,
) async {
  await tester.binding.setSurfaceSize(const Size(1280, 800));
  addTearDown(() async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.binding.setSurfaceSize(null);
  });

  await tester.pumpWidget(
    KanalibDesktopApp(backend: backend, enableWindowChrome: false),
  );
  final scope = tester.widget<DesktopShellScope>(
    find.byType(DesktopShellScope),
  );
  final controller = scope.controller;
  for (var attempt = 0; attempt < 20; attempt += 1) {
    if (!controller.isInitializing && controller.summary != null) break;
    await tester.pump(const Duration(milliseconds: 20));
  }
  if (controller.isScanning) {
    await tester.pump(const Duration(milliseconds: 250));
  } else {
    await tester.pumpAndSettle();
  }
  return controller;
}

WallItemDto _wallItem(
  String id, {
  String? title,
  List<TagItemDto> tags = const <TagItemDto>[],
}) {
  return WallItemDto(
    id: id,
    path: 'C:\\library\\$id.jpg',
    title: title ?? id,
    width: 1920,
    height: 1080,
    group: '',
    rating: '',
    star: 0,
    favorite: false,
    bytes: BigInt.from(1024),
    mtime: BigInt.from(1700000000),
    tags: tags,
    metadataJson: '{}',
    libraryRoot: 'C:\\library',
  );
}
