import '../rust/api/actions.dart' as rust_actions;
import '../rust/api/library.dart' as rust_library;
import '../rust/api/types.dart';

/// Thin seam over the generated flutter_rust_bridge API.
///
/// Keeping every call behind this interface lets [AppController] run in plain
/// `flutter test` with an in-memory backend and no native library loaded.
abstract class LibraryBackend {
  Future<LibrarySummaryDto> initLibrary({String? folder, String? rulesFile});

  Future<LibrarySummaryDto> getLibrarySummary();

  Future<WallPageDto> queryWall({required WallQueryDto query});

  Future<WallItemDto?> getItemDetail({required String path});

  Future<ScanStatusDto> getScanStatus();

  Future<LibrarySummaryDto> reloadRules({String? rulesFile});

  Future<void> shutdownLibrary();

  Future<ActionResultDto> addLibraryRoots({required List<String> paths});

  Future<ActionResultDto> removeLibraryRoot({required String root});

  Future<void> triggerScan();

  Future<ActionResultDto> setFavorite({
    required List<String> paths,
    required bool favorite,
  });

  Future<ActionResultDto> setStar({
    required List<String> paths,
    required int star,
  });

  Future<ActionResultDto> addTag({
    required List<String> paths,
    required String tag,
  });

  Future<ActionResultDto> removeTag({
    required List<String> paths,
    required String tag,
  });

  Future<ActionResultDto> undoLast();

  Future<ActionResultDto> removeFromLibrary({required List<String> paths});

  Future<ActionResultDto> moveToTrash({required List<String> paths});

  Future<void> openExternally({required String path});

  Future<void> revealInExplorer({required String path});

  Future<String?> getSetting({required String key});

  Future<void> setSetting({required String key, required String value});
}

/// Production backend: direct delegation to the generated Rust bindings.
class FrbLibraryBackend implements LibraryBackend {
  const FrbLibraryBackend();

  @override
  Future<LibrarySummaryDto> initLibrary({String? folder, String? rulesFile}) =>
      rust_library.initLibrary(folder: folder, rulesFile: rulesFile);

  @override
  Future<LibrarySummaryDto> getLibrarySummary() =>
      rust_library.getLibrarySummary();

  @override
  Future<WallPageDto> queryWall({required WallQueryDto query}) =>
      rust_library.queryWall(query: query);

  @override
  Future<WallItemDto?> getItemDetail({required String path}) =>
      rust_library.getItemDetail(path: path);

  @override
  Future<ScanStatusDto> getScanStatus() => rust_library.getScanStatus();

  @override
  Future<LibrarySummaryDto> reloadRules({String? rulesFile}) =>
      rust_library.reloadRules(rulesFile: rulesFile);

  @override
  Future<void> shutdownLibrary() => rust_library.shutdownLibrary();

  @override
  Future<ActionResultDto> addLibraryRoots({required List<String> paths}) =>
      rust_actions.addLibraryRoots(paths: paths);

  @override
  Future<ActionResultDto> removeLibraryRoot({required String root}) =>
      rust_actions.removeLibraryRoot(root: root);

  @override
  Future<void> triggerScan() => rust_actions.triggerScan();

  @override
  Future<ActionResultDto> setFavorite({
    required List<String> paths,
    required bool favorite,
  }) => rust_actions.setFavorite(paths: paths, favorite: favorite);

  @override
  Future<ActionResultDto> setStar({
    required List<String> paths,
    required int star,
  }) => rust_actions.setStar(paths: paths, star: star);

  @override
  Future<ActionResultDto> addTag({
    required List<String> paths,
    required String tag,
  }) => rust_actions.addTag(paths: paths, tag: tag);

  @override
  Future<ActionResultDto> removeTag({
    required List<String> paths,
    required String tag,
  }) => rust_actions.removeTag(paths: paths, tag: tag);

  @override
  Future<ActionResultDto> undoLast() => rust_actions.undoLast();

  @override
  Future<ActionResultDto> removeFromLibrary({required List<String> paths}) =>
      rust_actions.removeFromLibrary(paths: paths);

  @override
  Future<ActionResultDto> moveToTrash({required List<String> paths}) =>
      rust_actions.moveToTrash(paths: paths);

  @override
  Future<void> openExternally({required String path}) =>
      rust_actions.openExternally(path: path);

  @override
  Future<void> revealInExplorer({required String path}) =>
      rust_actions.revealInExplorer(path: path);

  @override
  Future<String?> getSetting({required String key}) =>
      rust_actions.getSetting(key: key);

  @override
  Future<void> setSetting({required String key, required String value}) =>
      rust_actions.setSetting(key: key, value: value);
}
