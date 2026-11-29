# Kanalib 审计与修复台账

> 本文合并 2026-11-25 三服务缺陷审查、2026-11-27 修复台账、2026-11-29 文档↔代码核对。日期与结论按时间保留；现行状态仍以代码与 backlog/registry.md 为准。


## 2026-11-25 三服务缺陷审查


对象：网页端、筛选服务（kanalib-ingest）、打标服务（sidecar/tagger）。
方式：只读静态审查，逐条核对当前工作区代码行号；未编译、未运行、未修改任何受跟踪文件。

### 0. 基线与仓库

三个服务已就地建立嵌套 Git 仓库（无 remote、未推送），提交只包含各自目录：

| 服务 | 仓库根 | 首次提交 | 文件数 |
| --- | --- | --- | --- |
| 网页端前端 | `web/` | `7da1479` | 42 |
| 筛选服务 | `crates/kanalib-ingest/` | `2c23080` | 25 |
| 打标服务 | `sidecar/tagger/` | `cda4d15` | 3 |

说明：

- 网页端后端 `crates/kanalib-web/` 与契约 crate `crates/kanalib-wall-model/` 仍留在主仓；在不移动文件的前提下，它们无法与 `web/` 放进同一个嵌套仓库。
- 提交时的主工作区有另一个进程正在开发 AVIF 支持（11 个 `M` 文件，含 `media.rs`、`download.rs`、`push.rs`、`routes/ingest.rs`）。本审查的行号对应提交当时的工作区快照，若该进程继续改动，行号可能漂移。
- 构建产物未入库：`web/` 使用自身 `.gitignore`，另两个仓库通过 `.git/info/exclude` 排除 `target/`、`.kanalib/`、`__pycache__/`、`*.pyc`。

### 1. 严重度统计

| 级别 | 数量 | 含义 |
| --- | --- | --- |
| P0 | 6 | 可直接造成越权、注入、内存/IO 打爆或功能整体失效 |
| P1 | 14 | 明确的功能缺陷、安全弱化或明显的资源风险 |
| P2 | 14 | 边界条件下的正确性/可用性问题 |
| P3 | 7 | 低风险信息泄露、健壮性或体验问题 |

### 2. 网页端（web + kanalib-web 后端）

#### 2.1 后端

| ID | 级别 | 位置 | 缺陷与影响 | 修复方向 |
| --- | --- | --- | --- | --- |
| W-01 | P0 | `crates/kanalib-web/src/db.rs:920`、`src/routes/read.rs:79-88`、`src/query.rs:55` | `SortKind::Random` 直接映射为 `i.id`，`seed` 被解析后丢弃。所有用户看到同一"随机"顺序且刷新不变；与 `docs/web-dynamic-backend.md` 的稳定 seed 承诺冲突。 | 用 `hash(id, seed)` 之类的确定性洗牌生成排序键。 |
| W-02 | P0 | `crates/kanalib-web/src/db.rs:162-175`（调用点 `db.rs:991`、`1041`、`1423`） | `rebuild_search_index` 每次先 `DELETE` 再全表 `INSERT…SELECT`。每个 allow 批次、删除、desktop push 都是 O(N) 写放大并长时间持有写锁，2c2g 上用合法小批次即可拖垮。 | 按受影响 item_id 增量更新 FTS，或改为触发器/定期合并。 |
| W-03 | P1 | `crates/kanalib-web/src/routes/read.rs:111-128` | 游标只校验 `sort`/`ascending`，不绑定 `q`/`tag`/`group`/`rating`/`fav`/`seed`。同一游标换过滤条件复用会静默跳行或重复。 | 把过滤条件哈希写入游标并在解码时校验。 |
| W-04 | P1 | `crates/kanalib-web/src/db.rs:897-907` | `escape_like` 只转义 `\` 和 `%`，但 SQL 使用 `ESCAPE '\'`。搜索 `a_b` 会命中 `axb`。 | 同时转义 `_`。 |
| W-05 | P1 | `crates/kanalib-ingest/src/push.rs:786`、`push.rs:460`、`web/src/source/StaticSource.ts:87-88`、`web/src/lib/assetUrl.ts:40-49`、`crates/kanalib-web/src/routes/read.rs:282-305` | `sharp` 契约三处不一致：ingest 硬编码 `Some(0)` 且只上传 t256/t512；前端只接受 0/1024/2048，`detailSharpSources` 对 0 返回空数组；后端仍宣告四档。详情页永远拿不到 t1024/t2048，放大必糊。 | 统一档位契约，并真正生成、上传大档缩略图。 |
| W-06 | P1 | `crates/kanalib-web/src/routes/mod.rs:68-92`、`src/response.rs:12-18`、`deploy/nginx/kanalib.conf.example` | SPA fallback 与静态响应只有 `no-cache` 和 `nosniff`，没有 CSP、X-Frame-Options、Referrer-Policy、HSTS，nginx 示例也没有。点击劫持与注入的危害被放大。 | 在统一中间件/反代层补齐安全头。 |
| W-07 | P1 | `crates/kanalib-web/src/routes/desktop.rs:308-371` | 私网 `upload` 写入 `<media>/uploads/`，不写库、不被 `/media/{tier}` 服务，形成只增不减的磁盘死区。 | 入库并提供读取路径，或加大小/数量上限与清理。 |
| W-08 | P2 | `crates/kanalib-web/src/routes/original.rs:46-56` | 原图 302 的 `Location` 直接拼 `{box_origin}/original/{id}`，把 `10.126.x.x` 内网地址暴露给任何持设备 token 的客户端。 | 改为反代相对路径，或只回跳转路径不回源站地址。 |
| W-09 | P2 | `crates/kanalib-web/src/media.rs:23`、`99`、`322` | 缩略图返回 `public, max-age=31536000, immutable`，而 ETag 取自 `updated_at`。同 id 换图但 `updated_at` 未变时，客户端会永久使用旧图。 | 用内容哈希做 ETag，或缩短缓存时间。 |
| W-10 | P2 | `crates/kanalib-web/src/db.rs:1227-1237` | `upsert_tag` 在 category 非空时直接覆盖，任意一个批次的标签分类会改写全局 facet 分组。 | 仅首次写入，或引入人工锁定/来源优先级。 |
| W-11 | P3 | `crates/kanalib-web/src/routes/read.rs:245`、`255` | `/api/health` 公开返回版本号，便于指纹识别。 | 移除版本或仅对私网监听返回。 |

#### 2.2 前端

| ID | 级别 | 位置 | 缺陷与影响 | 修复方向 |
| --- | --- | --- | --- | --- |
| W-12 | P1 | `web/src/App.tsx:532-553` | 静态模式为了筛选，对每个非详情路由逐片 `loadMore()` 直到全库加载；`allLoaded` 仅在 `loadedShards === 0` 时重置（`App.tsx:559-561`）。大库首屏即被拖死，内存持续上涨。 | 改成本地索引按需查询，或对筛选态分页 + 虚拟化。 |
| W-13 | P2 | `web/src/App.tsx:336-339` | 深链详情页的浏览序列回退到 `orderedItems`，只含已加载页。深链条目不在首屏时 prev/next 不可用、放映中断。 | 按详情 id 单独请求前后条目。 |
| W-14 | P2 | `web/src/components/WallCard.tsx:148-152` | `handleError` 依赖闭包中的 `tierIndex`，同一图片连续多帧 error 可能一次跳两档，跳过可用降级源。 | 用函数式更新 `setTierIndex(i => i + 1)` 并去重。 |
| W-15 | P3 | `web/src/state/filters.ts:187-191` | 无搜索索引时只匹配文件名；且筛选态关闭虚拟化，每次按键全量重排。 | 保留轻量索引或对输入做防抖，筛选态维持虚拟化。 |

### 3. 筛选服务（kanalib-ingest）

| ID | 级别 | 位置 | 缺陷与影响 | 修复方向 |
| --- | --- | --- | --- | --- |
| I-01 | P0 | `crates/kanalib-ingest/src/admin.rs:63-85`、`src/main.rs:493-533` | 管理面路由没有任何中间件或 token，只按配置绑定（默认 `127.0.0.1:8791`，生产示例 `10.126.126.3:8792`）。EasyTier 内任意节点可审核 allow/reject、创建并应用规则草稿（直接改黑名单并热重载）、recheck、读取原图。 | 加共享 token/HMAC 鉴权 + 来源 IP allowlist，管理面只绑私网。 |
| I-02 | P0 | `crates/kanalib-ingest/src/admin.rs:803`、`839-869` | 管理页用 `innerHTML` 拼 HTML，`esc` 把 `'` 转成 `&#39;`，但属性值经 HTML 解码后仍进入内联 JS 字符串；`author_id`、`tags[0]` 来自远端作品元数据。恶意作者名/标签可在管理员浏览器执行脚本，等同管理员权限。 | 用 DOM API/`textContent` 构建，交互参数放 `data-*`，不拼接内联 `onclick`。 |
| I-03 | P1 | `crates/kanalib-ingest/src/media.rs:184-215`、`crates/kanalib-web/src/routes/original.rs:28-44` | 原图回源只校验 `works.status != 'deleted'` / `item_is_live`，不看 `items.decision`。review/block 条目仍可拉原图。 | 同时要求 `decision = 'allow'`，两服务保持一致。 |
| I-04 | P1 | `crates/kanalib-ingest/src/admin.rs:385` | 管理端原图用 `tokio::fs::read` 整文件读入内存，无 Range、无大小上限。点开大图即抬高峰值内存。 | 流式响应 + 大小上限 + 支持 Range。 |
| I-05 | P1 | `crates/kanalib-ingest/src/pipeline.rs:43`、`src/tagging.rs:80-97`、`src/config.rs:138` | 打标串行遍历全部 pending；每次重试新建 blocking Client；默认超时 1800 秒。单条最坏阻塞整条流水线数小时。 | 并发打标、缩短超时、失败快速降级到 review。 |
| I-06 | P1 | `crates/kanalib-ingest/src/config.rs:128`、`137` | `tagging.concurrency` 有定义、有默认值，但全仓从未使用，与 `deploy/tagger/README.md` 的说明矛盾。 | 真正接入并发执行，或删除该配置并改文档。 |
| I-07 | P1 | `crates/kanalib-ingest/src/ingest.rs:60`、`129`、`src/db.rs:369-382` | 每条发现的作品都调用 `persist_bookmark_image`，该函数无条件写 `favorite=1`。public/feed 来源的条目全部被标成收藏，收藏视图失真。 | 由来源携带 favorited 标志，或拆分 URL 持久化与收藏语义。 |
| I-08 | P2 | `crates/kanalib-ingest/src/download.rs:196-199` | 目标文件已存在时直接 finalize，不比对大小/sha。崩溃后残留的坏文件会被永久接受。 | 命中已有文件也校验大小/哈希，不匹配则重下。 |
| I-09 | P2 | `crates/kanalib-ingest/src/download.rs:235-244`、`268-282` | `expected_bytes` 只在 200 响应校验；206 续传只比较 `Content-Range` 总量，上游返回错误字节数时静默接受。 | 续传完成后再按 `expected_bytes` 做一次总校验。 |
| I-10 | P2 | `crates/kanalib-ingest/src/download.rs:78-110`、`src/main.rs:229`、`272` | 下载队列循环到 pending 为空才返回，决策与推送在其后执行。积压时决策/推送被饿死。 | 每轮设配额（条数/时长），让流水线阶段公平调度。 |
| I-11 | P2 | `crates/kanalib-ingest/src/push.rs:460-520`、`588` | 缩略图逐条逐档串行上传，任一条失败走 `mark_retry` 导致整批复传。 | 限并发上传，失败按条目重试。 |
| I-12 | P2 | `crates/kanalib-ingest/src/admin.rs:176-265`（`:240`、`:244`） | 审核列表每行再查 `item_tag_names` 和 `is_r18g_item`，200 行产生 400+ 次查询并占用阻塞线程池。 | 批量查询或在 SQL 中一次性 join。 |
| I-13 | P2 | `crates/kanalib-ingest/src/config.rs:205-206` | 密钥文件 0600 权限检查只在 `#[cfg(unix)]` 下生效，Windows 不校验。 | 增加 Windows ACL 校验或启动时显式告警。 |
| I-14 | P3 | `crates/kanalib-ingest/src/pipeline.rs:170` | `tag_count` 取 `max(tags.len())`，可能高于实际打标数。 | 以实际来源计数为准。 |

已复核通过：规则层 R-18G 四路硬拦（rating / `x_restrict=2` / tag / restriction_attributes）、黑名单先于标签预算、watch 转 review、异常一律 fail-closed；未发现 fail-open 路径。

### 4. 打标服务（sidecar/tagger）

| ID | 级别 | 位置 | 缺陷与影响 | 修复方向 |
| --- | --- | --- | --- | --- |
| T-01 | P0 | `sidecar/tagger/http_server.py:63-72`、`97-104` | 按 `Content-Length` 直接 `rfile.read()`，没有最大值；服务端是 `ThreadingHTTPServer`。任意对端并发提交大 body 可打爆 Windows 主机内存。 | 设 body 上限，超限直接 413；限制并发连接数。 |
| T-02 | P0 | `sidecar/tagger/http_server.py:50-94`、`deploy/tagger/kanalib-tagger-proxy.py:18-23` | `/tag` 与 `/health` 无鉴权；代理默认监听 `10.126.126.2:8793` 并转发 `10.126.126.1:8793`，也没有 allowlist。网内任意节点可白嫖 GPU、注入标签。 | 共享密钥/签名 + 来源 IP allowlist + 限流。 |
| T-03 | P1 | `sidecar/tagger/http_server.py:23-32`、`63` | multipart 用 `split`/`strip` 手工解析；`boundary=x; charset=` 时会取到脏值。合法客户端也可能 400 或解析出错误图片。 | 使用标准 multipart 解析库。 |
| T-04 | P1 | `sidecar/tagger/http_server.py:92`、`117-123` | 错误响应回显 `类型: 异常信息`，`/health` 泄露模型绝对路径。 | 只回稳定错误码，内部细节写日志。 |
| T-05 | P1 | `sidecar/tagger/server.py:287`、`41` | 批量推理先把所有图片 `load_rgb` 进内存再推理；`MAX_TAG_PIXELS=1e8` 单张 RGB 可达数百 MB。 | 逐张加载/推理，或限制批次总像素与并发。 |
| T-06 | P2 | `sidecar/tagger/server.py:65-81`、`308` | 进程级修改 `ImageFile.LOAD_TRUNCATED_IMAGES`，多线程互相影响；tolerant 路径接受截断图并继续打标。 | 用局部解码参数，避免改全局状态。 |
| T-07 | P2 | `sidecar/tagger/server.py:136` | `trust_remote_code=True`，模型目录被替换即任意代码执行。 | 关闭远程代码，或对模型目录做哈希校验。 |
| T-08 | P2 | `deploy/tagger/kanalib-tagger-proxy.py:46-49` | 建连 10 秒超时后 `settimeout(None)`，无空闲超时；`request_queue_size` 默认 5。慢连接可长期占用线程。 | 设置读写/空闲超时并提高 backlog。 |
| T-09 | P3 | `sidecar/tagger/server.py:118` | 关键一致性用 `assert`，`python -O` 下会被移除。 | 改为显式抛错。 |

### 5. 跨服务

| ID | 级别 | 位置 | 缺陷与影响 | 修复方向 |
| --- | --- | --- | --- | --- |
| X-01 | P1 | ingest → tagger 调用链 | ingest 与 tagger 之间没有共享密钥，打标结果可伪造；良性标签可满足 `min_tags` 把条目推向 allow（`x_restrict==2`/rating 仍硬拦，防线被削弱）。 | 打标请求/响应加签名，服务端校验来源。 |
| X-02 | P3 | `crates/kanalib-ingest/src/push.rs:660`、`crates/kanalib-web/src/routes/ingest.rs:211` | 缩略图上传签名使用空 `batch_id`，300 秒窗口内可重放覆盖同路径文件（同内容幂等，风险低）。 | 签名纳入批次 id 或 nonce 并做去重。 |
| X-03 | P2 | `docs/web-dynamic-backend.md`、`deploy/tagger/README.md` | 三处文档漂移：random seed、`tagging.concurrency`、`sharp` 档位，均为文档承诺、代码未实现。 | 以代码为准修订文档，或补齐实现。 |

### 6. 优先修复顺序

| 顺序 | 编号 | 理由 |
| --- | --- | --- |
| 1 | I-01 | 管理面零鉴权，可直接改黑名单并热重载，影响所有入库内容。 |
| 2 | I-02 | 管理页存储型 XSS，等价于管理员权限。 |
| 3 | T-01 | 无 body 上限 + 多线程，单机内存可被远程打爆。 |
| 4 | T-02 | 打标服务零鉴权，GPU 与标签可被网内任意节点滥用。 |
| 5 | W-02 | 每批次全量重建 FTS，小批次即可打满磁盘 IO 与写锁。 |

### 7. 审查方法与限制

- 逐文件阅读三个服务的核心路径：HTTP 入口、鉴权/签名、DB 写入、下载与推送、打标调用、规则判定、前端数据流。
- 所有行号已在提交时的工作区中复核；`db.rs`、`push.rs`、`download.rs`、`media.rs`、`routes/ingest.rs` 在另一进程的 AVIF 改动后仍有漂移可能。
- 未执行编译、测试或压测；结论为静态分析，P0/P1 的资源类判断基于代码结构（全表扫描、无上限读取、串行阻塞），未做实测数据。
- 未检查运行时配置与部署环境（证书、反代、EasyTier ACL、Windows 服务账户），实际风险以部署形态为准。

### 8. 修复状态（2026-11-25 首轮）

已修复并有构建/测试覆盖：

| 编号 | 处理 |
| --- | --- |
| I-01 | `[admin].token_file` + 可选 `allowed_ips`；非回环绑定无 token 拒绝启动；管理 API 统一鉴权中间件。 |
| I-02 | 管理页改用 DOM API/`textContent` 构建，删除所有内联 `onclick`；token 存 sessionStorage。 |
| I-03 | box 原图回源与网页 `original` 都要求 `decision='allow'`。 |
| I-04 | 管理端原图改为流式响应，支持单区间 Range。 |
| I-05 | 打标客户端改为单实例 async reqwest；4xx 立即失败；决策阶段按 `tagging.concurrency` 并发（每条独立连接）。 |
| I-06 | `tagging.concurrency` 真正接入决策流水线。 |
| I-07 | 新增 `persist_item_image(favorite)`；public/feed 不再写 `favorite=1`。 |
| I-08 | 已存在原图先比对 `bytes`/`sha1`，不匹配删除重下。 |
| I-09 | 206 续传完成后再按来源 `expected_bytes` 复核总量。 |
| I-10 | 新增 `download.batch_items`（默认 60），每轮下载有配额，决策/推送不再被无限积压饿死。 |
| I-11 | 缩略图按条目并发上传（4 路）；批次重试语义保留（上传本身幂等）。 |
| I-12 | 审核列表一次批量取标签并在内存判 R-18G，去掉每行两次查询。 |
| I-13 | Windows 读取密钥时显式告警 ACL 未校验。 |
| I-14 | `tag_count` 按实际来源计数，不再取 max 虚高。 |
| T-01 | `/tag` 声明长度上限（默认 32 MiB）+ 全局并发信号量 + 读超时；超限 413/503。 |
| T-02 | tagger 共享 token（`--token-file`/env），`/tag` 与 `/health` 都校验；代理支持来源 allowlist 与 backlog 调整。 |
| T-03 | multipart 改用 `email.parser` 标准解析，支持带参数 boundary。 |
| T-04 | 错误响应只回稳定 code；`/health` 不再泄露模型路径。 |
| T-05 | 打标按像素预算分批加载/推理（≤4 张且 ≤32 MP），JPEG 先 `draft()` 降采样。 |
| T-06 | 截断图开关用进程级锁串行化，避免多线程互相污染。 |
| T-07 | 增加模型目录 `*.py`/`*.json` guard hash；可用 `KANALIB_TAGGER_MODEL_SHA256` 强制校验。 |
| T-08 | 代理增加客户端读超时、`TCP_NODELAY`、`request_queue_size=64`。 |
| T-09 | `assert` 改为显式 `RuntimeError`。 |
| W-01 | `sort=random` 改为 `kanalib_order_hash(id, seed)`，同 seed 稳定、换 seed 变序。 |
| W-02 | FTS5 改为按受影响 id 增量刷新（rowid 与 items 对齐），不再每批全表重建。 |
| W-03 | 游标写入筛选+seed 指纹，换条件复用直接 400。 |
| W-04 | `escape_like` 同时转义 `_`。 |
| W-05 | 原图 ≥1024/≥2048 时真正生成并上传 t1024/t2048；`sharp` 按实际尺寸声明。 |
| W-06 | web 路由统一安全头（CSP/XFO/Referrer-Policy/HSTS/nosniff），nginx 示例同步。 |
| W-07 | 桌面 upload 增加读取路由（`/api/desktop/uploads/{file}`）与 5000 文件 / 8 GiB 配额清理。 |
| W-09 | 缩略图缓存从一年 immutable 降为 `max-age=3600`。 |
| W-10 | `upsert_tag` 只在原分类为空时写入，后续批次不再覆盖 facet 分组。 |
| W-11 | 公开 `/api/health` 不再返回版本号。 |
| W-14 | 降级改用 `failedSrc` 去重 + 函数式更新，避免一次跳两档。 |
| X-01 | ingest → tagger 请求带共享 token，伪造标签需先拿到密钥。 |
| X-02 | 缩略图上传签名纳入批次 id（`X-Kanalib-Batch-Id` 必填并参与规范串），空批次 id 直接 400。 |
| X-03 | random seed、tagging.concurrency、sharp 档位三处文档已按实现修订。 |

仍未处理（需要契约或产品决策）：

| 编号 | 原因 |
| --- | --- |
| W-08 | 原图 302 的目标地址属于桌面端契约；改成相对路径需要客户端配合，先保持现状。 |
| W-12 | 静态模式筛选仍会逐片加载全库；改成本地索引/分页需要重做 static 数据层。 |
| W-13 | 深链详情的前后条目仍回退到已加载页；需要新增按 id 取相邻条目的接口。 |
| W-15 | 静态模式关闭虚拟化与按键全量重排；与 W-12 同一处数据层改造。 |

验证：`cargo fmt --check`、`cargo test -p kanalib-ingest -p kanalib-web --offline`（ingest 101 项、web 38 项，含 4 项 `#[ignore]`）、
`npm --prefix web run build`、tagger 与代理 `py_compile`、`start-local-tagger.ps1` 解析均通过。
新增覆盖：管理 API 强制 token（`tests/admin_flow.rs`）、random seed 稳定性与游标指纹绑定、缩略图批次 id 必填（`tests/web_flow.rs`）。

## 2026-11-27 修复台账


来源：本文件上一节（2026-11-25 三服务缺陷审查）的复核结果，以及 2026-11-27 对当前工作区的只读深度审阅。

处理顺序：P0/P1 → P2 → P3。状态：`[x]` 已修复并验证，`[~]` 部分修复，`[ ]` 未开始。

### 审计结论修正

审计文档中的以下结论与当前代码不符，修复时以当前代码为准：

- I-03：`crates/kanalib-web/src/routes/original.rs` 只调用 `item_is_live`，没有校验 `decision='allow'`。
- W-09：当前只缩短了缓存时间，ETag 仍基于 `updated_at`，同 id 换图仍可能命中旧缓存。
- W-13：已由 F-26 的 `/api/items/{id}/neighbors` 修复 API 模式；静态模式仍只能沿已加载分片翻页。
- W-14：`WallCard.tsx` 仍使用闭包 `tierIndex`，但已有 `failedSrc` 去重；风险是并发 error 时跳档，不是重复降级。

### P0 / P1

| ID | 状态 | 位置 | 问题 | 修复 | 验证 |
| --- | --- | --- | --- | --- | --- |
| F-01 | [x] | `deploy/keepalive/kanalib-keepalive.sh` | `0` 表示健康，但判断和重启分支把 `peer_ok == 0` 当成故障，逻辑完全取反。 | 改为 `peer_ok != 0 && local_ok == 0` 才累计失败并重启；本地不健康交给 systemd。 | 人工复核分支；本机 bash 为 WSL 占位，未跑 shellcheck |
| F-02 | [x] | `crates/kanalib-ingest/src/admin.rs`、`deploy/monitor/kanalib-health.sh`、`deploy/keepalive/kanalib-keepalive.sh`、`deploy/README.md` | `/admin/api/health` 被全局 token 中间件保护，部署脚本却不带 token；生产非回环绑定时探针恒 401。 | health 移到无鉴权外层路由；metrics 保持鉴权；脚本从 env/文件读取 token 只用于 metrics。 | `admin_flow`（health 免 token + metrics 鉴权） |
| F-03 | [x] | `crates/kanalib-ingest/src/main.rs`、`crates/kanalib-ingest/src/admin.rs` | `axum::serve` 未注入 `ConnectInfo`，配置 `allowed_ips` 后 `peer` 恒为 `None`，所有管理 API 403。 | 使用 `into_make_service_with_connect_info`，并补 allowed/denied 来源测试。 | `admin_flow`：`admin_api_enforces_allowed_ips_when_connect_info_is_present` |
| F-04 | [x] | `crates/kanalib-web/src/query.rs` | `find([':', '：'])` 后固定 `+1`，全角冒号占 3 字节，会切在 UTF-8 字符内部并 panic。 | 改用 `split_once` 按字符切分；补全角冒号搜索测试。 | `kanalib-web`：`full_width_colon_field_alias_does_not_panic` |
| F-05 | [x] | `crates/kanalib-ingest/src/rules.rs`、`deploy/rules.toml.example` | `rules.ai.allow`、`rules.rating.allow/block` 已解析校验，但 `evaluate()` 完全不读取，配置承诺失效。 | 落实 AI 开关、rating block/allow、unknown rating → review；保持 R-18G 硬拦。 | `kanalib-ingest --lib`：`ai_generation_can_be_disabled_by_config`、`unknown_rating_goes_to_review` |
| F-06 | [x] | `crates/kanalib-ingest/src/download.rs` | 缩略图回填每次启动重新解码全部原图；AVIF 编码失败后 `.ready` 永不写入，导致永久重试。 | JPEG 作为必需产物，AVIF 可选降级；先用 DB 尺寸跳过已完整条目，只在缺失时解码。 | `kanalib-ingest` 全量测试 |

### P2

| ID | 状态 | 位置 | 问题 | 修复 | 验证 |
| --- | --- | --- | --- | --- | --- |
| F-07 | [x] | `crates/kanalib-web/src/routes/original.rs`、`db.rs` | 原图代理只校验条目存在，未校验审核状态；review/reject 条目可被网页原图接口读取。 | 新增 `item_is_public`，要求 `decision='allow'` 且作品未删除。 | `web_flow`：review 原图拒绝 |
| F-08 | [x] | `crates/kanalib-web/src/db.rs` | desktop pull 不排除非 allow 条目，会把未审核内容同步给桌面。`deleted=1` 是刻意保留的下架 tombstone，不能一并过滤。 | pull 要求 `decision='allow'`，保留 tombstone，并排除作品整体下架的活动条目。 | `web_flow`：`desktop_pull_excludes_non_allow_but_keeps_tombstones` |
| F-09 | [x] | `crates/kanalib-web/src/routes/desktop.rs` | desktop push 接受任意 rating，标签数量/长度无上限，可写入非法数据或放大请求。 | 校验 rating 为 `G/S/Q/E`，限制标签数量、名称与分类长度。 | `web_flow`：`desktop_push_rejects_invalid_rating_and_oversized_tags` |
| F-10 | [x] | `crates/kanalib-web/src/db.rs` | 批次幂等是事务外预检查，并发重放可能双写。 | 将幂等记录移入事务，使用 `INSERT OR IGNORE` 并据受影响行数判定重复。 | `web_flow`：`ingest_allow_batch_is_idempotent` |
| F-11 | [x] | `crates/kanalib-web/src/db.rs` | 标签 facet 计数按标签行计数，同一 item 多行会造成虚高。 | 改为 `COUNT(DISTINCT it.item_id)`。 | `web_flow`：`tag_facets_count_distinct_items` |
| F-12 | [x] | `crates/kanalib-web/src/db.rs` | 短搜索词 LIKE 分支未把 `_` 归一为空格，与长词 FTS 语义不一致。 | 对 `name`、`group_name` 使用 `replace(..., '_', ' ')`。 | `web_flow` 搜索用例 |
| F-13 | [x] | `crates/kanalib-web/src/media.rs`、`routes/ingest.rs` | ETag 不含文件大小/修改时间，替换缩略图但 `updated_at` 不变时缓存陈旧；上传临时名固定，可并发互踩。 | ETag 加入文件状态；临时文件名加 pid + 原子序号。 | `web_flow`：ETag 换图；`kanalib-web` 全量 |
| F-14 | [x] | `crates/kanalib-web/src/routes/desktop.rs` | 上传 `.part` 文件名固定且配额扫描不排除活跃分片，并发上传会截断或误删。 | `.part` 加唯一后缀；配额计算跳过 `.part`。 | `web_flow`：`desktop_upload_streams_and_enforces_cap` |
| F-15 | [x] | `crates/kanalib-core/src/state.rs` | 清理顺序先删资产再保存忽略规则，规则写入失败会丢记录；缺失判断用 `exists()` 吞掉权限错误。 | 先保存规则再删记录；只把 `NotFound` 视为缺失。 | `kanalib-core` 全量（215 passed） |
| F-16 | [x] | `crates/kanalib-core/src/db.rs` | `move_asset_media` 更新 assets 后未清理旧 `thumb_sources`，留下悬空映射。 | 迁移前读取旧 thumb，成功后删除旧映射。 | `kanalib-core`：`moving_asset_keeps_tags_favorite_and_star` 新增断言 |

### P2 / P3

| ID | 状态 | 位置 | 问题 | 修复 | 验证 |
| --- | --- | --- | --- | --- | --- |
| F-17 | [x] | `kanalib-web/src/db.rs` | 作品列表/详情/作者作品列表未过滤 `w.status='deleted'`。 | 统一加 `w.status <> 'deleted'` 并同步计数。 | `kanalib-web` 全量 |
| F-18 | [x] | `kanalib-web/src/db.rs` | `works.page_count` 只增不减；`cover_item_id` 可能指向已删除条目。 | 页数改为来源批次覆盖；每次 upsert/delete 后按最小页码活动条目重算封面，无条目则置空。 | `web_flow`：`ingest_refreshes_page_count_and_cover_without_stale_pointers` |
| F-19 | [x] | `kanalib-publish/src/publish.rs` | 只清理 `m/*.json`，旧 `t256/t512/t1024/t2048/o` 不回收。 | 按旧账本比对本次实际写出的文件；默认警告，`--prune-stale` 删除，且不动账本外的 ingest AVIF；`--limit` 时跳过。 | `publish_contract`：`prune_stale_reclaims_only_ledger_tracked_media` |
| F-20 | [x] | `kanalib-web/src/routes/desktop.rs`、`media.rs` | `serve_upload` 整文件读入内存且不支持 Range。 | 改为流式 + 单区间 Range/HEAD/416，并做根目录 canonical 校验。 | `web_flow`：上传后 GET/Range/416/HEAD |
| F-21 | [x] | `kanalib-ingest/src/main.rs` | 图片下载 body 无大小上限。 | 256 MiB 上限：先查 Content-Length，流式读取时再累计校验。 | `kanalib-ingest` 全量 |
| F-22 | [x] | `crates/kanalib-ingest/Cargo.toml`、`src/tagging.rs` | 整图读取，重试 clone 大缓冲。 | reqwest 启用 `stream`；multipart 用 `Part::file` 从文件流式转发，重试重新打开文件；空文件先拒绝。 | `kanalib-ingest`：`decision_flow` 7 passed |
| F-23 | [x] | `kanalib-ingest/src/pipeline.rs` | 并发决策每条打开可写 DB、重复迁移。 | 固定 worker 池，每个 worker 复用一条连接并从共享队列取条目。 | `kanalib-ingest` 全量 + clippy |
| F-24 | [x] | `kanalib-ingest/src/push.rs` | 缩略图缺失仍 ack；4xx rejected 后无法自动重入队。 | 缩略图缺失/JPEG 失败返回错误；rejected 记录 1h 冷却，到期后 `enqueue` 自动复活，达到 `max_attempts` 转 failed。 | `push_flow` 16 项（含复活用例） |
| F-25 | [x] | `kanalib-web/src/db.rs`、`main.rs` | FTS 索引为空/行数不一致时启动不重建。 | 启动时比对活动条目数与索引行数，不一致则重建。 | `kanalib-web` 全量 + 启动日志 |
| F-26 | [x] | `web/src/source/StaticSource.ts`、`web/src/App.tsx`、`crates/kanalib-web/src/{db,routes/read,routes/mod}.rs`、`web/src/source/ApiSource.ts` | 深链详情浏览序列回退到已加载 `orderedItems`；`getItem` 线性扫描。 | `getItem` 改为 Map；新增 `GET /api/items/{id}/neighbors`（按当前筛选/排序取前后条目，要求公开），前端详情按邻接序列补前后条。 | `web_flow`：`item_neighbors_follow_sort_and_filter`；`tsc --noEmit` |
| W-12 | [x] | `web/src/source/StaticSource.ts`、`web/src/App.tsx`、`web/src/state/{filters,useWall}.ts`、`web/src/components/Wall.tsx` | 静态模式为筛选逐片加载全库，首屏拖慢、内存持续上涨。 | `search-index` 行序映射回分片号，只拉命中分片；标签/分组/分级总览直接用索引出计数与封面；无界首页墙只循环已加载池；索引缺失/行数错位时回退全量。收藏（索引不含 fav）仍走全量。 | `tsc` + `vite build`；临时断言覆盖分片映射、乱序加载、游标跳过 |
| W-08 | [x] | `crates/kanalib-web/src/routes/{original,mod}.rs`、`crates/kanalib-web/Cargo.toml`、`deploy/nginx/kanalib.conf.example` | 原图 302 直接拼 `{box_origin}`，把 EasyTier 私网地址暴露给任何持设备 token 的客户端。 | 302 改为相对 `/original/{id}`；private listener 新增流式反代（GET/HEAD + 单区间 Range，透传媒体头，不设整体超时）；public listener 与 Nginx 对 `/original/*` 显式 404。 | `web_flow`：`private_listener_proxies_original_bytes_and_range`、`original_proxy_signs_short_lived_box_url` |
| W-15 | [x] | `web/src/state/filters.ts`、`web/src/App.tsx`、`web/src/lib/world.ts`、`web/src/components/Wall.tsx` | 无 `search-index` 时搜索只看文件名；静态有限墙每次按键都对全列表重排 justified 布局。 | 无索引时由已加载条目派生轻量 `SearchRecord`（名称/标签/分组/分级语义与索引一致）；有限墙改为「行几何 + 只物化视口行」并缓存行，平移复用 rect 引用；聚焦重排保持原路径。 | 临时断言：新旧 `layoutWorld` 坐标逐项一致、窗口切片与全量 `visibleSlice` 一致；`tsc --noEmit` + `vite build` |

### 未完成

无。

### 验证基线

2026-11-27 实际通过：

```powershell
& 'C:\Users\Administrator\.cargo\bin\cargo.exe' test -p kanalib-core --offline        # 215 passed
& 'C:\Users\Administrator\.cargo\bin\cargo.exe' test -p kanalib-publish --offline     # 25 + 25 passed
& 'C:\Users\Administrator\.cargo\bin\cargo.exe' test -p kanalib-ingest --offline      # 64+10+7+10+16
& 'C:\Users\Administrator\.cargo\bin\cargo.exe' test -p kanalib-web --offline         # 7 lib + 34 integration, 4 ignored
& 'C:\Users\Administrator\.cargo\bin\cargo.exe' clippy -p kanalib-core -p kanalib-ingest -p kanalib-web -p kanalib-publish --all-targets --offline --message-format=short
& 'D:\Code\Kanalib\web\node_modules\.bin\tsc.cmd' --noEmit --project 'D:\Code\Kanalib\web\tsconfig.json'
npm --prefix web run build
```

## 2026-11-29 文档 ↔ 代码逐项核对


> 范围：`docs/` 下现行文档与 `crates/`、`web/`、`deploy/`、`sidecar/` 的实际实现。
> 口径：**代码是事实来源**；登记表状态只作索引，不以文档自述为准。未重跑全量 `cargo test`；本轮结论来自源码、测试文件、部署配置与既有验证记录。

### 1. 结论

登记表共 **70** 条 F-xxx。按代码事实重新分类后：

| 状态 | 数量 | 说明 |
|---|---:|---|
| 已实现 | 43 | 代码已合入，关键路径有测试或实机证据 |
| 实现中 | 20 | 部分完成；其中 11 条只差人工/真实环境验收，9 条仍有真实功能缺口 |
| 远期 | 5 | F-016、F-026、F-048、F-065、F-066，明确未开工 |
| 待移除 | 2 | F-075、F-076，代码已解绑，只差真实键盘复验 |
| 待确认 | 0 | F-083/F-090 已按部署事实改为“实现中”；F-091 调研已完成并归档 |

**“文档承诺但代码没有实现”的 F 级功能：9 条**（不含 5 条远期）：

| ID | 未实现内容 | 代码/文档证据 |
|---|---|---|
| F-033 | HEIC/HEIF、相机 RAW 解码 | `crates/kanalib-core/src/model.rs:1796-1806` 明确不支持；`UNSUPPORTED_FORMAT_NOTE` 提示需样本 + 许可 |
| F-080 / F-083 | rclone 单向 `--checksum` 同步、`--dry-run` 校验、自动回滚 | `crates/kanalib-publish/README.md:82` 明确未接入；线上用 `tar`+`scp`（`DEVELOPMENT-SPEC.md` §15.3） |
| F-081 | Web 体验 3 子项均未实现：首次提示持久化、切总览清空 query 的轻提示、热门标签建议 | [web-dynamic-backend.md](backlog/web-dynamic-backend.md) 附录 §P2 未纳入；`Wall.tsx` 提示无 `localStorage`，`Sidebar.tsx` 无热门标签 |
| F-080（子项） | 发布器线程池 | `crates/kanalib-publish/src/publish.rs` 单线程；[photo-wall-status.md](backlog/photo-wall-status.md) §5 仍列为下一批 |
| F-084 | ugoira 元数据/下载 | `crates/kanalib-ingest/src/source/pixiv.rs:232`、`source/public.rs:395` 明确 “ugoira download is not implemented”；capability `ugoira=false` |
| F-084（子项） | keyring `credential_ref` | `crates/kanalib-ingest/src/main.rs:420-422` 启动时显式报错；`config.rs:69` 注明当前只支持文件 |
| F-086 | ugoira 动图 GIF | `source/mod.rs:93-102` 能力位为 false；registry 与 handoff 均记“未实现” |
| F-088（P5） | 桌面 pull / 回传客户端、完整双向桥接 | 服务端 `crates/kanalib-web/src/routes/mod.rs:86-90` 已有 `/api/desktop/*`；`crates/kanalib-sync/src/main.rs` 只做 `items` + `upload` 单向发布，无 pull/push 参数 |
| F-089（子项） | 规则草稿类型扩展 | registry/handoff 剩余项；管理页目前只覆盖已实现的 proposal 类型 |
| F-090（子项） | EasyTier 魔法 DNS、桌面 P2P 直连 box | `DEVELOPMENT-SPEC.md` §15.2 实测 `*.et.net` 仍解析到公网 IP；PC↔box 为 `relay(2)` |

F-081 范围内的 **3 个 Web 体验子项**均未实现（作为该条的子项，不额外增加 F 级条目数）：

- 首次提示的 `localStorage` 持久化：`web/src/components/Wall.tsx:1609-1615` 每次加载都显示，3.3s 后淡出。
- 切换总览清空 query 时的轻提示：`web/src/App.tsx` 仍在进入总览时清空，无提示。
- 热门标签建议：`web/src/components/Sidebar.tsx` 只有最近搜索，未接 facets 计数。

依据：[web-dynamic-backend.md](backlog/web-dynamic-backend.md) 附录 §P2“未纳入本轮”。

### 2. 实现中的 20 条如何拆分

#### 2.1 只差人工 / 真实环境验收（11 条）

| ID | 代码事实 | 剩余验收 |
|---|---|---|
| F-030 | 本地监听/离线/重连/重命名/跨源移动已合入 | 真实 OneDrive 云端占位、SMB 断线重放 |
| F-036 | `app.rs:2448` `on_drop::<ExternalPaths>`、`:5317` `handle_external_drop` | 真实资源管理器拖放（含 Unicode/长路径） |
| F-069 | vendor `viewer.rs:420-421` 已实现 `0` 适应 / `1` 100%，`:385-386` 双击切换 | 真实键盘 69-1 |
| F-070 | 四种上下文侧栏、单搜索、锚点、3 万标签均已验 | F-020 改名对话框真实键入提交 |
| F-071 | 主题/设置/标题栏按钮收敛已验 | 标题栏拖拽区 71-1 |
| F-072 | 清除/历史/Esc、焦点切换已验 | `Ctrl+F` 真实键盘 72-1 |
| F-073 | token/组件状态/确认层/i18n/D1/D5 已落地 | 剩余展示面按 2026-11-08 冻结（tooltip/loading、渲染后 WCAG、100k 滚动内存） |
| F-074 | 默认原图/快速预览/色彩管理三态已落地 | 真实广色域样本、连续切图内存 |
| F-082 | 详情标签/相似/元数据/回退链/触摸已落地 | 真实设备触控手感 |
| F-085 | 收藏分页、作者/标签/分级、404/429 退避已接线 | 真实令牌冒烟 |
| F-087 | 208px/60px、`[`/`]`、底部条已落地；390/1440 探针通过 | 真实设备手感 |

#### 2.2 仍有真实功能缺口（9 条）

F-033、F-080、F-081、F-083、F-084、F-086、F-088、F-089、F-090；缺口见 §1 表。

#### 2.3 待移除（2 条）

F-075、F-076：`crates/kanalib-ui/src/lib.rs:54-70` 的 `disable_tab_focus_traversal` 已在 Ely init 后用 `Unbind` 覆盖 `tab`/`shift-tab`，键位单测通过；只剩真实键盘确认焦点不移动。

### 3. 远期未开工（5 条）

| ID | 功能 | 现状 |
|---|---|---|
| F-016 | CLIP 语义搜索 | 未引入模型/向量存储；web 仍只按文件名/标签/分组/分级搜索 |
| F-026 | XMP/标签写回 | 未实现；当前只读原图与 sidecar 自动标签 |
| F-048 | 相似扫描分桶/大规模优化 | 10 万约 2.7–3.0s；更大库未做分桶 |
| F-065 | MSI/签名/自动更新 | 便携包已有；安装包、签名、升级通道未做 |
| F-066 | 视频/小说扩展 | 仅有视频首帧/系统播放；无内置播放器/转码，EPUB/PDF 未做 |

### 4. 文档漂移与清理

#### 4.1 已修正的过期表述

| 文档 | 原表述 | 现表述/依据 |
|---|---|---|
| `backlog/registry.md` | F-069 “剩 0/1 按键” | 代码与单测已实现，只剩真实键盘复验 |
| `backlog/registry.md` | F-070 “剩 1440/1920” | 1440/1920 已于 2026-11-07 验收；只剩 F-020 提交链路 |
| `backlog/registry.md` | F-080 “rclone 单向推送” | rclone 归 F-083，F-080 只负责导出；原子发布已实现 |
| `backlog/registry.md` | F-083/F-090 “待确认” | 已部署，改为“实现中” |
| `backlog/registry.md` | F-091 “待确认” | 调研完成并采纳，归档为“已实现” |
| `backlog/registry.md` | F-088 的 `batch` / `delete` 路由未转义竖线 | 改为分开书写，避免表格列错位 |
| `backlog/pending/overview.md` | F-069/070/071/072/080/081/083/088/089/090 旧状态 | 同步为代码事实；移除已归档的 F-091 |
| `backlog/pending/ops.md` | “F-067 … 实现中” | 改为“已实现” |
| `backlog/constraints.md` | “自动定时/恢复仍未做” | 改为“已实现；未做 VACUUM/大库进度/云备份” |
| `backlog/cloud-photo-wall.md` | §9 停在 2026-11-09，“原子发布未做” | 更新到 2026-11-29；原子发布已完成，rclone/线程池/桌面桥接仍未做 |
| `backlog/web-dynamic-backend.md` | W4 “桌面桥接未做”、W5 “定时器未安装” | 服务端 `/api/desktop/*` 与 timers 已上线；客户端仅单向发布 |
| `backlog/execution-workstreams.md` | P5 “未开始”、I3 “尚未接进主循环” | 服务端已上线、I3 已实机推送；客户端 pull/回传未做 |
| `backlog/easytier-connectivity.md` | “设计稿，未安装、未实测” | 已部署并承载业务；DNS/P2P 缺口保留在 §14 |
| `backlog/pixiv-integration.md` | “只做调研与计划，不改代码” | 计划已进入实现；P5 客户端与 ugoira 未做 |
| `backlog/private-networking-options.md` | “调研稿，未实现、未实测” | 调研已采纳；EasyTier 已部署，其余候选未实测 |
| `backlog/research.md` | “未实现” | `axum`/`tower-http`/`rusqlite`/`hmac` 已落库 |
| `backlog/photo-wall-v3.md` | “F-087 待实现” | F-087 已落地 |
| `DEVELOPMENT-SPEC.md` | §15.1 称 8793 已下线，但同节与打标部署文档仍使用 8793；文件内有两个 `### 15.5` | 改为“旧云端 GPU 主机下线、现行本机 GPU 链路使用 8793”；备份/健康节改为 §15.7 |

#### 4.2 归档与删除

- `docs/pending-issues.local.md`（未入库）3 项均于 2026-10-26 修复；文件已删除，git 历史可查。
- 删除根目录被忽略的 `probe-run.log`、`ssh-out.log`（均 0B）与 `ssh-debug.log`（一次失败的公钥认证日志）。
- 文档入口统一到 `docs/README.md`；旧 `FEATURE-BACKLOG.md`、`backlog/README.md` 与 `archive/README.md` 已删除。

#### 4.3 脚本修正

`scripts/check_backlog_docs.sh`：

- 去掉硬编码 `/d/Code/Kanalib`，按脚本位置定位仓库。
- 状态统计剥离中文/英文括号说明，不再把注释当成独立状态。
- 反向一致性检查改用规范化状态。
- 新增“overview 仍列出已实现 ID”检查；pending 详情覆盖范围补入 EasyTier/Pixiv/ingest 文档。

#### 4.4 2026-11-29 文档结构整理

- 删除整个 `docs/archive/`（含 README 与 `2026-11/`）：第一至七轮任务包、`parallel-plan.md`、图片墙早期状态/反馈/审计/工作汇报、I2 未提交评审、`pending-issues-2026-10-26.md`。这些内容已被 `implemented.md`、`photo-wall-status.md` 与代码取代；需要追溯时查 git 历史。
- 三份审计/修复文档合并为 [AUDIT.md](AUDIT.md)：2026-11-25 三服务审查、2026-11-27 修复台账、2026-11-29 文档↔代码核对。
- 两个重复索引合并为 [README.md](README.md)：删除 `FEATURE-BACKLOG.md` 与 `backlog/README.md`。
- 研究资料合并为 [backlog/research.md](backlog/research.md)：原 `component-research.md`、`references.md`、`p2-reuse-research.md`。
- Web 体验记录并入 [backlog/web-dynamic-backend.md](backlog/web-dynamic-backend.md) 附录；F-087 导航规格并入 [backlog/photo-wall-v3.md](backlog/photo-wall-v3.md) 附录；桌面图片墙路线并入 [backlog/ui-refactor.md](backlog/ui-refactor.md) 附录。
- 候选/远期项并入 [backlog/pending/overview.md](backlog/pending/overview.md)；删除已无未完成项的 `pending/tags.md` 与 `pending/dedup.md`。
- Markdown 文档从 55 份减到 29 份；所有现行入口只保留 `docs/README.md`。

### 5. 剩余说明

- `docs/backlog/ingest-service.md` 同属另一批次未提交改动；本轮只同步了导航链接，未改写正文。
- `docs/PLAN.md` 是带日期的总体方案与历史进度记录，未按现状重写；现行状态以 registry/overview 与代码为准。
- 本轮未运行 `cargo test`、`npm build` 或线上探针；性能/契约测试数字沿用既有记录，未重新认证。

### 6. 验证

```text
bash scripts/check_backlog_docs.sh
rows=70 unique=70
43 已实现 / 20 实现中 / 5 远期 / 2 待移除
registry 已实现 但 implemented 缺行：无
implemented 有行 但 registry 非已实现：无
overview 未列出的未完成 ID：无
overview 仍列出的已实现 ID：无
```

文档内相对链接检查：0 失效。
Markdown 表格列数检查：通过。
