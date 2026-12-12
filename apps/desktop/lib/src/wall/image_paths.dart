import 'dart:io';

/// Returns the first candidate path that exists on disk.
///
/// When no candidate exists, the first non-empty candidate is returned so
/// callers can still surface a useful error path.
String firstExistingImagePath(Iterable<String?> candidates) {
  String? first;
  for (final candidate in candidates) {
    if (candidate == null || candidate.isEmpty) continue;
    first ??= candidate;
    if (File(candidate).existsSync()) return candidate;
  }
  return first ?? '';
}
