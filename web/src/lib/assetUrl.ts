import { apiUrl, dataUrl } from '../source/config';
import type { TierPaths, WallItem } from '../source/types';

type NetworkInformation = {
  saveData?: boolean;
  effectiveType?: string;
};

/** 省流或弱网时聚焦卡也退回 t512，避免移动首屏图片预算失控。 */
function budgetConstrained(): boolean {
  if (typeof navigator === 'undefined') return false;
  const connection = (navigator as Navigator & { connection?: NetworkInformation }).connection;
  if (!connection) return false;
  if (connection.saveData) return true;
  const type = connection.effectiveType;
  return type === 'slow-2g' || type === '2g' || type === '3g';
}

/** 档位前缀 + id + 扩展名 → 可 fetch 的 URL（相对数据根，不拼主机名）。 */
export function tierUrl(
  paths: TierPaths,
  tier: 't256' | 't512' | 't1024' | 't2048',
  id: string,
): string {
  return dataUrl(`${paths[tier]}${id}.jpg`);
}

/**
 * 原图 URL；`orig` 缺失时返回 null（契约 §4：缺省表示该条无原图）。
 * API 模式只有服务端声明 `original_proxy` 时才走签名回源端点；
 * 公网部署不开原图，调用方应隐藏入口。
 */
export function originalUrl(
  paths: TierPaths,
  item: WallItem,
  apiMode = false,
  originalProxy = false,
): string | null {
  if (!item.orig) return null;
  // API 模式公网 index 不提供原图；只有服务端显式声明代理时才给入口，
  // 否则不能退回静态 `data/o/`（那条路径在动态后端根本不存在）。
  if (apiMode) {
    return originalProxy ? apiUrl(`items/${item.id}/original`) : null;
  }
  if (!paths.original) return null;
  return dataUrl(`${paths.original}${item.id}.${item.orig}`);
}

/** 网格图：t256 优先，404 时回退 t512（契约 §6.2）。 */
export function gridSources(paths: TierPaths, item: WallItem): string[] {
  return [tierUrl(paths, 't256', item.id), tierUrl(paths, 't512', item.id)];
}

/** 详情页锐利档（低→高）。旧数据缺 `sharp` 时按 t1024 → t2048 逐档试探。 */
export function detailSharpSources(paths: TierPaths, item: WallItem): string[] {
  const sharp = item.sharp;
  if (sharp === undefined) {
    return [tierUrl(paths, 't1024', item.id), tierUrl(paths, 't2048', item.id)];
  }
  const sources: string[] = [];
  if (sharp >= 1024) sources.push(tierUrl(paths, 't1024', item.id));
  if (sharp >= 2048) sources.push(tierUrl(paths, 't2048', item.id));
  return sources;
}

/**
 * 网格 srcset：按卡片在屏幕上的实际显示宽度选档（相机缩放已经乘进 sizes）。
 * 普通网格上限 t512；t1024 只留给聚焦卡/详情，避免桌面首屏多拉数百万像素。
 */
export function gridImageAttrs(
  paths: TierPaths,
  item: WallItem,
  displayWidth: number,
): { srcSet: string; sizes: string } {
  const entries = [`${tierUrl(paths, 't256', item.id)} 256w`];
  if (displayWidth >= 240) {
    entries.push(`${tierUrl(paths, 't512', item.id)} 512w`);
  }
  return {
    srcSet: entries.join(', '),
    sizes: `${Math.max(1, Math.round(displayWidth))}px`,
  };
}

/** 聚焦卡：预览最高 t1024，t2048 留给详情放大，避免首页多拉半兆。 */
export function spotlightSources(paths: TierPaths, item: WallItem): string[] {
  const sources: string[] = [];
  const sharp = item.sharp;
  if (budgetConstrained()) return [tierUrl(paths, 't512', item.id)];
  if (sharp !== undefined && sharp >= 1024) sources.push(tierUrl(paths, 't1024', item.id));
  sources.push(tierUrl(paths, 't512', item.id));
  return sources;
}
