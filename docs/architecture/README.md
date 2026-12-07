# Kanalib 架构模型

当前状态（current-state）架构模型，取证日期 2026-12-01。模型文件只描述**现在的结构**；评审与优化建议单独成文，见 [architecture-review.md](architecture-review.md)。

## 文件

| 文件 | 内容 | 格式 |
|---|---|---|
| [system-model.dsl](system-model.dsl) | C4 模型：L1 系统上下文、L2 容器；人、外部系统、数据存储齐全 | Structurizr DSL |
| [module-map.dot](module-map.dot) | L3 模块关系：crate / module 依赖、跨进程协议 | Graphviz DOT |
| [system-context.dot](system-context.dot) | 边界视图：公网、云主机、EasyTier 私网、本机 GPU 的信任/网络边界 | Graphviz DOT |
| [system-model.evidence.md](system-model.evidence.md) | 节点/边证据、置信度、7 条未确认项 | Markdown |
| [system-model.summary.md](system-model.summary.md) | 一页摘要、阅读顺序、结构事实、下一步 | Markdown |
| [architecture-review.md](architecture-review.md) | 证据支撑的优化建议：9 项发现、反建议、先行测量项 | Markdown |
| [architecture-review-2026-12-06.md](architecture-review-2026-12-06.md) | 增量复审：AR-14..AR-20、修复状态、验证口径 | Markdown |

## 怎么读

1. 先看 `system-model.summary.md` 了解三个数据面。
2. 打开 `system-model.dsl` 的 `L1-SystemContext`，再看 `L2-Containers`。
3. 需要代码级依赖时看 `module-map.dot`；需要网络放行关系时看 `system-context.dot`。
4. 对任何结论查 `system-model.evidence.md` 的 sourceRefs。
5. 需要最新问题清单与修复状态时看 `architecture-review-2026-12-06.md`。

## 渲染

Structurizr DSL（任选其一）：

- Qoder 的 Structurizr DSL 预览（直接打开 `system-model.dsl`）。
- Structurizr CLI：`structurizr-cli export -workspace system-model.dsl -format svg -output build/`。

Graphviz：

```bash
dot -Tsvg module-map.dot -o build/module-map.svg
dot -Tsvg system-context.dot -o build/system-context.svg
```

DOT 默认 `rankdir=TB`，适合 Qoder 的 DOT 预览；图表较宽时优先拆图而不是改横向。

## 口径

- **只收当前状态**：`deploy/*.example` 证明“支持的部署形态”，不证明生产已启用；生产状态需要 systemd / nginx / EasyTier 实机核对。
- **置信度分级**：high / medium / low / unknown，定义见证据文件。
- **不把目录当架构**：`crates/kanalib-ingest` 是独立服务；`sidecar/tagger` 是子进程或远程服务。
- **不把 UI 当后端**：前端的数据源模式只说明可消费的形态，写入与持久化以后端路由为准。

## 边界与下一步

模型文件不做：风险登记、技术债清单、完整运行拓扑、流量时序。评审建议只在 `architecture-review.md` 里，且不替代 backlog 的验收口径；运行拓扑与流量时序分别交给 `deployment-topology-analyzer`、`flow-visualizer`。

## 维护

- 新增/删除容器、端口、数据存储、跨端契约时，同步更新 `system-model.dsl` 与 `module-map.dot`。
- 更新后在 `system-model.evidence.md` 记录新的 sourceRefs 与日期。
- `system-context.dot` 只画跨边界调用；进程内部细节不要搬进来。
