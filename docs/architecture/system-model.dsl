# Kanalib 当前架构 — C4 模型（L1 上下文 + L2 容器）
# 取证日期：2026-12-01。证据索引见 system-model.evidence.md。
# 渲染：Structurizr CLI / Qoder 的 Structurizr DSL 预览。
# 注意：本文件只描述静态结构；跨边界放行关系见 system-context.dot。

workspace "Kanalib 当前架构" "本地优先图片库：桌面整理端 + 私网入库流水线 + 只读图片墙" {

    model {

        operator = person "库主人 / 私网设备" "维护图库与部署；桌面端与私网 CLI 经 EasyTier 虚拟 IP 访问写入面"
        visitor = person "公网访客" "匿名浏览已发布的图片墙"

        kanalib = softwareSystem "Kanalib 图片库系统" "本地优先：桌面整理、静态/动态图片墙、私网入库与 GPU 打标" {

            desktop = container "桌面端 kanalib" "GPUI 图片库：扫描、标签、去重、查看、导入实验；Windows 单实例 GUI" "Rust / gpui-pre"
            stdioTagger = container "桌面打标 sidecar" "桌面端子进程；stdio 换行分隔 JSON；打标与损坏图修复" "Python 3 + PyTorch"
            publish = container "kanalib-publish" "把本地库导出成静态图片墙数据目录（含 t1024/t2048 锐利档）" "Rust CLI"
            sync = container "kanalib-sync" "把本地目录经私网 device-token 发布到 kanalib-web" "Rust CLI"
            web = container "kanalib-web 后端" "双 listener：公开只读 8787 + 私网写入 8788；只读自己的 SQLite" "Rust / axum"
            ingest = container "kanalib-ingest" "来源抓取 → 下载 → 打标 → 规则 → 审核 → HMAC 推送" "Rust / axum"
            taggerHttp = container "本机 Tagger HTTP 服务" "给 box 提供 /tag 与 /health 的 GPU 打标端点" "Python 3 + PyTorch"
            wall = container "图片墙前端" "React 19 SPA；构建期选择静态分片或 /api 动态源" "TypeScript / Vite"

            desktopDb = container "桌面图库库" "资产、标签、任务、来源、去重、回收站与撤销日志" "SQLite (WAL)"
            desktopThumb = container "桌面缩略图目录" "512 档主缩略图 + 同名 -t256 网格小档" "文件系统"
            runtimeBundle = container "内置推理运行时" "runtime/python 与 models/pixai-tagger-v1.0（safetensors）" "CPython + 模型文件"
            webDb = container "网页库" "图片墙条目、搜索、设备令牌、上传状态、原图签名" "SQLite"
            webMedia = container "网页缩略图树" "t256 / t512 / t1024 / t2048" "文件系统"
            ingestDb = container "入库库" "来源条目、下载/打标状态、规则快照、推送批次、审核" "SQLite"
            ingestMedia = container "入库媒体目录" "下载原件与打标用缩略图" "文件系统"
            exportDir = container "静态导出目录" "index.json、分片、四档缩略图、search-index.json" "文件系统"
        }

        localFs = softwareSystem "本地图库根目录" "用户可写的照片/插画目录"
        credMgr = softwareSystem "Windows 凭据管理器" "Immich/WebDAV API key 的存放处"
        immich = softwareSystem "Immich" "只读远端图库 REST API"
        webdav = softwareSystem "WebDAV / OpenList" "只读远端目录（PROPFIND/GET）"
        pixiv = softwareSystem "Pixiv" "收藏与公开排行等来源（OAuth）"
        ffmpeg = softwareSystem "ffmpeg / ffprobe" "外部二进制：视频首帧、时长、损坏图修复；缺失时退回 image crate"
        nginx = softwareSystem "Nginx + TLS" "公网 443：托管 dist、反代 /api 与 /media，显式 404 私网路径"
        cdn = softwareSystem "CDN / 静态托管（可选）" "只托管导出目录与 dist"

        operator -> desktop "使用 / 配置"
        operator -> publish "运行导出"
        operator -> sync "运行发布"
        operator -> ingest "经私网管理"

        visitor -> nginx "HTTPS"
        nginx -> wall "静态资源"
        nginx -> web "反代" "HTTP 127.0.0.1:8787"
        wall -> web "动态模式 GET /api、/media" "HTTPS / JSON"
        wall -> cdn "静态模式 fetch index/分片（可选）" "HTTPS"
        cdn -> exportDir "托管"

        desktop -> localFs "扫描、监听、读原图"
        desktop -> immich "只读 REST（封面/缩略图/原图）"
        desktop -> webdav "只读 PROPFIND/GET"
        desktop -> credMgr "读写 API key"
        desktop -> desktopDb "读写"
        desktop -> desktopThumb "写缩略图"
        desktop -> stdioTagger "stdio JSONL 打标/修复"
        stdioTagger -> runtimeBundle "加载模型与 Python 运行时"
        desktop -> ffmpeg "转码/首帧/探测"
        desktop -> ingest "只读管理 API（x-admin-token）" "HTTP 10.126.126.3:8792"

        publish -> desktopDb "只读打开并沿用迁移"
        publish -> localFs "读原图"
        publish -> exportDir "写清单/分片/缩略图"

        sync -> localFs "读待发布目录"
        sync -> web "device token 写接口" "HTTP 私网 8788"

        ingest -> pixiv "抓取收藏/排行" "HTTPS + OAuth"
        ingest -> ingestDb "读写"
        ingest -> ingestMedia "写下载件/缩略图"
        ingest -> taggerHttp "POST /tag" "HTTP 10.126.126.1:8793"
        taggerHttp -> runtimeBundle "加载模型"
        ingest -> web "HMAC 批次/删除/缩略图" "HTTP 私网 8788"

        web -> webDb "读写"
        web -> webMedia "写缩略图/读媒体"
        web -> ingest "原图回源（302 目标）" "HTTP 10.126.126.3:8790"
    }

    views {

        systemContext kanalib "L1-SystemContext" {
            include *
            autolayout lr
        }

        container kanalib "L2-Containers" {
            include *
            autolayout tb
        }
    }
}
