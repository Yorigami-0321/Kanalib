import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:super_clipboard/super_clipboard.dart' hide Formats;
import 'package:super_context_menu/super_context_menu.dart';
import 'package:super_drag_and_drop/super_drag_and_drop.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';

const _imageExtensions = <String>{
  '.jpg',
  '.jpeg',
  '.png',
  '.webp',
  '.gif',
  '.bmp',
  '.tif',
  '.tiff',
  '.avif',
  '.heic',
  '.heif',
  '.jxl',
};

/// Copies a filesystem path as plain text.
Future<void> copyPathToClipboard(String path) async {
  try {
    final clipboard = SystemClipboard.instance;
    if (clipboard != null) {
      final item = DataWriterItem();
      item.add(Formats.plainText(path));
      await clipboard.write(<DataWriterItem>[item]);
      return;
    }
  } catch (_) {
    // Fall through to the platform text clipboard.
  }

  try {
    await Clipboard.setData(ClipboardData(text: path));
  } catch (_) {
    // Clipboard access can be unavailable while a test binding is active.
  }
}

/// Copies the original image (or its best available thumbnail) as an image.
///
/// Returns false instead of throwing when the source file is missing or the
/// native clipboard is unavailable.
Future<bool> copyImageToClipboard(WallItemDto item) async {
  final source = _firstExistingFile(<String?>[
    item.path,
    item.thumb512,
    item.thumb256,
  ]);
  if (source == null) return false;

  try {
    final bytes = await File(source).readAsBytes();
    final writer = DataWriterItem(suggestedName: _fileName(source));
    writer.add(Formats.fileUri(Uri.file(File(source).absolute.path)));
    if (_looksLikePng(bytes)) {
      writer.add(Formats.png(bytes));
    } else if (_looksLikeJpeg(bytes)) {
      writer.add(Formats.jpeg(bytes));
    }

    final clipboard = SystemClipboard.instance;
    if (clipboard == null) return false;
    await clipboard.write(<DataWriterItem>[writer]);
    return true;
  } catch (_) {
    return false;
  }
}

/// Full viewport drop target for library directories and image files.
class LibraryDropZone extends StatefulWidget {
  const LibraryDropZone({
    super.key,
    required this.child,
    required this.onPathsDropped,
    this.enableNativeDrop = true,
  });

  final Widget child;
  final ValueChanged<List<String>> onPathsDropped;
  final bool enableNativeDrop;

  @override
  State<LibraryDropZone> createState() => _LibraryDropZoneState();
}

class _LibraryDropZoneState extends State<LibraryDropZone> {
  bool _dragging = false;

  void _setDragging(bool value) {
    if (!mounted || _dragging == value) return;
    setState(() => _dragging = value);
  }

  Future<void> _handleDrop(PerformDropEvent event) async {
    _setDragging(false);
    final paths = <String>[];

    for (final item in event.session.items) {
      final reader = item.dataReader;
      if (reader == null || !reader.canProvide(Formats.fileUri)) continue;
      try {
        final uri = await _readFileUri(reader);
        if (uri == null || !uri.isScheme('file')) continue;
        paths.add(uri.toFilePath());
      } catch (_) {
        // Skip malformed or inaccessible drop items.
      }
    }

    final directories = resolveDroppedDirectories(paths);
    if (directories.isNotEmpty) widget.onPathsDropped(directories);
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.enableNativeDrop) return widget.child;
    return DropRegion(
      formats: <DataFormat>[Formats.fileUri],
      hitTestBehavior: HitTestBehavior.opaque,
      onDropEnter: (_) => _setDragging(true),
      onDropOver: (_) {
        _setDragging(true);
        return DropOperation.copy;
      },
      onDropLeave: (_) => _setDragging(false),
      onPerformDrop: _handleDrop,
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          widget.child,
          IgnorePointer(
            child: AnimatedOpacity(
              opacity: _dragging ? 1 : 0,
              duration: const Duration(milliseconds: 140),
              curve: Curves.easeOutCubic,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: const Color(0x66000000),
                  border: Border.all(
                    color: KanalibColors.accent.withValues(alpha: 0.65),
                    width: 1.5,
                  ),
                ),
                child: Center(
                  child: FrostedSurface(
                    borderRadius: const BorderRadius.all(Radius.circular(18)),
                    padding: const EdgeInsets.symmetric(
                      horizontal: 26,
                      vertical: 20,
                    ),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        const Icon(
                          Icons.download_rounded,
                          size: 28,
                          color: KanalibColors.accent,
                        ),
                        const SizedBox(height: 10),
                        const Text(
                          '松开以添加图库目录或图片',
                          style: TextStyle(
                            color: KanalibColors.ink,
                            fontSize: 14,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                        const SizedBox(height: 4),
                        Text(
                          '图片会自动使用其所在目录',
                          style: TextStyle(
                            color: KanalibColors.muted.withValues(alpha: 0.9),
                            fontSize: 11,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// Resolves dropped paths to project directories.
///
/// Directories are accepted directly; image files contribute their parent
/// directory. Duplicate directories are collapsed case-insensitively.
List<String> resolveDroppedDirectories(Iterable<String> paths) {
  final directories = <String, String>{};
  for (final rawPath in paths) {
    if (rawPath.trim().isEmpty) continue;
    final path = rawPath.trim();
    try {
      if (Directory(path).existsSync()) {
        directories.putIfAbsent(path.toLowerCase(), () => path);
        continue;
      }
      if (!File(path).existsSync()) continue;
      final extension = _extension(path);
      if (!_imageExtensions.contains(extension)) continue;
      final parent = File(path).parent.path;
      if (parent.isNotEmpty) {
        directories.putIfAbsent(parent.toLowerCase(), () => parent);
      }
    } catch (_) {
      // Ignore paths that cannot be resolved on this platform.
    }
  }
  return directories.values.toList(growable: false);
}

Future<Uri?> _readFileUri(DataReader reader) {
  final completer = Completer<Uri?>();
  try {
    final progress = reader.getValue<Uri>(
      Formats.fileUri,
      (value) {
        if (!completer.isCompleted) completer.complete(value);
      },
      onError: (_) {
        if (!completer.isCompleted) completer.complete(null);
      },
    );
    if (progress == null && !completer.isCompleted) completer.complete(null);
  } catch (_) {
    if (!completer.isCompleted) completer.complete(null);
  }
  return completer.future.timeout(
    const Duration(seconds: 2),
    onTimeout: () => null,
  );
}

/// Makes [child] draggable as a native file URI.
class DraggableImageWrapper extends StatelessWidget {
  const DraggableImageWrapper({
    super.key,
    required this.item,
    required this.child,
  });

  final WallItemDto item;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return DragItemWidget(
      allowedOperations: () => <DropOperation>[DropOperation.copy],
      dragItemProvider: (_) {
        final file = File(item.path);
        if (!file.existsSync()) return null;
        final dragItem = DragItem(suggestedName: _fileName(item.path));
        dragItem.add(Formats.fileUri(Uri.file(file.absolute.path)));
        return dragItem;
      },
      child: DraggableWidget(
        hitTestBehavior: HitTestBehavior.translucent,
        child: child,
      ),
    );
  }
}

/// Native context menu for a wall item.
Menu buildItemMenu(
  WallItemDto item, {
  required AppController controller,
  VoidCallback? onOpenDetail,
}) {
  final busy = controller.isBusy;
  final disabled = MenuActionAttributes(disabled: busy);

  void toastCopyImage() {
    unawaited(() async {
      final copied = await copyImageToClipboard(item);
      controller.showToast(copied ? '已复制图片' : '复制图片失败');
    }());
  }

  void toastCopyPath() {
    unawaited(() async {
      await copyPathToClipboard(item.path);
      controller.showToast('已复制路径');
    }());
  }

  return Menu(
    children: <MenuElement>[
      MenuAction(
        title: '打开详情',
        callback: onOpenDetail ?? () => controller.openDetailItem(item),
      ),
      MenuAction(title: '查找相似图', callback: () => controller.openSimilar(item)),
      MenuAction(
        title: '用默认程序打开',
        attributes: disabled,
        callback: () => unawaited(controller.openExternally(item)),
      ),
      MenuAction(
        title: '在资源管理器中显示',
        attributes: disabled,
        callback: () => unawaited(controller.revealInExplorer(item)),
      ),
      MenuSeparator(),
      MenuAction(
        title: item.favorite ? '取消收藏' : '收藏',
        state: item.favorite
            ? MenuActionState.checkOn
            : MenuActionState.checkOff,
        attributes: disabled,
        callback: () => unawaited(controller.toggleFavorite(item)),
      ),
      Menu(
        title: '标星',
        children: <MenuElement>[
          for (var star = 0; star <= 5; star += 1)
            MenuAction(
              title: star == 0 ? '清除星级' : '$star 星',
              state: item.star == star
                  ? MenuActionState.radioOn
                  : MenuActionState.radioOff,
              attributes: disabled,
              callback: () => unawaited(controller.setStar(item, star)),
            ),
        ],
      ),
      MenuSeparator(),
      MenuAction(title: '复制图片', callback: toastCopyImage),
      MenuAction(title: '复制路径', callback: toastCopyPath),
      MenuSeparator(),
      MenuAction(
        title: '移入回收站',
        attributes: MenuActionAttributes(disabled: busy, destructive: true),
        callback: () => unawaited(controller.trashItems(<WallItemDto>[item])),
      ),
      MenuAction(
        title: '从图库移除',
        attributes: MenuActionAttributes(disabled: busy, destructive: true),
        callback: () =>
            unawaited(controller.removeFromLibrary(<WallItemDto>[item])),
      ),
    ],
  );
}

String _fileName(String path) {
  final normalized = path.replaceAll('\\', '/');
  final slash = normalized.lastIndexOf('/');
  return slash < 0 ? normalized : normalized.substring(slash + 1);
}

String _extension(String path) {
  final name = _fileName(path);
  final dot = name.lastIndexOf('.');
  return dot < 0 ? '' : name.substring(dot).toLowerCase();
}

String? _firstExistingFile(List<String?> candidates) {
  for (final candidate in candidates) {
    if (candidate == null || candidate.isEmpty) continue;
    try {
      if (File(candidate).existsSync()) return candidate;
    } catch (_) {
      // Keep looking.
    }
  }
  return null;
}

bool _looksLikePng(Uint8List bytes) {
  const signature = <int>[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
  if (bytes.length < signature.length) return false;
  for (var index = 0; index < signature.length; index += 1) {
    if (bytes[index] != signature[index]) return false;
  }
  return true;
}

bool _looksLikeJpeg(Uint8List bytes) =>
    bytes.length >= 3 &&
    bytes[0] == 0xFF &&
    bytes[1] == 0xD8 &&
    bytes[2] == 0xFF;
