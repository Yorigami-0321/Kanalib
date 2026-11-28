import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BucketGallery, type BucketEntry } from './components/BucketGallery';
import { GestureDebug } from './components/GestureDebug';
import { Detail } from './components/Detail';
import { Sidebar, type RailView, type SortMode } from './components/Sidebar';
import { TagGallery, type TagEntry } from './components/TagGallery';
import { WallView, type WallControls } from './components/Wall';
import { accentOf, blendAccents } from './lib/accent';
import { tierUrl } from './lib/assetUrl';
import { beginExpand, containRect, flyImage, type Rect } from './lib/expand';
import { categoryLabel, displayGroup, displayTag, formatCount, ratingLabel } from './lib/format';
import {
  detailHref,
  favHref,
  favsHref,
  groupHref,
  groupsHref,
  navigate,
  parseUiParams,
  ratingHref,
  ratingsHref,
  replaceNavigate,
  tagHref,
  tagsHref,
  useRoute,
  useUiParamsSync,
  wallHref,
  writeUiParams,
  type Route,
  type UiParams,
} from './lib/router';
import { INSPECTOR_WIDTH, readLayoutMetrics } from './lib/layout';
import { appendShuffled, hashString } from './lib/shuffle';
import { createSource } from './source';
import {
  buildRecords,
  EMPTY_FILTERS,
  filterItems,
  filterSignature,
  foldSearchTerm,
  isFilterActive,
  matchesRecord,
  parseQuery,
  type FilterState,
  type SearchIndexPhase,
} from './state/filters';
import { useWall } from './state/useWall';
import type {
  ItemNeighbors,
  SearchRecord,
  TagFacet,
  WallItem,
  WallQuery,
} from './source/types';

const EMPTY_TAGS: TagFacet[] = [];
const RATING_ORDER = ['G', 'S', 'Q', 'E'];
const FALLBACK_ACCENT = '#8f8f92';

/**
 * 标签图少于这个数就回退有限世界：无界空间会循环铺同一组图，
 * 图片太少时视觉上就是「一张图铺满」，比留白更难读。8 张约能撑起一屏三列。
 */
const INFINITE_MIN_TAG_ITEMS = 8;

/** 焦点归位的最大重试帧数：从详情返回聚焦时相机要 360ms 居中，卡才进可见集合；30 帧约 500ms。 */
const FOCUS_RETRY_FRAMES = 30;

/** 二级墙：这些路由共用「筛选后的一组图 + 标题」形态。 */
const WALL_VIEWS = new Set(['tag', 'fav', 'rating', 'group']);

/** 第一层总览页：先出目录/封面，剩余分片空闲再补。 */
const OVERVIEW_VIEWS = new Set(['tags', 'favs', 'ratings', 'groups']);

type IdleHandle = { kind: 'idle' | 'timeout'; id: number };

/** 首屏画完后再补拉剩余分片；没有 requestIdleCallback 的浏览器退回短延时。 */
function scheduleIdle(callback: () => void): IdleHandle {
  if (typeof window.requestIdleCallback === 'function') {
    return {
      kind: 'idle',
      id: window.requestIdleCallback(callback, { timeout: 1200 }),
    };
  }
  return { kind: 'timeout', id: window.setTimeout(callback, 180) };
}

function cancelIdle(handle: IdleHandle) {
  if (handle.kind === 'idle') window.cancelIdleCallback(handle.id);
  else window.clearTimeout(handle.id);
}

function sortItems(items: readonly WallItem[], mode: SortMode): WallItem[] {
  if (mode === 'random') return [...items];
  const copy = [...items];
  if (mode === 'name') copy.sort((left, right) => left.n.localeCompare(right.n, 'zh-Hans-CN'));
  else if (mode === 'stars') copy.sort((left, right) => right.st - left.st || right.mtime - left.mtime);
  else copy.sort((left, right) => right.mtime - left.mtime);
  return copy;
}

/**
 * 把当前路由 + 搜索框 + 排序映射成服务端查询。
 * 详情/缺失页不重置列表：详情只单条补取，前后翻页沿用进入前的列表。
 */
function serverQueryFor(
  route: Route,
  filters: FilterState,
  sort: SortMode,
  seed: number,
): WallQuery | null {
  if (route.view === 'detail' || route.view === 'notfound') return null;
  const query: WallQuery = {};
  switch (route.view) {
    case 'tag':
      query.tag = route.tag;
      break;
    case 'fav':
      query.fav = true;
      break;
    case 'rating':
      query.rating = route.rating;
      break;
    case 'group':
      query.group = route.group;
      break;
    default:
      break;
  }
  const text = filters.query.trim();
  if (text.length > 0) query.q = text;
  if (sort === 'name') {
    query.sort = 'name';
    query.order = 'asc';
  } else if (sort === 'stars') {
    query.sort = 'star';
    query.order = 'desc';
  } else if (sort === 'time') {
    query.sort = 'updated';
    query.order = 'desc';
  } else {
    query.sort = 'random';
    query.seed = seed;
  }
  return query;
}

/**
 * 应用外壳：左侧黑白"缝" + 一张可以拖拽平移的图片空间。
 * 页面：首页随机墙；标签/收藏/分级/分组四套「封面总览 → 二级墙」；详情。
 */
export function App() {
  const [source] = useState(() => createSource());
  const wall = useWall(source);
  const route = useRoute();
  /** 服务端筛选/计数可用；静态源没有 capabilities，永远走内存逻辑。 */
  const serverMode = Boolean(source.capabilities?.server_filter);

  const [filters, setFilters] = useState<FilterState>(() => ({
    query: parseUiParams(window.location.hash).q,
  }));
  const [sort, setSort] = useState<SortMode>(() => parseUiParams(window.location.hash).sort);
  const [detailItem, setDetailItem] = useState<WallItem | null>(null);
  const [detailNeighbors, setDetailNeighbors] = useState<
    (ItemNeighbors & { id: string }) | null
  >(null);
  const [detailMissing, setDetailMissing] = useState(false);
  const [allLoaded, setAllLoaded] = useState(false);
  /** 静态筛选：命中的分片已全部到齐（与“全库到齐”不同）。 */
  const [selectionComplete, setSelectionComplete] = useState(false);
  const [selectionFailed, setSelectionFailed] = useState(false);
  const [focusItems, setFocusItems] = useState<WallItem[]>([]);
  const [summaryId, setSummaryId] = useState<string | null>(null);
  const [spotlightItem, setSpotlightItem] = useState<WallItem | null>(null);
  /** 被点实例在 items 里的下标；同一张图出现两次时用它区分聚焦对象。 */
  const [spotlightIndex, setSpotlightIndex] = useState<number | null>(null);
  const [spotlightAnchor, setSpotlightAnchor] = useState<{ x: number; y: number } | null>(null);
  /** 被点卡片在点击瞬间的世界矩形：聚焦重排以它为锚，图片不会被搬到固定英雄位。 */
  const [spotlightRect, setSpotlightRect] = useState<Rect | null>(null);
  const [detailInfoHidden, setDetailInfoHidden] = useState(false);
  const [detailSheetOpen, setDetailSheetOpen] = useState(
    () => typeof window === 'undefined' || window.innerWidth > 900,
  );
  const [playing, setPlaying] = useState(false);
  const [immersive, setImmersive] = useState(false);
  const [mono, setMono] = useState(() => parseUiParams(window.location.hash).mono);
  const [matte, setMatte] = useState(() => parseUiParams(window.location.hash).matte);
  /** 搜索索引：首屏不拉；第一次需要搜索时才取，404/未就绪静默退回文件名搜索。 */
  const [searchPhase, setSearchPhase] = useState<SearchIndexPhase>('idle');
  const [searchRecords, setSearchRecords] = useState<ReadonlyMap<string, SearchRecord> | null>(null);
  const searchRequested = useRef(false);
  const [layout, setLayout] = useState(readLayoutMetrics);
  const [orderSeed] = useState(() => Math.floor(Math.random() * 0x7fffffff));
  const gestureDebug = useMemo(
    () => typeof window !== 'undefined' && new URLSearchParams(window.location.search).has('gestures'),
    [],
  );
  // 详情页仍保留进入前那条列表的页签高亮（详情本身没有页签）。
  const [railView, setRailView] = useState<RailView>('home');

  const scrollMemo = useRef(0);
  const previousRoute = useRef(route);
  const listHref = useRef(wallHref());
  // 焦点要还给谁：记录最近一次从墙上 / 详情里进入详情的条目 id。
  const returnFocusId = useRef<string | null>(null);
  const routeViewRef = useRef(route.view);
  /** 深链定位：记录「这个 id 探测到第几个分片」，纯 sync 不再触发新一轮 findItem。 */
  const detailProbe = useRef<{ id: string; loaded: number } | null>(null);
  const orderCache = useRef<{ source: readonly WallItem[]; list: WallItem[] }>({ source: [], list: [] });
  /** 筛选分片选择的去重键与代号；换筛选时丢弃上一轮结果。 */
  const selectionKeyRef = useRef('');
  const selectionRun = useRef(0);
  /** 进入详情前最后一条列表查询；深链没有列表时为空（默认排序）。 */
  const listQueryRef = useRef<WallQuery | null>(null);
  const wallRef = useRef(wall);
  const wallControls = useRef<WallControls | null>(null);
  wallRef.current = wall;

  useEffect(() => {
    if (!spotlightItem) {
      setSpotlightIndex(null);
      setSpotlightAnchor(null);
      setSpotlightRect(null);
    }
  }, [spotlightItem]);

  // 总览页（标签/收藏/分级/分组）不是画布：从详情/墙直接改 hash 过来时，
  // 残留的聚焦检查器会盖住封面墙，这里统一收掉。二级墙（tag/fav/rating/group）保留聚焦。
  useEffect(() => {
    if (route.view === 'tags' || route.view === 'favs' || route.view === 'ratings' || route.view === 'groups') {
      setSpotlightItem(null);
      setSummaryId(null);
    }
  }, [route.view]);

  useEffect(() => {
    const onResize = () => setLayout(readLayoutMetrics());
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  // N：单色预览（参考 Harry Atkins 的 Monochrome 模式）。输入框内让行。
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      if (event.key !== 'n' && event.key !== 'N') return;
      const target = event.target as Element | null;
      if (target?.closest('input, textarea, select, [contenteditable="true"]')) return;
      event.preventDefault();
      setMono((value) => !value);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  // 搜索索引按需加载：打开搜索框或开始输入时才取，首屏不阻塞；
  // 失败（404/离线/结构不合约）只降级，不写 console。
  const requestSearchIndex = useCallback(() => {
    if (searchRequested.current) return;
    searchRequested.current = true;
    // API 源由服务端搜索；没有静态搜索索引可拉。
    if (!source.loadSearchIndex) {
      setSearchPhase(source.capabilities?.server_search ? 'ready' : 'unavailable');
      return;
    }
    setSearchPhase('loading');
    void source.loadSearchIndex().then((data) => {
      if (!data) {
        setSearchPhase('unavailable');
        return;
      }
      setSearchRecords(data.records);
      setSearchPhase('ready');
    });
  }, [source]);

  useEffect(() => {
    if (filters.query.trim().length > 0) requestSearchIndex();
  }, [filters.query, requestSearchIndex]);

  // 静态筛选墙不需要全库分片，但需要 search-index 把标签/分组/分级命中行映射回分片。
  // 索引体积远小于分片总量，且只加载一次。
  useEffect(() => {
    if (serverMode) return;
    if (
      route.view === 'tag' ||
      route.view === 'group' ||
      route.view === 'rating' ||
      route.view === 'tags' ||
      route.view === 'groups' ||
      route.view === 'ratings'
    ) {
      requestSearchIndex();
    }
  }, [serverMode, route.view, requestSearchIndex]);

  // 浏览状态写进 hash query：replace 不产生历史条目，刷新/分享即可恢复。
  useEffect(() => {
    writeUiParams({ q: filters.query, sort, mono, matte });
  }, [filters.query, sort, mono, matte]);

  // 前进/后退或手改地址：把 URL 上的 q/sort/mono/matte 喂回状态。
  const applyUiParams = useCallback((ui: UiParams) => {
    setFilters({ query: ui.q });
    setSort(ui.sort);
    setMono(ui.mono);
    setMatte(ui.matte);
  }, []);
  useUiParamsSync(applyUiParams);

  // API 模式：路由/搜索/排序变化先 setQuery，再由 useWall.reset 清空并拉第一页。
  // 详情页不重置（只看 fetchItem 与进入前的列表）。
  const serverQuery = useMemo(
    () => (serverMode ? serverQueryFor(route, filters, sort, orderSeed) : null),
    [serverMode, route, filters, sort, orderSeed],
  );
  const serverQueryKey = serverQuery ? JSON.stringify(serverQuery) : '';
  const appliedServerQuery = useRef('');
  useEffect(() => {
    if (!serverQuery || serverQueryKey === appliedServerQuery.current) return;
    appliedServerQuery.current = serverQueryKey;
    listQueryRef.current = serverQuery;
    void wall.reset(serverQuery);
  }, [serverQuery, serverQueryKey, wall.reset]);

  // 服务端搜索就绪：搜索面板不再提示“索引不可用”。
  useEffect(() => {
    if (serverMode) setSearchPhase('ready');
  }, [serverMode]);

  const detailId = route.view === 'detail' ? route.id : null;
  const queryActive = isFilterActive(filters);
  const routeFiltered = WALL_VIEWS.has(route.view);

  const orderedItems = useMemo(() => {
    // API 模式的服务端排序已经生效，只对 random 做一次稳定的视觉洗牌。
    if (serverMode && sort !== 'random') return wall.items.slice();
    const cache = orderCache.current;
    if (cache.source === wall.items) return cache.list;
    const previous = cache.source;
    const restarted =
      wall.items.length < previous.length || (previous.length === 0 && cache.list.length > 0);
    if (restarted) {
      const fresh = appendShuffled([], wall.items, orderSeed);
      orderCache.current = { source: wall.items, list: fresh };
      return fresh;
    }
    const incoming = wall.items.slice(previous.length);
    const next = appendShuffled(cache.list, incoming, orderSeed);
    orderCache.current = { source: wall.items, list: next };
    return next;
  }, [wall.items, orderSeed, serverMode, sort]);

  /** 当前路由的第一层筛选：标签/收藏/分级/分组各自独立一条路径（Q8）。 */
  const baseItems = useMemo(() => {
    if (serverMode) return orderedItems;
    switch (route.view) {
      case 'tag':
        return orderedItems.filter((item) => item.tags.some((tag) => tag[0] === route.tag));
      case 'fav':
        return orderedItems.filter((item) => item.fav);
      case 'rating':
        return orderedItems.filter((item) => item.rt === route.rating);
      case 'group':
        return orderedItems.filter((item) => item.group === route.group);
      default:
        return orderedItems;
    }
  }, [orderedItems, route, serverMode]);

  // 静态模式搜索索引缺失/未就绪时，用已加载条目派生一份轻量索引；
  // 只在查询激活时构建，索引就绪后立即让位给全库索引。
  const lightweightRecords = useMemo(
    () => (searchRecords || !queryActive ? null : buildRecords(baseItems)),
    [searchRecords, baseItems, queryActive],
  );

  const shown = useMemo(() => {
    // 服务端已完成筛选/搜索/排序，不能再拿静态 search-index 语义二次过滤。
    if (serverMode) return orderedItems;
    return sortItems(filterItems(baseItems, filters, searchRecords ?? lightweightRecords), sort);
  }, [
    baseItems,
    filters,
    searchRecords,
    lightweightRecords,
    sort,
    serverMode,
    orderedItems,
  ]);

  // 详情页的浏览序列跟用户当前看到的墙（筛后+排序后）一致。
  const detailBrowseItems = useMemo(() => {
    if (!detailItem) return orderedItems;
    const visible = shown.some((entry) => entry.id === detailItem.id);
    let list = visible ? shown.slice() : [detailItem];
    const neighbors = detailNeighbors?.id === detailItem.id ? detailNeighbors : null;
    const prev = neighbors?.prev;
    const next = neighbors?.next;
    if (prev && !list.some((entry) => entry.id === prev.id)) {
      list = [prev, ...list];
    }
    if (next && !list.some((entry) => entry.id === next.id)) {
      list = [...list, next];
    }
    return list;
  }, [detailItem, shown, orderedItems, detailNeighbors]);

  // 检查器只在详情页出现（双击放大后）：单击聚焦不再带信息面板，
  // 墙面上也没有右侧/底部让位（反馈问题 2）。
  const inspectorItem = detailItem && !detailInfoHidden ? detailItem : null;
  const inspectorOpen = Boolean(inspectorItem);

  const filtered = queryActive || routeFiltered;
  const total = wall.index?.count ?? wall.items.length;
  const facetTags = wall.index?.facets?.tags ?? EMPTY_TAGS;

  const groups = useMemo(() => {
    if (route.view !== 'group' && route.view !== 'groups') return [];
    const fromIndex = wall.index?.facets?.groups;
    if (fromIndex && fromIndex.length > 0) return fromIndex;
    if (searchRecords) {
      const seen = new Set<string>();
      for (const record of searchRecords.values()) if (record.group) seen.add(record.group);
      return [...seen].sort();
    }
    const seen = new Set<string>();
    for (const item of wall.items) if (item.group) seen.add(item.group);
    return [...seen].sort();
  }, [route.view, wall.index, wall.items, searchRecords]);

  /** 标签封面：确定性 + 段内不相邻重复。规则见 photo-wall-status.md §7。 */
  const tagEntries = useMemo<TagEntry[]>(() => {
    if (route.view !== 'tag' && route.view !== 'tags') return [];
    const byTag = new Map<string, string[]>();
    if (searchRecords) {
      // 搜索索引覆盖整库且含 id，封面不必等分片到齐。
      for (const record of searchRecords.values()) {
        for (const tag of record.tags) {
          const list = byTag.get(tag);
          if (list) list.push(record.id);
          else byTag.set(tag, [record.id]);
        }
      }
    } else {
      for (const item of wall.items) {
        for (const tag of item.tags) {
          const list = byTag.get(tag[0]);
          if (list) list.push(item.id);
          else byTag.set(tag[0], [item.id]);
        }
      }
    }
    const ordered = facetTags
      .map((facet) => ({
        name: facet.name,
        category: categoryLabel(facet.category),
        categoryKey: facet.category,
        count: facet.count,
        candidates: (
          byTag.get(searchRecords ? foldSearchTerm(facet.name) : facet.name) ?? []
        ).slice().sort(),
        fallbackCover: facet.cover,
      }))
      .sort((left, right) => right.count - left.count || left.name.localeCompare(right.name, 'zh-Hans-CN'));

    const used = new Map<string, Map<string, number>>();
    const prev = new Map<string, string>();
    const covers = new Map<string, string>();
    for (const entry of ordered) {
      if (entry.candidates.length === 0) {
        // API 模式 facets 自带代表图；静态模式仍等条目到达后再定封面。
        if (entry.fallbackCover) covers.set(entry.name, entry.fallbackCover);
        continue;
      }
      const key = entry.categoryKey || 'other';
      let counts = used.get(key);
      if (!counts) {
        counts = new Map();
        used.set(key, counts);
      }
      const offset = hashString(entry.name) % entry.candidates.length;
      const rotated = entry.candidates.slice(offset).concat(entry.candidates.slice(0, offset));
      const pool = rotated.filter((id) => id !== prev.get(key));
      const usable = pool.length > 0 ? pool : rotated;
      let pick = usable[0];
      let pickUses = counts.get(pick) ?? 0;
      for (const id of usable) {
        const uses = counts.get(id) ?? 0;
        if (uses < pickUses) {
          pick = id;
          pickUses = uses;
        }
      }
      counts.set(pick, pickUses + 1);
      prev.set(key, pick);
      covers.set(entry.name, pick);
    }

    return ordered.map((entry) => ({
      name: entry.name,
      category: entry.category,
      categoryKey: entry.categoryKey,
      count: entry.count,
      coverId: covers.get(entry.name) ?? entry.fallbackCover,
    }));
  }, [route.view, wall.items, facetTags, searchRecords]);

  /** 收藏/分级/分组的第一层：计数与封面取原始加载顺序（mtime 降序），刷新稳定。 */
  const favEntries = useMemo<BucketEntry[]>(() => {
    if (route.view !== 'fav' && route.view !== 'favs') return [];
    const items = wall.items.filter((item) => item.fav);
    return [
      {
        key: 'fav',
        label: '收藏',
        count: wall.index?.stats?.favorite ?? items.length,
        coverId: items[0]?.id,
        href: favHref(),
      },
    ];
  }, [route.view, wall.items, wall.index]);

  const ratingEntries = useMemo<BucketEntry[]>(() => {
    if (route.view !== 'rating' && route.view !== 'ratings') return [];
    const counts = new Map<string, number>();
    const covers = new Map<string, string>();
    if (searchRecords) {
      for (const record of searchRecords.values()) {
        if (!record.rating) continue;
        counts.set(record.rating, (counts.get(record.rating) ?? 0) + 1);
        if (!covers.has(record.rating)) covers.set(record.rating, record.id);
      }
    }
    return RATING_ORDER.map((rating) => {
      const items = wall.items.filter((item) => item.rt === rating);
      return {
        key: rating,
        label: ratingLabel(rating),
        count: searchRecords
          ? counts.get(rating.toLowerCase()) ?? 0
          : wall.index?.stats?.ratings[rating] ?? items.length,
        coverId: searchRecords ? covers.get(rating.toLowerCase()) : items[0]?.id,
        href: ratingHref(rating),
      };
    });
  }, [route.view, wall.items, wall.index, searchRecords]);

  const groupEntries = useMemo<BucketEntry[]>(() => {
    if (route.view !== 'group' && route.view !== 'groups') return [];
    const details = wall.index?.facets?.group_details;
    if (details && details.length > 0) {
      return details.map((group) => ({
        key: group.name,
        label: displayGroup(group.name),
        count: group.count,
        coverId: group.cover,
        href: groupHref(group.name),
      }));
    }
    if (searchRecords) {
      const counts = new Map<string, number>();
      const covers = new Map<string, string>();
      for (const record of searchRecords.values()) {
        if (!record.group) continue;
        counts.set(record.group, (counts.get(record.group) ?? 0) + 1);
        if (!covers.has(record.group)) covers.set(record.group, record.id);
      }
      return groups.map((group) => {
        const key = foldSearchTerm(group);
        return {
          key: group,
          label: displayGroup(group),
          count: counts.get(key) ?? 0,
          coverId: covers.get(key),
          href: groupHref(group),
        };
      });
    }
    return (
      groups.map((group) => {
        const items = wall.items.filter((item) => item.group === group);
        return {
          key: group,
          label: displayGroup(group),
          count: items.length,
          coverId: items[0]?.id,
          href: groupHref(group),
        };
      })
    );
  }, [route.view, groups, wall.items, wall.index, searchRecords]);

  /** 角标用的「标签 → 张数」：来自 index.facets；facets 没到齐时角标只显示标签名。 */
  const tagCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const facet of facetTags) map.set(facet.name, facet.count);
    return map;
  }, [facetTags]);

  // 分片全部到齐（或已无下一片）：此时已加载集合即全量，可当作计数兜底。
  // 不用 allLoaded 单指标：它比快照晚一帧，会让标签模式多闪一次。
  // API 模式没有“全量分片”概念：index 到达即视为计数/facets 完整。
  const atEnd = !wall.hasMore && wall.phase === 'end';
  const dataComplete = serverMode
    ? Boolean(wall.index)
    : allLoaded || atEnd;

  // 标签规模决定用不用无界空间：facets 是发布时算好的全量计数，index 到达即可用；
  // facets 缺这个标签时才退回已加载集合，且等全量到位后再采用，
  // 避免把加载中途偏小的计数当成结论、让世界模式来回翻转。
  const tagItemCount =
    route.view === 'tag'
      ? tagCounts.get(route.tag) ??
        (serverMode ? total : dataComplete ? baseItems.length : null)
      : null;

  // 无界空间：首页随机墙 + 图片足够多的单个标签随机墙。标签页四周补图，
  // 否则点顶部一行时上方留出大片空缺；图片太少的标签回退有限世界，
  // 避免同一张图循环铺满。显式排序、搜索、收藏/分级/分组墙保持有限世界。
  const infiniteWall =
    !serverMode &&
    (route.view === 'wall' ||
      (route.view === 'tag' &&
        (tagItemCount === null || tagItemCount >= INFINITE_MIN_TAG_ITEMS))) &&
    !queryActive &&
    sort === 'random';

  // 静态筛选不必拉全库：search-index 的行序与分片顺序一致，先把命中行映射回分片号。
  // 首页/标签随机墙是无界的，只取前几个命中分片循环展示；有限墙取全部命中分片。
  const shardMapComplete = useMemo(() => {
    if (!searchRecords || searchRecords.size === 0) return false;
    for (const record of searchRecords.values()) {
      if (record.shard < 0) return false;
    }
    return true;
  }, [searchRecords]);

  const selectiveRoute =
    !serverMode &&
    Boolean(source.loadShards) &&
    Boolean(wall.index) &&
    route.view !== 'detail' &&
    route.view !== 'notfound' &&
    (queryActive
      ? route.view !== 'fav'
      : route.view === 'tag' || route.view === 'group' || route.view === 'rating');

  const selectiveHold =
    selectiveRoute && !searchRecords && searchPhase !== 'unavailable';

  // 标签/分组/分级总览的计数和封面都能从 search-index 直接得到，不需要分片。
  const overviewRoute =
    route.view === 'tags' || route.view === 'groups' || route.view === 'ratings';
  const overviewFromIndex = Boolean(searchRecords) && overviewRoute;
  const overviewHold =
    !serverMode && overviewRoute && !searchRecords && searchPhase !== 'unavailable';

  const selection = useMemo(() => {
    if (!selectiveRoute || !shardMapComplete || !searchRecords) return null;
    const terms = queryActive ? parseQuery(filters.query) : [];
    if (queryActive && terms.length === 0) return null;
    const tag = route.view === 'tag' ? foldSearchTerm(route.tag) : '';
    const group = route.view === 'group' ? foldSearchTerm(route.group) : '';
    const rating = route.view === 'rating' ? route.rating.toLowerCase() : '';
    const shards = new Set<number>();
    let count = 0;
    for (const record of searchRecords.values()) {
      if (tag && !record.tags.includes(tag)) continue;
      if (group && record.group !== group) continue;
      if (rating && record.rating !== rating) continue;
      if (terms.length > 0 && !matchesRecord(record, terms)) continue;
      count += 1;
      if (record.shard >= 0) shards.add(record.shard);
    }
    const ordered = [...shards].sort((left, right) => left - right);
    // 只有真正的无界墙才截断；有限搜索结果必须保留全部命中分片。
    const capSelection = infiniteWall && (route.view !== 'tag' || tagItemCount !== null);
    return { shards: capSelection ? ordered.slice(0, 2) : ordered, count };
  }, [
    selectiveRoute,
    shardMapComplete,
    searchRecords,
    queryActive,
    filters.query,
    route,
    infiniteWall,
    tagItemCount,
  ]);

  const neededShards = selection?.shards ?? null;
  const selectiveCount = selection?.count ?? null;
  const selectiveActive = neededShards !== null && !selectionFailed;
  const selectionKey = selection ? `s:${selection.shards.join(',')}` : '';

  useEffect(() => {
    if (!selection) {
      selectionKeyRef.current = '';
      selectionRun.current += 1;
      setSelectionComplete(false);
      setSelectionFailed(false);
      setAllLoaded(false);
      return;
    }
    if (selectionKeyRef.current === selectionKey) return;
    selectionKeyRef.current = selectionKey;
    selectionRun.current += 1;
    const run = selectionRun.current;
    setSelectionComplete(false);
    setSelectionFailed(false);
    setAllLoaded(false);
    void wall
      .loadShards(selection.shards)
      .then(() => {
        if (run !== selectionRun.current) return;
        setSelectionComplete(true);
        setAllLoaded(true);
      })
      .catch(() => {
        if (run !== selectionRun.current) return;
        setSelectionFailed(true);
        setAllLoaded(false);
      });
  }, [selection, selectionKey, wall.loadShards]);

  // 世界模式也算进 resetKey：异常情况下（index 晚到、facets 缺失）模式切换时
  // 让相机按新世界重新定位，不会带着另一种坐标系的偏移进入画面。
  const signature =
    route.view +
    ':' +
    ('tag' in route ? route.tag : '') +
    ':' +
    ('rating' in route ? route.rating : '') +
    ':' +
    ('group' in route ? route.group : '') +
    '|' +
    filterSignature(filters) +
    '|' +
    sort +
    '|' +
    (infiniteWall ? 'infinite' : 'finite');

  // 静态筛选/搜索与标签/分组/分级总览优先用 search-index；只有索引不可用、
  // 收藏（索引不含 fav）或需要完整有限世界时才退回全量。
  // 无界墙只循环已加载池，不再后台拉全库。
  // 首页随机墙没有筛选，循环首片即可；标签墙只有 search-index 可用时才走命中分片，
  // 否则仍要全量分片才能收集完整标签结果。
  const canStopAllLoad = infiniteWall && route.view === 'wall';
  const needAll =
    !serverMode &&
    route.view !== 'detail' &&
    route.view !== 'notfound' &&
    !selectiveActive &&
    !selectiveHold &&
    !overviewHold &&
    !overviewFromIndex &&
    !canStopAllLoad;
  useEffect(() => {
    if (!needAll || allLoaded) return;
    if (wall.phase === 'boot' || wall.phase === 'loading' || wall.phase === 'error') return;
    if (!wall.hasMore) {
      setAllLoaded(true);
      return;
    }
    if (infiniteWall || OVERVIEW_VIEWS.has(route.view)) {
      // 首页/大标签随机墙首屏已经出图；总览页也已从 index.facets 出目录。
      // 剩余分片让出首帧后再补，避免全库拉取和封面请求抢主线程。
      const handle = scheduleIdle(() => wall.loadMore());
      return () => cancelIdle(handle);
    }
    wall.loadMore();
  }, [
    needAll,
    allLoaded,
    wall.hasMore,
    wall.phase,
    wall.loadedShards,
    wall.loadMore,
    infiniteWall,
    route.view,
    serverMode,
  ]);

  useEffect(() => {
    if (wall.loadedShards === 0) {
      setAllLoaded(false);
      selectionKeyRef.current = '';
      selectionRun.current += 1;
    }
  }, [wall.loadedShards]);

  useEffect(() => {
    if (!detailId) {
      detailProbe.current = null;
      setDetailItem(null);
      setDetailMissing(false);
      return;
    }
    const local = wall.items.find((item) => item.id === detailId);
    if (local) {
      setDetailItem(local);
      setDetailMissing(false);
      return;
    }
    setDetailItem(null);
    // 同一深链、分片数没变：停在当前缺失页，不再发起 findItem。
    // 否则「找不到 → sync 换 items 引用 → effect 重跑 → 再找不到」会无限循环。
    const probe = detailProbe.current;
    if (probe && probe.id === detailId && probe.loaded === wall.loadedShards) {
      if (!wall.hasMore && wall.phase !== 'error') setDetailMissing(true);
      return;
    }
    detailProbe.current = { id: detailId, loaded: wall.loadedShards };
    setDetailMissing(false);
    let alive = true;
    void wallRef.current.findItem(detailId).then((found) => {
      if (!alive) return;
      if (found) {
        setDetailItem(found);
        setDetailMissing(false);
      } else {
        setDetailMissing(true);
      }
    });
    return () => {
      alive = false;
    };
  }, [detailId, wall.items, wall.loadedShards, wall.hasMore, wall.phase]);

  // API 模式：按 id 单独取前后条目，避免深链只能浏览已加载页。
  useEffect(() => {
    if (!detailId || !serverMode || !source.fetchNeighbors) {
      setDetailNeighbors(null);
      return;
    }
    let alive = true;
    const query = listQueryRef.current ?? undefined;
    void source
      .fetchNeighbors(detailId, query)
      .then((neighbors) => {
        if (!alive) return;
        setDetailNeighbors(neighbors ? { id: detailId, ...neighbors } : null);
      })
      .catch(() => {
        if (alive) setDetailNeighbors(null);
      });
    return () => {
      alive = false;
    };
  }, [detailId, serverMode, source]);

  useEffect(() => {
    if (route.view !== 'detail') {
      setRailView(route.view === 'wall' || route.view === 'notfound' ? 'home' : route.view);
    }
  }, [route]);

  useEffect(() => {
    if (route.view === 'wall') listHref.current = wallHref();
    else if (route.view === 'tag') listHref.current = tagHref(route.tag);
    else if (route.view === 'fav') listHref.current = favHref();
    else if (route.view === 'rating') listHref.current = ratingHref(route.rating);
    else if (route.view === 'group') listHref.current = groupHref(route.group);
  }, [route]);

  // 焦点归位：从详情回到列表时，把焦点还给触发那张卡（虚拟化可能晚一两帧挂载）。
  useEffect(() => {
    const cameFromDetail = routeViewRef.current === 'detail';
    routeViewRef.current = route.view;
    if (route.view === 'detail') {
      returnFocusId.current = route.id;
      return;
    }
    const isWallRoute = route.view === 'wall' || WALL_VIEWS.has(route.view);
    if (!cameFromDetail || !isWallRoute) return;
    const id = returnFocusId.current;
    if (!id) return;
    let frame = 0;
    let raf = 0;
    const step = () => {
      const card = Array.from(document.querySelectorAll<HTMLElement>('.tile')).find(
        (node) => node.dataset.id === id,
      );
      if (card) {
        card.focus({ preventScroll: true });
        return;
      }
      frame += 1;
      if (frame <= FOCUS_RETRY_FRAMES) {
        raf = window.requestAnimationFrame(step);
        return;
      }
      document.querySelector<HTMLElement>('.canvas')?.focus({ preventScroll: true });
    };
    raf = window.requestAnimationFrame(step);
    return () => window.cancelAnimationFrame(raf);
  }, [route]);

  useEffect(() => {
    const wasList = previousRoute.current.view !== 'detail';
    const isList = route.view !== 'detail';
    // 从非详情进入详情（深链、前进/后退）恢复默认信息态；详情内换图保留用户选择。
    if (wasList && !isList && route.view === 'detail') {
      setDetailInfoHidden(false);
      setDetailSheetOpen(typeof window === 'undefined' || window.innerWidth > 900);
      setImmersive(false);
    }
    if (wasList && !isList) {
      scrollMemo.current = window.scrollY;
      window.scrollTo(0, 0);
    } else if (!wasList && isList) {
      const top = scrollMemo.current;
      window.requestAnimationFrame(() => window.scrollTo(0, top));
    }
    previousRoute.current = route;
    setSummaryId(null);
  }, [route]);

  const handleFocusItems = useCallback((items: WallItem[]) => setFocusItems(items), []);

  // 首页：视野里权重最高的几张按 OKLCH 平均。其余入口用各自封面（Q7a C）。
  useEffect(() => {
    if (route.view !== 'wall' || spotlightItem || focusItems.length === 0) return;
    let alive = true;
    void (async () => {
      const sampled: { hex: string; weight: number }[] = [];
      for (let index = 0; index < focusItems.length; index += 1) {
        const item = focusItems[index];
        const hex = await accentOf(item.id, tierUrl(wall.paths, 't256', item.id));
        if (hex) sampled.push({ hex, weight: focusItems.length - index });
      }
      if (!alive) return;
      const blended = blendAccents(sampled);
      if (blended) document.documentElement.style.setProperty('--accent', blended);
    })();
    return () => {
      alive = false;
    };
  }, [focusItems, wall.paths, route.view, spotlightItem]);

  /** 标签/收藏/分级/分组页（含总览）的强调色来源：该入口的封面。 */
  const accentCoverId = useMemo(() => {
    switch (route.view) {
      case 'tag':
        return tagEntries.find((entry) => entry.name === route.tag)?.coverId;
      case 'tags':
        // 总览首屏第一张可见卡是「通用」段第一项，用它而不是全库计数第一项。
        return (
          tagEntries.find((entry) => entry.categoryKey === 'general' && entry.coverId)?.coverId ??
          tagEntries.find((entry) => entry.coverId)?.coverId
        );
      case 'fav':
      case 'favs':
        return favEntries[0]?.coverId;
      case 'rating':
        return ratingEntries.find((entry) => entry.key === route.rating)?.coverId;
      case 'ratings':
        return ratingEntries.find((entry) => entry.coverId)?.coverId;
      case 'group':
        return groupEntries.find((entry) => entry.key === route.group)?.coverId;
      case 'groups':
        return groupEntries[0]?.coverId;
      default:
        return null;
    }
  }, [route, tagEntries, favEntries, ratingEntries, groupEntries]);

  useEffect(() => {
    const setAccent = (value: string) => document.documentElement.style.setProperty('--accent', value);
    if (detailItem) {
      let alive = true;
      void accentOf(detailItem.id, tierUrl(wall.paths, 't256', detailItem.id)).then((hex) => {
        if (alive && hex) setAccent(hex);
      });
      return () => {
        alive = false;
      };
    }
    if (spotlightItem) {
      let alive = true;
      void accentOf(spotlightItem.id, tierUrl(wall.paths, 't256', spotlightItem.id)).then((hex) => {
        if (alive) setAccent(hex ?? FALLBACK_ACCENT);
      });
      return () => {
        alive = false;
      };
    }
    if (accentCoverId) {
      let alive = true;
      void accentOf(accentCoverId, tierUrl(wall.paths, 't256', accentCoverId)).then((hex) => {
        if (alive) setAccent(hex ?? FALLBACK_ACCENT);
      });
      return () => {
        alive = false;
      };
    }
    // 首页交给上面的聚合 effect；其余没有封面的页面回中性灰，不能残留上一页的颜色。
    if (route.view !== 'wall') setAccent(FALLBACK_ACCENT);
  }, [detailItem, spotlightItem, accentCoverId, route.view, wall.paths]);

  // 概要层关法：Esc、点卡片以外任何地方。卡片上的右键让行给 WallCard
  // 的开/关判定（再次右键退出，反馈问题 4b），不然这里会抢先关掉再被打开。
  useEffect(() => {
    if (!summaryId) return;
    const close = (event: PointerEvent) => {
      if (!(event.target instanceof Element)) return;
      if (event.target.closest('.tile__info')) return;
      if (event.button === 2 && event.target.closest('.tile')) return;
      setSummaryId(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setSummaryId(null);
    };
    window.addEventListener('pointerdown', close);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', close);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [summaryId]);

  const handleSummary = useCallback((item: WallItem) => {
    setSummaryId(item.id);
  }, []);

  const handleCloseSummary = useCallback(() => setSummaryId(null), []);

  // 双击 / Enter / 触屏单击：图片从卡片位置"长"到全屏。
  const handleOpen = useCallback(
    (item: WallItem, _index: number, origin?: Rect) => {
      setSummaryId(null);
      setDetailInfoHidden(false);
      setDetailSheetOpen(typeof window === 'undefined' || window.innerWidth > 900);
      setImmersive(false);
      returnFocusId.current = item.id;
      const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      if (origin && !reduced) {
        // 详情默认带信息检查器：落点跳过 seam + 300px；窄屏是底部 sheet，图仍全宽。
        const areaX = layout.wide ? layout.seam + INSPECTOR_WIDTH : 0;
        const target = containRect(
          item.w,
          item.h,
          window.innerWidth - areaX,
          window.innerHeight,
          areaX,
          0,
        );
        beginExpand();
        flyImage(tierUrl(wall.paths, 't512', item.id), origin, target);
      }
      navigate(detailHref(item.id));
    },
    [layout, wall.paths],
  );

  const handleDetail = useCallback((id: string) => {
    returnFocusId.current = id;
    setSummaryId(null);
    // 详情内翻页/放映：replace 当前历史条目，一次后退直接回列表。
    replaceNavigate(detailHref(id));
  }, []);

  /** 深链缺失页的「用此 ID 搜索」：把 id 写进 q，回到墙上继续找。 */
  const handleSearchId = useCallback((id: string) => {
    setFilters({ query: id });
    setSpotlightItem(null);
    navigate(wallHref());
    window.scrollTo(0, 0);
  }, []);

  /** 未知地址缺失页的「去搜索」：回首页并打开侧栏搜索面板（输入框自带 autoFocus）。 */
  const handleGoSearch = useCallback(() => {
    setSpotlightItem(null);
    navigate(wallHref());
    window.scrollTo(0, 0);
    // 侧栏常驻；等路由切到首页后再开面板，避免面板开在缺失页上。
    window.requestAnimationFrame(() => {
      document.getElementById('seam-panel-trigger-search')?.click();
    });
  }, []);

  // 自动放映：每张停留 4.2s，到最后一张回到第一张；离开详情自动停。
  const PLAY_INTERVAL = 4200;
  useEffect(() => {
    if (!playing || route.view !== 'detail' || !detailItem || detailBrowseItems.length < 2) return;
    const index = detailBrowseItems.findIndex((entry) => entry.id === detailItem.id);
    if (index < 0) return;
    const timer = window.setTimeout(() => {
      const next = detailBrowseItems[(index + 1) % detailBrowseItems.length];
      if (next) handleDetail(next.id);
    }, PLAY_INTERVAL);
    return () => window.clearTimeout(timer);
  }, [detailBrowseItems, detailItem, handleDetail, playing, route.view]);

  useEffect(() => {
    if (route.view !== 'detail' && playing) setPlaying(false);
  }, [playing, route.view]);

  useEffect(() => {
    if (route.view !== 'detail' && immersive) setImmersive(false);
  }, [immersive, route.view]);

  // 详情没定位到条目（无效深链/加载失败）时没有退出按钮可用，别把导航一起藏掉。
  useEffect(() => {
    if (route.view === 'detail' && !detailItem && immersive) setImmersive(false);
  }, [detailItem, immersive, route.view]);

  // 技术错误只进 console；访客界面保持一句可读提示，避免把数据路径打在 tooltip 里。
  useEffect(() => {
    if (wall.error) console.error('[Kanalib] 图片库加载失败：' + wall.error);
  }, [wall.error]);

  const handleTogglePlay = useCallback(() => {
    if (!detailItem) return;
    setPlaying((value) => !value);
  }, [detailItem]);

  const handleToggleMatte = useCallback(() => setMatte((value) => !value), []);
  const handleToggleImmersive = useCallback(() => setImmersive((value) => !value), []);

  const handleSpotlight = useCallback(
    (
      item: WallItem | null,
      anchor?: { x: number; y: number },
      rect?: Rect,
      index?: number,
    ) => {
      setSpotlightItem(item);
      setSpotlightIndex(index ?? null);
      setSpotlightAnchor(anchor ?? null);
      setSpotlightRect(rect ?? null);
    },
    [],
  );

  const handleCloseInspector = useCallback(() => {
    setDetailInfoHidden(true);
  }, []);

  const handleToggleInfo = useCallback(() => {
    setDetailInfoHidden((value) => !value);
  }, []);

  const handleBack = useCallback(() => {
    navigate(listHref.current);
  }, []);

  const handleHome = useCallback(() => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(wallHref());
    window.scrollTo(0, 0);
  }, []);

  const handleTags = useCallback(() => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(tagsHref());
    window.scrollTo(0, 0);
  }, []);

  const handleFavs = useCallback(() => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(favsHref());
    window.scrollTo(0, 0);
  }, []);

  const handleRatings = useCallback(() => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(ratingsHref());
    window.scrollTo(0, 0);
  }, []);

  const handleGroups = useCallback(() => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(groupsHref());
    window.scrollTo(0, 0);
  }, []);

  const handleOpenTag = useCallback((tag: string) => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(tagHref(tag));
    window.scrollTo(0, 0);
  }, []);

  const handleOpenBucket = useCallback((href: string) => {
    setFilters(EMPTY_FILTERS);
    setSpotlightItem(null);
    navigate(href);
    window.scrollTo(0, 0);
  }, []);

  // 依赖只认 loadMore（useWall 里是稳定的 useCallback）。
  const handleLoadMore = useCallback(() => {
    wall.loadMore();
  }, [wall.loadMore]);

  // 侧栏功能键：墙页给缩放/回到起点，详情页给返回/翻页，两组互斥。
  const canvasOps = useMemo(
    () =>
      route.view === 'detail'
        ? null
        : {
            onZoomIn: () => wallControls.current?.zoomBy(1.25),
            onZoomOut: () => wallControls.current?.zoomBy(1 / 1.25),
            onZoomReset: () => wallControls.current?.zoomReset(),
            onHome: () => {
              setSpotlightItem(null);
              wallControls.current?.goHome();
            },
            homeTitle: infiniteWall ? '回到起点（Home）' : '回到顶部（Home）',
          },
    [infiniteWall, route.view],
  );

  const detailIndex = detailItem ? detailBrowseItems.findIndex((e) => e.id === detailItem.id) : -1;
  // 目标不在当前筛选集合时 index 会等于 total，此时退回本地序列位置。
  const detailPosition =
    detailItem &&
    detailNeighbors?.id === detailItem.id &&
    detailNeighbors.index < detailNeighbors.total
      ? detailNeighbors
      : null;
  const detailOps = useMemo(
    () =>
      detailItem && detailIndex >= 0
        ? {
            index: detailPosition ? detailPosition.index : detailIndex,
            total: detailPosition ? detailPosition.total : detailBrowseItems.length,
            hasPrev: detailIndex > 0,
            hasNext: detailIndex + 1 < detailBrowseItems.length,
            playing,
            matte,
            immersive,
            onTogglePlay: handleTogglePlay,
            onToggleMatte: handleToggleMatte,
            onToggleImmersive: handleToggleImmersive,
            onBack: handleBack,
            onPrev: () => {
              const prev = detailBrowseItems[detailIndex - 1];
              if (prev) handleDetail(prev.id);
            },
            onNext: () => {
              const next = detailBrowseItems[detailIndex + 1];
              if (next) handleDetail(next.id);
            },
          }
        : null,
    [
      detailBrowseItems,
      detailIndex,
      detailItem,
      detailPosition,
      handleBack,
      handleDetail,
      handleToggleMatte,
      handleToggleImmersive,
      handleTogglePlay,
      immersive,
      matte,
      playing,
    ],
  );

  const wallHead = useMemo(() => {
    // 服务端模式下 index.count 就是当前路由/筛选的总数；静态筛选命中数由 search-index 给出。
    const count = serverMode ? total : selectiveCount ?? shown.length;
    switch (route.view) {
      case 'tag':
        return { title: displayTag(route.tag), count };
      case 'fav':
        return { title: '收藏', count };
      case 'rating':
        return { title: ratingLabel(route.rating), count };
      case 'group':
        return { title: displayGroup(route.group), count };
      default:
        // 首页没有固定标题；搜索生效时补一个，让跨入口延续的 query 可见。
        return queryActive ? { title: '搜索结果', count } : null;
    }
  }, [route, shown.length, serverMode, selectiveCount, total, queryActive]);

  const emptyText = queryActive
    ? '没有符合条件的图片'
    : route.view === 'fav'
      ? '还没有收藏的图片'
      : route.view === 'rating'
        ? '这个分级还没有图片'
        : route.view === 'group'
          ? '这个分组还没有图片'
          : route.view === 'tag'
            ? '这个标签还没有图片'
            : undefined;
  const emptyHint = queryActive
    ? '清空搜索或换个关键词。'
    : route.view === 'fav'
      ? '这个收藏夹还没有公开图片。'
      : route.view === 'rating'
        ? '换个分级或回首页看看。'
        : route.view === 'group'
          ? '换个分组或回首页看看。'
          : undefined;

  /** 空态至少给一个可执行动作：清掉搜索，或回到该类内容的总览。 */
  const emptyAction = !filtered ? null : queryActive ? (
    <button type="button" className="ghost" onClick={() => setFilters((prev) => ({ ...prev, query: '' }))}>
      清空搜索
    </button>
  ) : route.view === 'fav' ? (
    <button type="button" className="ghost" onClick={handleHome}>
      回首页
    </button>
  ) : route.view === 'tag' ? (
    <button type="button" className="ghost" onClick={handleTags}>
      回标签总览
    </button>
  ) : route.view === 'rating' ? (
    <button type="button" className="ghost" onClick={handleRatings}>
      回分级总览
    </button>
  ) : route.view === 'group' ? (
    <button type="button" className="ghost" onClick={handleGroups}>
      回分组总览
    </button>
  ) : null;

  // 标签总览的目录与张数来自 index.facets；分级/分组的计数和封面可从 search-index 直接算。
  // 收藏（索引不含 fav）仍等全量分片到位再报数，卡片本身照常渐进渲染。
  const libraryIndexed = Boolean(wall.index);
  const loadingTags =
    !libraryIndexed || (facetTags.length === 0 && !dataComplete && !searchRecords);
  const loadingBuckets = !dataComplete && !overviewFromIndex;

  const inspector = inspectorItem
    ? {
        item: inspectorItem,
        items: detailBrowseItems,
        paths: wall.paths,
        apiMode: wall.capabilities?.source === 'api',
        originalProxy: wall.capabilities?.original_proxy === true,
        sheetOpen: detailSheetOpen,
        onSheetOpenChange: setDetailSheetOpen,
        onClose: handleCloseInspector,
        onBack: handleBack,
        onTagClick: handleOpenTag,
        onSimilar: handleDetail,
      }
    : null;

  return (
    <div
      className={
        'app' +
        (inspectorOpen ? ' has-inspector' : '') +
        (detailId ? ' is-detail' : '') +
        (immersive && detailId ? ' is-immersive' : '') +
        (mono ? ' is-mono' : '')
      }
    >
      <button
        type="button"
        className="skip-link"
        onClick={() => document.getElementById('wall-main')?.focus()}
      >
        跳到图片墙
      </button>
      <Sidebar
        view={railView}
        onHome={handleHome}
        onTags={handleTags}
        onFavs={handleFavs}
        onRatings={handleRatings}
        onGroups={handleGroups}
        filters={filters}
        onFilters={setFilters}
        searchPhase={searchPhase}
        onSearchIntent={requestSearchIndex}
        loaded={wall.items.length}
        total={total}
        shown={serverMode ? total : shown.length}
        filtered={serverMode ? false : filtered}
        sort={sort}
        onSort={setSort}
        focusItem={focusItems[0] ?? null}
        canvas={canvasOps}
        detail={detailOps}
        inspector={inspector}
        detailInfoHidden={detailItem ? detailInfoHidden : undefined}
        onToggleInfo={detailItem ? handleToggleInfo : undefined}
        mono={mono}
        onToggleMono={() => setMono((value) => !value)}
      />

      <main className="stage" id="wall-main" tabIndex={-1}>
        {detailId ? (
          detailItem ? (
            <Detail
              item={detailItem}
              items={detailBrowseItems}
              paths={wall.paths}
              infoOpen={!detailInfoHidden}
              apiMode={wall.capabilities?.source === 'api'}
              originalProxy={wall.capabilities?.original_proxy === true}
              playing={playing}
              matte={matte}
              immersive={immersive && Boolean(detailId)}
              onBack={handleBack}
              onOpenDetail={handleDetail}
              onToggleInfo={handleToggleInfo}
              onTogglePlay={handleTogglePlay}
              onToggleMatte={handleToggleMatte}
              onToggleImmersive={handleToggleImmersive}
            />
          ) : detailMissing ? (
            <div className="stage__missing">
              <p className="stage__hint">找不到这张图片（可能不在已导出的范围里）</p>
              <div className="stage__missing-actions" role="group" aria-label="缺失图片的处理">
                <button type="button" className="ghost" onClick={handleHome}>
                  回首页
                </button>
                <button type="button" className="ghost" onClick={() => handleSearchId(detailId)}>
                  用此 ID 搜索
                </button>
              </div>
            </div>
          ) : (
            <p className="stage__hint">正在定位…</p>
          )
        ) : route.view === 'notfound' ? (
          <section className="stage__missing" aria-labelledby="notfound-title">
            <h1 className="stage__missing-title" id="notfound-title">
              这个地址没有对应的页面
            </h1>
            <p className="stage__missing-sub">链接可能拼错了，或者这个页面已经改名。</p>
            <div className="stage__missing-actions" role="group" aria-label="缺失页面的处理">
              <button type="button" className="ghost" onClick={handleHome}>
                回首页
              </button>
              <button type="button" className="ghost" onClick={handleGoSearch}>
                去搜索
              </button>
            </div>
          </section>
        ) : route.view === 'tags' ? (
          <TagGallery
            entries={tagEntries}
            paths={wall.paths}
            loading={loadingTags}
            onOpenTag={handleOpenTag}
          />
        ) : route.view === 'favs' ? (
          <BucketGallery
            title="收藏"
            subtitle={formatCount(favEntries[0]?.count ?? 0) + ' 张'}
            entries={favEntries[0]?.count ? favEntries : []}
            paths={wall.paths}
            loading={loadingBuckets}
            emptyText="还没有收藏（收藏状态来自工作台）"
            emptyAction={
              <button type="button" className="ghost" onClick={handleHome}>
                回首页
              </button>
            }
            onOpen={handleOpenBucket}
          />
        ) : route.view === 'ratings' ? (
          <BucketGallery
            title="分级"
            subtitle={formatCount(ratingEntries.length) + ' 个分级'}
            entries={ratingEntries}
            paths={wall.paths}
            loading={loadingBuckets}
            emptyText="这份数据没有分级"
            emptyAction={
              <button type="button" className="ghost" onClick={handleHome}>
                回首页
              </button>
            }
            onOpen={handleOpenBucket}
          />
        ) : route.view === 'groups' ? (
          <BucketGallery
            title="分组"
            subtitle={formatCount(groupEntries.length) + ' 个分组'}
            entries={groupEntries}
            paths={wall.paths}
            loading={loadingBuckets}
            emptyText="这份数据没有分组"
            emptyAction={
              <button type="button" className="ghost" onClick={handleHome}>
                回首页
              </button>
            }
            onOpen={handleOpenBucket}
          />
        ) : (
          <>
            {!wallHead ? <h1 className="sr-only">图片墙</h1> : null}
            {wallHead ? (
              <header className="wallhead">
                <h1 className="wallhead__title">{wallHead.title}</h1>
                <span className="wallhead__count">{formatCount(wallHead.count)} 张</span>
                {queryActive ? (
                  <button
                    type="button"
                    className="wallhead__query"
                    title="清除搜索"
                    aria-label={`清除搜索：${filters.query.trim()}`}
                    onClick={() => setFilters((prev) => ({ ...prev, query: '' }))}
                  >
                    <span className="wallhead__query-text">{filters.query.trim()}</span>
                    <span className="wallhead__query-x" aria-hidden="true">
                      ×
                    </span>
                  </button>
                ) : null}
              </header>
            ) : null}

            <WallView
              items={shown}
              paths={wall.paths}
              phase={wall.phase}
              hasMore={wall.hasMore && !selectionComplete}
              resetKey={signature}
              filtered={filtered}
              infinite={infiniteWall}
              ready={serverMode || allLoaded || atEnd}
              selecting={
                selectiveActive
                  ? !selectionComplete
                  : selectiveHold || (needAll && !allLoaded && !atEnd)
              }
              worldSeed={orderSeed}
              stableAppend={route.view === 'wall' && sort === 'random' && !queryActive}
              tagCounts={tagCounts}
              activeTag={route.view === 'tag' ? route.tag : null}
              emptyText={emptyText}
              emptyHint={emptyHint}
              emptyAction={emptyAction}
              spotlightId={spotlightItem?.id ?? null}
              spotlightIndex={spotlightIndex}
              spotlightAnchor={spotlightAnchor}
              spotlightAnchorRect={spotlightRect}
              onSpotlightChange={handleSpotlight}
              onLoadMore={handleLoadMore}
              onOpen={handleOpen}
              onSummary={handleSummary}
              summaryId={summaryId}
              onCloseSummary={handleCloseSummary}
              controlsRef={wallControls}
              onFocusItems={handleFocusItems}
              onRetry={wall.retry}
            />
          </>
        )}

        {wall.error ? (
          <p className="app__error">
            图片库暂时无法加载，请稍后重试。
          </p>
        ) : null}
      </main>
      {gestureDebug ? <GestureDebug /> : null}
    </div>
  );
}
