import '../rust/api/types.dart';

/// Formatting helpers mirrored from `web/src/lib/format.ts` and
/// `web/src/lib/itemDetail.ts` so the desktop chrome reads exactly like Web.
String fileNameOf(String path) {
  final parts = path.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty);
  return parts.isEmpty ? path : parts.last;
}

bool isOpaqueName(String base) {
  if (base.isEmpty) return false;
  if (RegExp(r'^\d{10,13}$').hasMatch(base)) return true;
  if (RegExp(r'^[a-f0-9]{16,}(?:[_-]raw)?$', caseSensitive: false).hasMatch(base)) {
    return true;
  }
  if (!RegExp(r'[0-9a-f]{12,}', caseSensitive: false).hasMatch(base)) {
    return false;
  }
  final outside = base
      .replaceAll(RegExp(r'[0-9a-f]{12,}', caseSensitive: false), '')
      .replaceAll(RegExp(r'[^a-z0-9]+', caseSensitive: false), '');
  return outside.length <= 10;
}

String _truncateMiddle(String value, {int head = 8, int tail = 6}) {
  if (value.length <= head + tail + 1) return value;
  return '${value.substring(0, head)}…${value.substring(value.length - tail)}';
}

String _compactToken(String token) {
  if (token.length > 24 &&
      RegExp(r'^[0-9a-f]+$', caseSensitive: false).hasMatch(token)) {
    return _truncateMiddle(token);
  }
  if (token.length > 28) return _truncateMiddle(token);
  return token;
}

String displayTitle(String name) {
  if (name.isEmpty) return '';
  final base = name
      .replaceFirst(
        RegExp(
          r'\.(?:avif|gif|heic|heif|jpe?g|png|tiff?|webp|bmp)$',
          caseSensitive: false,
        ),
        '',
      )
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  if (base.isEmpty) return name;
  return base.split(' ').map(_compactToken).join(' ');
}

String displayTag(String name) {
  if (name.isEmpty) return '';
  final value = name
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  return value.isEmpty ? name : value;
}

String displayGroup(String group) {
  if (group.isEmpty) return '未分组';
  final spaced = group
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  final match = RegExp(r'^([^:：]+)[:：]\s*(.+)$').firstMatch(spaced);
  if (match == null) return spaced.isEmpty ? group : spaced;
  return '${match.group(1)!.trim()} · ${match.group(2)!.trim()}';
}

String ratingLabel(String rating) {
  const labels = <String, String>{
    'G': 'G 一般',
    'S': 'S 敏感',
    'Q': 'Q 存疑',
    'E': 'E 限制',
  };
  final normalized = rating.trim().toUpperCase();
  return labels[normalized] ?? (normalized.isEmpty ? '未分级' : normalized);
}

String formatSize(int width, int height) {
  final left = width.round();
  final right = height.round();
  if (left <= 0 || right <= 0) return '—';

  int gcd(int a, int b) => b == 0 ? a : gcd(b, a % b);

  final divisor = gcd(left, right);
  final safe = divisor == 0 ? 1 : divisor;
  return '$left × $right（${left ~/ safe}:${right ~/ safe}）';
}

String formatDateTime(BigInt? seconds) {
  if (seconds == null) return '—';
  final value = seconds.toInt();
  if (value <= 0) return '—';
  final date = DateTime.fromMillisecondsSinceEpoch(value * 1000).toLocal();
  String pad(int part) => part.toString().padLeft(2, '0');
  return '${date.year}-${pad(date.month)}-${pad(date.day)} '
      '${pad(date.hour)}:${pad(date.minute)}';
}

String formatStars(int stars) {
  final count = stars.clamp(0, 5);
  return count == 0 ? '未评级' : '★' * count;
}

String formatCount(int value) {
  final negative = value < 0;
  final digits = value.abs().toString();
  final buffer = StringBuffer();
  for (var index = 0; index < digits.length; index++) {
    if (index > 0 && (digits.length - index) % 3 == 0) buffer.write(',');
    buffer.write(digits[index]);
  }
  return '${negative ? '-' : ''}$buffer';
}

/// Hero caption/title: highest-confidence character · copyright, then artist,
/// then the cleaned filename (mirrors `heroTitleOf` in Web).
String heroTitleOf(WallItemDto item) {
  var character = '';
  var copyright = '';
  var artist = '';
  var characterScore = -1.0;
  var copyrightScore = -1.0;
  var artistScore = -1.0;
  for (final tag in item.tags) {
    final category = tag.manual ? 'manual' : tag.category;
    if (category == 'character' && tag.score > characterScore) {
      character = tag.name;
      characterScore = tag.score;
    } else if (category == 'copyright' && tag.score > copyrightScore) {
      copyright = tag.name;
      copyrightScore = tag.score;
    } else if (category == 'artist' && tag.score > artistScore) {
      artist = tag.name;
      artistScore = tag.score;
    }
  }
  final char = displayTag(character);
  final copy = displayTag(copyright);
  if (char.isNotEmpty &&
      copy.isNotEmpty &&
      char.toLowerCase() != copy.toLowerCase()) {
    return '$char · $copy';
  }
  if (char.isNotEmpty || copy.isNotEmpty) {
    return char.isNotEmpty ? char : copy;
  }
  if (artist.isNotEmpty) return displayTag(artist);
  final name = fileNameOf(item.path);
  final base = name.replaceFirst(RegExp(r'\.[^.]+$'), '');
  return isOpaqueName(base) ? '未命名作品' : displayTitle(name);
}
