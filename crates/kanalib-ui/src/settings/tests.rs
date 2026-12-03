fn test_i18n() -> super::I18n {
    let zh = crate::localization::combined_zh();
    let en = crate::localization::combined_en();
    super::I18n::new("zh-CN")
        .catalog("zh-CN", &zh)
        .catalog("en-US", &en)
}

#[test]
fn tag_threshold_step_rounds_and_clamps() {
    assert_eq!(super::threshold_step(0.17, 0.01), 0.18);
    assert_eq!(super::threshold_step(0.005, -0.01), 0.0);
    assert_eq!(super::threshold_step(0.99, 0.01), 1.0);
    assert_eq!(super::threshold_step(0.0, -0.01), 0.0);
}

#[test]
fn tag_threshold_input_rejects_invalid_values() {
    assert_eq!(
        super::parse_tag_threshold_text(&test_i18n(), "0.5").unwrap(),
        0.5
    );
    assert_eq!(
        super::parse_tag_threshold_text(&test_i18n(), " 1 ").unwrap(),
        1.0
    );
    for bad in ["", "-0.01", "1.01", "nan", "abc"] {
        assert!(
            super::parse_tag_threshold_text(&test_i18n(), bad).is_err(),
            "expected error for {bad:?}"
        );
    }
}

#[test]
fn tag_eta_and_category_labels_are_stable() {
    assert_eq!(super::format_tag_eta(None), "—");
    assert_eq!(super::format_tag_eta(Some(0)), "0 秒");
    assert_eq!(super::format_tag_eta(Some(12)), "12 秒");
    assert_eq!(super::format_tag_eta(Some(65)), "1 分 05 秒");
    assert_eq!(super::format_tag_eta(Some(3_700)), "1 小时 01 分");
    assert_eq!(super::tag_category_label(&test_i18n(), "general"), "通用");
    assert_eq!(super::tag_category_label(&test_i18n(), "rating"), "分级");
    assert_eq!(
        super::tag_category_label(&test_i18n(), "unknown"),
        "未知类别"
    );
}

#[test]
fn scan_filter_summary_reports_config() {
    let filter = kanalib_core::model::ScanFilterConfig {
        exclude_globs: vec!["**/.git/**".into(), "*_cache".into()],
        include_hidden: false,
        min_bytes: Some(1024),
        max_bytes: Some(2 * 1024 * 1024),
    };
    let summary = super::scan_filter_summary(&test_i18n(), &filter);
    assert!(summary.contains("2 条 glob"));
    assert!(summary.contains("排除隐藏"));
    assert!(summary.contains("1.0 KB"));
    assert!(summary.contains("2.0 MB"));
}

#[test]
fn remote_url_validation_requires_http_and_host() {
    assert_eq!(
        super::validate_remote_url(" https://photos.example.com/dav ").unwrap(),
        "https://photos.example.com/dav"
    );
    assert_eq!(
        super::validate_remote_url("HTTP://127.0.0.1:2283").unwrap(),
        "HTTP://127.0.0.1:2283"
    );
    for bad in [
        "",
        "   ",
        "ftp://example.com",
        "https://",
        "https:///dav",
        "http:// example.com",
    ] {
        assert!(
            super::validate_remote_url(bad).is_err(),
            "expected error for {bad:?}"
        );
    }
}

#[test]
fn remote_add_kind_labels_and_source_kind_match() {
    use kanalib_core::sources::SourceKind;
    assert_eq!(super::RemoteAddKind::Immich.kind(), SourceKind::Immich);
    assert_eq!(super::RemoteAddKind::WebDav.kind(), SourceKind::WebDav);
    assert_eq!(super::RemoteAddKind::Immich.label(), "Immich");
    assert_eq!(super::RemoteAddKind::WebDav.label(), "WebDAV");
    assert_eq!(super::RemoteAddKind::from_kind(SourceKind::Local), None);
    assert_eq!(
        super::RemoteAddKind::from_kind(SourceKind::WebDav),
        Some(super::RemoteAddKind::WebDav)
    );
}

#[test]
fn remote_last_sync_text_treats_zero_as_never() {
    use std::time::{SystemTime, UNIX_EPOCH};
    assert_eq!(super::remote_last_sync_text(&test_i18n(), None), "从未");
    assert_eq!(super::remote_last_sync_text(&test_i18n(), Some(0)), "从未");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(
        super::remote_last_sync_text(&test_i18n(), Some(now)),
        "刚刚"
    );
}

#[test]
fn filter_size_input_accepts_empty_or_bytes() {
    assert_eq!(super::parse_optional_bytes("  ", "最小大小").unwrap(), None);
    assert_eq!(
        super::parse_optional_bytes("2048", "最小大小").unwrap(),
        Some(2048)
    );
    assert!(super::parse_optional_bytes("2MB", "最小大小").is_err());
    assert!(super::parse_optional_bytes("-1", "最小大小").is_err());
}

#[test]
fn backup_summary_and_next_due_text_cover_plan_states() {
    let mut plan = kanalib_core::backup::BackupPlan::default();
    let mut status = kanalib_core::backup::BackupStatus::default();
    assert!(super::backup_plan_summary(&test_i18n(), &plan).contains("未启用"));
    assert_eq!(
        super::backup_next_due_text(&test_i18n(), &status),
        "自动备份未启用"
    );

    plan.enabled = true;
    plan.frequency = kanalib_core::backup::BackupFrequency::Weekly;
    plan.keep_files = 5;
    plan.keep_days = Some(14);
    let summary = super::backup_plan_summary(&test_i18n(), &plan);
    assert!(summary.contains("每周"), "{summary}");
    assert!(summary.contains("5"), "{summary}");
    assert!(summary.contains("14"), "{summary}");

    status.plan = plan;
    status.next_due = Some(std::time::SystemTime::now() + std::time::Duration::from_secs(3600));
    assert!(super::backup_next_due_text(&test_i18n(), &status).contains("下次自动备份"));
    status.next_due = Some(std::time::SystemTime::UNIX_EPOCH);
    assert!(super::backup_next_due_text(&test_i18n(), &status).contains("已到期"));
}
