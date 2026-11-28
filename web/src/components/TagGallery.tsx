import { useMemo, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { tierUrl } from '../lib/assetUrl';
import { displayTag, formatCount } from '../lib/format';
import type { TierPaths } from '../source/types';
import './taggallery.css';

export interface TagEntry {
  name: string;
  category: string;
  categoryKey: string;
  count: number;
  coverId?: string;
}

export interface TagGalleryProps {
  entries: TagEntry[];
  paths: TierPaths;
  loading: boolean;
  onOpenTag: (tag: string) => void;
}

interface Section {
  key: string;
  label: string;
  entries: TagEntry[];
}

/** §2.2：类别顺序固定 通用 → 角色 → 作品 → 画师，其余（手动/元信息/分级）殿后。 */
const CATEGORY_ORDER = ['general', 'character', 'copyright', 'artist', 'manual', 'style', 'meta', 'rating'];

function categoryRank(key: string): number {
  const index = CATEGORY_ORDER.indexOf(key);
  return index < 0 ? CATEGORY_ORDER.length : index;
}

function groupByCategory(entries: TagEntry[]): Section[] {
  const map = new Map<string, Section>();
  for (const entry of entries) {
    const key = entry.categoryKey || 'other';
    const existing = map.get(key);
    if (existing) existing.entries.push(entry);
    else map.set(key, { key, label: entry.category || '其他', entries: [entry] });
  }
  const sections = [...map.values()];
  for (const section of sections) {
    section.entries.sort(
      (left, right) => right.count - left.count || left.name.localeCompare(right.name, 'zh-Hans-CN'),
    );
  }
  // 先按固定类别顺序排，未知类别按条目数兜底
  return sections.sort(
    (left, right) =>
      categoryRank(left.key) - categoryRank(right.key) || right.entries.length - left.entries.length,
  );
}

/** 标签卡的 roving 焦点：方向键交给网格里几何上最近的卡。 */
function focusTagNeighbor(event: ReactKeyboardEvent<HTMLButtonElement>): boolean {
  const key = event.key;
  if (key !== 'ArrowLeft' && key !== 'ArrowRight' && key !== 'ArrowUp' && key !== 'ArrowDown') {
    return false;
  }
  if (event.metaKey || event.ctrlKey || event.altKey) return false;
  const current = event.currentTarget;
  const rect = current.getBoundingClientRect();
  const centerX = rect.left + rect.width / 2;
  const centerY = rect.top + rect.height / 2;
  const cards = Array.from(document.querySelectorAll<HTMLElement>('.tagcard'));
  let best: { card: HTMLElement; score: number } | null = null;

  for (const card of cards) {
    if (card === current) continue;
    const box = card.getBoundingClientRect();
    if (box.width === 0 && box.height === 0) continue;
    const cardX = box.left + box.width / 2;
    const cardY = box.top + box.height / 2;
    const dx = cardX - centerX;
    const dy = cardY - centerY;
    let primary = 0;
    let secondary = 0;
    switch (key) {
      case 'ArrowRight':
        if (dx <= 4) continue;
        primary = dx;
        secondary = Math.abs(dy);
        break;
      case 'ArrowLeft':
        if (dx >= -4) continue;
        primary = -dx;
        secondary = Math.abs(dy);
        break;
      case 'ArrowDown':
        if (dy <= 4) continue;
        primary = dy;
        secondary = Math.abs(dx);
        break;
      case 'ArrowUp':
        if (dy >= -4) continue;
        primary = -dy;
        secondary = Math.abs(dx);
        break;
    }
    const score = primary + secondary * 0.6;
    if (!best || score < best.score) best = { card, score };
  }

  if (!best) return false;
  event.preventDefault();
  event.stopPropagation();
  best.card.focus({ preventScroll: true });
  return true;
}

/**
 * 第一层：标签总览。排版即界面——按类别分段，每段一条发丝线；
 * 每个标签用超大名字压在固定封面上，点进去才是这个标签的全部图片（第二层）。
 */
export function TagGallery({ entries, paths, loading, onOpenTag }: TagGalleryProps) {
  const [query, setQuery] = useState('');
  const [activeName, setActiveName] = useState<string | null>(null);
  const normalizedQuery = query.trim().toLowerCase();
  const allSections = useMemo(() => groupByCategory(entries), [entries]);
  const sections = useMemo(() => {
    if (!normalizedQuery) return allSections;
    const filtered = entries.filter((entry) => {
      const label = displayTag(entry.name).toLowerCase();
      return (
        label.includes(normalizedQuery) ||
        entry.name.toLowerCase().includes(normalizedQuery) ||
        entry.category.toLowerCase().includes(normalizedQuery) ||
        entry.categoryKey.toLowerCase().includes(normalizedQuery)
      );
    });
    return groupByCategory(filtered);
  }, [allSections, entries, normalizedQuery]);
  const filteredCount = sections.reduce((sum, section) => sum + section.entries.length, 0);
  const flatNames = useMemo(
    () => sections.flatMap((section) => section.entries.map((entry) => entry.name)),
    [sections],
  );
  const rovingName = activeName && flatNames.includes(activeName) ? activeName : flatNames[0] ?? null;

  const jumpToSection = (key: string) => {
    const node = document.getElementById('tags-group-' + key);
    if (!node) return;
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    node.scrollIntoView({ behavior: reduce ? 'auto' : 'smooth', block: 'start' });
  };

  return (
    <section className={loading ? 'tags tags--loading' : 'tags'} aria-busy={loading || undefined}>
      <header className="tags__head">
        <h1 className="tags__title">标签</h1>
        <p className="tags__sub">
          {loading ? '正在整理整个库…' : formatCount(entries.length) + ' 个标签'}
        </p>
      </header>

      <div className="tags__tools">
        <label className="tags__search">
          <span className="sr-only">筛选标签</span>
          <input
            type="search"
            value={query}
            placeholder="筛选标签、角色、作品…"
            aria-label="筛选标签"
            disabled={loading}
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
        <p className="tags__filter-count" aria-live="polite">
          {normalizedQuery
            ? `匹配 ${formatCount(filteredCount)} 个`
            : `共 ${formatCount(entries.length)} 个`}
        </p>
        {normalizedQuery ? (
          <button type="button" className="ghost tags__clear" onClick={() => setQuery('')}>
            清除
          </button>
        ) : null}
        {!normalizedQuery && allSections.length > 1 ? (
          <div className="tags__anchors" role="group" aria-label="标签类别">
            {allSections.map((section) => (
              <button
                key={section.key}
                type="button"
                className="tags__anchor"
                onClick={() => jumpToSection(section.key)}
              >
                {section.label}
                <span>{formatCount(section.entries.length)}</span>
              </button>
            ))}
          </div>
        ) : null}
      </div>

      {sections.map((section, sectionIndex) => {
        const headingId = 'tags-group-' + section.key;
        return (
          <section className="tags__group" key={section.key} aria-labelledby={headingId}>
            <div className="tags__group-head">
              <h2 className="tags__group-title" id={headingId}>
                {section.label}
              </h2>
              <span className="tags__group-rule" aria-hidden="true" />
              <span className="tags__group-count">{formatCount(section.entries.length)} 个</span>
            </div>
            <div className="tags__grid">
              {section.entries.map((entry, index) => {
                const animate = entries.length <= 300 || (sectionIndex === 0 && index < 60);
                return (
                  <button
                    key={entry.name}
                    type="button"
                    className={'tagcard' + (animate ? ' tagcard--enter' : '')}
                    style={animate ? { animationDelay: Math.min(320, index * 24) + 'ms' } : undefined}
                    data-tag={entry.name}
                    onClick={() => onOpenTag(entry.name)}
                    onFocus={() => setActiveName(entry.name)}
                    onKeyDown={focusTagNeighbor}
                    tabIndex={entry.name === rovingName ? 0 : -1}
                    title={displayTag(entry.name) + ' · ' + formatCount(entry.count) + ' 张'}
                  >
                    {entry.coverId ? (
                      <img
                        className="tagcard__img"
                        src={tierUrl(paths, 't256', entry.coverId)}
                        alt={displayTag(entry.name)}
                        loading="lazy"
                        decoding="async"
                        draggable={false}
                      />
                    ) : (
                      <span className="tagcard__blank" aria-hidden="true" />
                    )}
                    <span className="tagcard__shade" aria-hidden="true" />
                    <span className="tagcard__body">
                      <span className="tagcard__name">{displayTag(entry.name)}</span>
                      <span className="tagcard__meta">{formatCount(entry.count)} 张</span>
                    </span>
                  </button>
                );
              })}
            </div>
          </section>
        );
      })}

      {!loading && entries.length > 0 && sections.length === 0 ? (
        <div className="tags__empty">
          没有匹配的标签。
          <div className="tags__empty-actions">
            <button type="button" className="ghost" onClick={() => setQuery('')}>
              清除筛选
            </button>
          </div>
        </div>
      ) : null}

      {!loading && entries.length === 0 ? <p className="tags__empty">这个库里还没有标签。</p> : null}
    </section>
  );
}
