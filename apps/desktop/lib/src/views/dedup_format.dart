/// Human-readable byte counts used by the dedup surfaces.
String formatBytes(BigInt bytes) {
  final value = bytes.toDouble();
  if (value < 1024) return '${bytes.toInt()} B';
  const units = <String>['KB', 'MB', 'GB', 'TB'];
  var scaled = value / 1024;
  var unit = 0;
  while (scaled >= 1024 && unit < units.length - 1) {
    scaled /= 1024;
    unit += 1;
  }
  final digits = scaled >= 100 ? 0 : (scaled >= 10 ? 1 : 2);
  return '${scaled.toStringAsFixed(digits)} ${units[unit]}';
}

String dedupStatusLabel(String status) {
  return switch (status.trim().toLowerCase()) {
    'pending' => '待审核',
    'ignored' => '已忽略',
    'done' => '已完成',
    'related' => '相关',
    _ => status,
  };
}

String dedupKindLabel(String kind) {
  return kind == 'similar' ? '相似图片' : '精确重复';
}
