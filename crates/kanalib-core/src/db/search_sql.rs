use anyhow::{Result, bail};
use rusqlite::Connection;
use rusqlite::types::Value;

use super::*;
use crate::model::{
    DateFilter, Filter, NumField, NumOp, NumericFilter, SearchQueryParts, day_number,
};

#[derive(Debug)]
pub(super) struct SearchRow {
    pub(super) path: String,
    pub(super) primary: Option<i64>,
    pub(super) name_key: String,
    pub(super) path_key: String,
    pub(super) id: i64,
}

/// FTS 命中条件的放置方式。分页查询把命中 rowid 作为 `IN (SELECT ...)` 内联，
/// 让 SQLite 复用同一个物化结果；范围探测把 FTS 表放在外层驱动，命中够多时
/// 直接停止，避免把十万条 rowid 整体物化成临时索引。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FtsPlacement {
    Inline,
    External,
}

/// 宽结果集下的排序计划。产品路径固定用覆盖索引，不对外暴露。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SortPlan {
    CoverIndex,
}

#[derive(Debug)]
pub(super) struct SearchSql {
    pub(super) where_sql: String,
    pub(super) where_params: Vec<Value>,
    pub(super) keyset_sql: Option<String>,
    pub(super) keyset_params: Vec<Value>,
    pub(super) order_sql: String,
    pub(super) select_sql: String,
    pub(super) fold: Option<NameFold>,
    pub(super) force_index: Option<&'static str>,
    /// 自由文本走 FTS 时的 MATCH 查询；`FtsPlacement::External` 下由调用方
    /// 用 `assets_fts MATCH ?` 驱动连接。
    pub(super) fts_query: Option<String>,
}

impl SearchSql {
    pub(super) fn page_sql(&self) -> String {
        let from = match self.force_index {
            Some(index) => format!("assets INDEXED BY {index}"),
            None => "assets".to_string(),
        };
        let mut sql = format!(
            "SELECT {} FROM {from} WHERE {}",
            self.select_sql, self.where_sql
        );
        if let Some(keyset) = &self.keyset_sql {
            sql.push_str(" AND ");
            sql.push_str(keyset);
        }
        sql.push_str(" ORDER BY ");
        sql.push_str(&self.order_sql);
        sql.push_str(" LIMIT ?");
        sql
    }
}

#[derive(Debug, Default)]
pub(super) struct SqlArgs {
    pub(super) clauses: Vec<String>,
    pub(super) params: Vec<Value>,
}

impl SqlArgs {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn clause(&mut self, clause: impl Into<String>) {
        self.clauses.push(clause.into());
    }

    pub(super) fn text(&mut self, value: impl Into<String>) {
        self.params.push(Value::Text(value.into()));
    }

    pub(super) fn integer(&mut self, value: i64) {
        self.params.push(Value::Integer(value));
    }

    pub(super) fn real(&mut self, value: f64) {
        self.params.push(Value::Real(value));
    }

    pub(super) fn sql(&self) -> String {
        self.clauses.join(" AND ")
    }
}

pub(super) fn placeholder_list(count: usize) -> String {
    vec!["?"; count].join(", ")
}

/// Windows 上 Rust `Path` 按组件比较，而 SQLite 文本按字节比较；把分隔符
/// 映射成小于所有文件名字符的哨兵字节，使两者在正常路径上顺序一致。
pub(super) fn path_sort_expr() -> String {
    format!(
        "replace(assets.path, char({}), char(1))",
        std::path::MAIN_SEPARATOR as u32
    )
}

pub(super) fn name_sort_expr(fold: NameFold) -> String {
    match fold {
        NameFold::Ascii => "lower(assets.name)".to_string(),
        NameFold::Unicode => "kanalib_lower(assets.name)".to_string(),
    }
}

pub(super) fn sort_primary_expr(sort: SearchSort) -> Option<String> {
    Some(match sort {
        SearchSort::Name => return None,
        SearchSort::Modified => "assets.mtime".to_string(),
        SearchSort::Captured => "COALESCE(assets.captured_at, assets.mtime)".to_string(),
        SearchSort::Size => "assets.bytes".to_string(),
        SearchSort::Resolution => "assets.width * assets.height".to_string(),
        SearchSort::Star => "assets.star".to_string(),
        SearchSort::Favorite => "CASE WHEN assets.favorite <> 0 THEN 1 ELSE 0 END".to_string(),
        SearchSort::Rating => "CASE lower(assets.rating) \
             WHEN 'g' THEN 1 WHEN 's' THEN 2 WHEN 'q' THEN 3 WHEN 'e' THEN 4 ELSE 0 END"
            .to_string(),
    })
}

/// 非名称排序的覆盖索引（只覆盖默认的降序方向）。索引与 ORDER BY 的
/// `primary DESC, lower(name), path, id` 完全一致，命中很多时可以按索引
/// 顺序扫描并在取满一页后停止。
///
/// 只为同库实测有正收益的排序建索引：Modified/Captured/Size/Rating。
/// Star/Favorite 基数低，覆盖索引反而比临时排序慢；Resolution 收益不足
/// 以抵消索引体积。名称折叠为 Unicode 时 ORDER BY 用 `kanalib_lower`，
/// 与索引里的 `lower(name)` 不匹配，只能回退临时排序。
pub(super) fn sort_cover_index(sort: SearchSort) -> Option<&'static str> {
    Some(match sort {
        SearchSort::Modified => "idx_assets_sort_modified_desc",
        SearchSort::Captured => "idx_assets_sort_captured_desc",
        SearchSort::Size => "idx_assets_sort_size_desc",
        SearchSort::Rating => "idx_assets_sort_rating_desc",
        SearchSort::Name | SearchSort::Resolution | SearchSort::Star | SearchSort::Favorite => {
            return None;
        }
    })
}

pub(super) fn register_sql_functions(conn: &Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;
    conn.create_scalar_function(
        "kanalib_lower",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| {
            let value = context.get::<Option<String>>(0)?;
            Ok(value.map(|text| text.to_lowercase()))
        },
    )?;
    Ok(())
}

pub(super) fn empty_search_page(include_total: bool) -> SearchPage {
    SearchPage {
        paths: Vec::new(),
        next: None,
        total: include_total.then_some(0),
    }
}

pub(super) fn fts_match_query(tokens: &[String]) -> String {
    tokens
        .iter()
        .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn simple_ascii_tokens(tokens: &[String]) -> bool {
    !tokens.is_empty()
        && tokens
            .iter()
            .all(|token| token.chars().all(|ch| ch.is_ascii_alphanumeric()))
}

pub(super) fn add_like_clause(args: &mut SqlArgs, tokens: &[String]) {
    for token in tokens {
        args.clause(
            r"(assets.name LIKE ? ESCAPE '\' OR assets.path LIKE ? ESCAPE '\' OR assets.tags_text LIKE ? ESCAPE '\')",
        );
        let needle = format!("%{}%", escape_like(token));
        args.text(needle.clone());
        args.text(needle.clone());
        args.text(needle);
    }
}

pub(super) fn preferred_probe_index(
    filter: &Filter,
    parts: &SearchQueryParts<'_>,
) -> Option<&'static str> {
    if !parts.free.is_empty() {
        return None;
    }
    if matches!(filter, Filter::Favorites) || parts.favorite == Some(true) {
        return Some("idx_assets_favorite");
    }
    if matches!(filter, Filter::Untagged) || parts.tagged == Some(false) {
        return Some("idx_assets_tagged");
    }
    if matches!(filter, Filter::Failed) || parts.failed == Some(true) {
        return Some("idx_assets_error_not_null");
    }
    if matches!(filter, Filter::Damaged) || parts.damaged == Some(true) {
        return Some("idx_assets_damage_not_null");
    }
    if matches!(filter, Filter::Rating(_)) || parts.rating.is_some() {
        return Some("idx_assets_rating_nocase");
    }
    if matches!(filter, Filter::Group(_)) {
        return Some("idx_assets_group_name");
    }
    if parts.star.is_some() || parts.star_min.is_some() || parts.star_max.is_some() {
        return Some("idx_assets_star");
    }
    if parts.exclude_numeric.is_empty() && parts.numeric.len() == 1 {
        return match parts.numeric[0].field {
            NumField::Size => Some("idx_assets_bytes"),
            NumField::Width => Some("idx_assets_width"),
            NumField::Height => Some("idx_assets_height"),
            NumField::Ratio => None,
        };
    }
    if matches!(filter, Filter::Source(_)) {
        return Some("idx_assets_folder_path");
    }
    None
}

pub(super) fn add_filter_clause(filter: &Filter, args: &mut SqlArgs) -> Result<()> {
    match filter {
        Filter::All => {}
        Filter::Untagged => args.clause("assets.tagged = 0"),
        Filter::Failed => args.clause("assets.error IS NOT NULL"),
        Filter::Damaged => args.clause("assets.damage IS NOT NULL"),
        Filter::Favorites => args.clause("assets.favorite <> 0"),
        Filter::Rating(rating) => {
            args.clause("assets.rating = ? COLLATE NOCASE");
            args.text(rating.clone());
        }
        Filter::Group(group) => {
            args.clause("assets.group_name = ?");
            args.text(group.clone());
        }
        Filter::Tag(tag) => add_tag_exists(args, tag, None, true, false),
        Filter::Source(root) => {
            args.clause("assets.folder = ?");
            args.text(root.to_string_lossy().to_string());
        }
    }
    Ok(())
}

pub(super) fn add_tag_exists(
    args: &mut SqlArgs,
    value: &str,
    category: Option<&str>,
    positive: bool,
    case_insensitive: bool,
) {
    let mut clause = String::from(
        "EXISTS (SELECT 1 FROM asset_tags at JOIN tags t ON t.id = at.tag_id
         WHERE at.asset_id = assets.id",
    );
    let mut values = Vec::new();
    if let Some(category) = category {
        clause
            .push_str(" AND instr(kanalib_lower(t.name), ?) > 0 AND t.category = ? COLLATE NOCASE");
        values.push(value.to_lowercase());
        values.push(category.to_string());
    } else if case_insensitive {
        clause.push_str(" AND t.name = ? COLLATE NOCASE");
        values.push(value.to_string());
    } else {
        // 与 `Filter::matches` 的精确比较一致（标签筛选来自标签列表，大小写已规范）。
        clause.push_str(" AND t.name = ?");
        values.push(value.to_string());
    }
    clause.push(')');
    if !positive {
        clause = format!("NOT ({clause})");
    }
    args.clause(clause);
    for value in values {
        args.text(value);
    }
}

pub(super) fn numeric_expr(field: NumField) -> String {
    match field {
        NumField::Size => "CAST(assets.bytes AS REAL)".to_string(),
        NumField::Width => "CAST(assets.width AS REAL)".to_string(),
        NumField::Height => "CAST(assets.height AS REAL)".to_string(),
        NumField::Ratio => "CASE WHEN assets.height > 0
                THEN CAST(assets.width AS REAL) / CAST(assets.height AS REAL)
                ELSE NULL END"
            .to_string(),
    }
}

pub(super) fn comparison_sql(op: NumOp, expr: &str) -> String {
    match op {
        NumOp::Eq => format!("abs(({expr}) - ?) < 2.220446049250313e-16"),
        NumOp::Gt => format!("({expr}) > ?"),
        NumOp::Ge => format!("({expr}) >= ?"),
        NumOp::Lt => format!("({expr}) < ?"),
        NumOp::Le => format!("({expr}) <= ?"),
    }
}

pub(super) fn add_numeric_clause(args: &mut SqlArgs, filter: &NumericFilter, positive: bool) {
    let expr = numeric_expr(filter.field);
    let comparison = comparison_sql(filter.op, &expr);
    if positive {
        args.clause(format!("({comparison})"));
    } else {
        args.clause(format!("NOT COALESCE(({comparison}), 0)"));
    }
    args.real(filter.value);
}

pub(super) fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub(super) fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

pub(super) fn add_date_clause(args: &mut SqlArgs, filter: &DateFilter, positive: bool) {
    let taken = "COALESCE(assets.captured_at, assets.mtime)";
    let day = format!("CAST(({taken}) / 86400 AS INTEGER)");
    let mut values = Vec::new();
    let last_day = days_in_month(filter.year, filter.month);
    let requested_day = filter.day.unwrap_or(1);
    let (op, target_day, invalid_future) = if requested_day > last_day {
        // Rust 端比较的是 (year, month, day) 元组；2 月 31 日这类不存在的
        // 日期在 Eq 下永不命中，其他比较等价于与下月 1 日比较。
        let next = if filter.month == 12 {
            (filter.year.saturating_add(1), 1, 1)
        } else {
            (filter.year, filter.month + 1, 1)
        };
        let next_day = day_number(next.0, next.1, next.2);
        match filter.op {
            NumOp::Eq => (NumOp::Eq, 0, true),
            NumOp::Gt | NumOp::Ge => (NumOp::Ge, next_day, false),
            NumOp::Lt | NumOp::Le => (NumOp::Lt, next_day, false),
        }
    } else if filter.op == NumOp::Eq && filter.day.is_none() {
        let start = day_number(filter.year, filter.month, 1);
        let next = if filter.month == 12 {
            (filter.year.saturating_add(1), 1, 1)
        } else {
            (filter.year, filter.month + 1, 1)
        };
        values.push(start);
        values.push(day_number(next.0, next.1, next.2));
        let clause = format!("({day} >= ? AND {day} < ?)");
        args.clause(if positive {
            clause
        } else {
            format!("NOT ({clause})")
        });
        for value in values {
            args.integer(value);
        }
        return;
    } else {
        (
            filter.op,
            day_number(filter.year, filter.month, requested_day),
            false,
        )
    };
    let clause = if invalid_future {
        "0".to_string()
    } else {
        let op = match op {
            NumOp::Eq => "=",
            NumOp::Gt => ">",
            NumOp::Ge => ">=",
            NumOp::Lt => "<",
            NumOp::Le => "<=",
        };
        values.push(target_day);
        format!("{day} {op} ?")
    };
    args.clause(if positive {
        clause
    } else {
        format!("NOT ({clause})")
    });
    for value in values {
        args.integer(value);
    }
}

pub(super) fn build_keyset_sql(
    cursor: &SearchCursor,
    sort: SearchSort,
    ascending: bool,
    name_expr: &str,
    path_expr: &str,
    primary_expr: Option<&str>,
) -> Result<(Option<String>, Vec<Value>)> {
    if cursor.sort != sort || cursor.ascending != ascending {
        bail!("搜索游标与排序方式不匹配，请从第一页重新开始");
    }
    match (&cursor.key, primary_expr) {
        (CursorKey::Name { name, path, id, .. }, None) => {
            let op = if ascending { ">" } else { "<" };
            let sql = format!("({name_expr}, {path_expr}, assets.id) {op} (?, ?, ?)");
            Ok((
                Some(sql),
                vec![
                    Value::Text(name.clone()),
                    Value::Text(path.clone()),
                    Value::Integer(*id),
                ],
            ))
        }
        (
            CursorKey::Primary {
                primary,
                name,
                path,
                id,
                ..
            },
            Some(primary_expr),
        ) => {
            let op = if ascending { ">" } else { "<" };
            let sql = format!(
                "({primary_expr} {op} ? OR ({primary_expr} = ? AND \
                 ({name_expr}, {path_expr}, assets.id) > (?, ?, ?)))"
            );
            Ok((
                Some(sql),
                vec![
                    Value::Integer(*primary),
                    Value::Integer(*primary),
                    Value::Text(name.clone()),
                    Value::Text(path.clone()),
                    Value::Integer(*id),
                ],
            ))
        }
        _ => bail!("搜索游标类型与排序方式不匹配"),
    }
}

pub(super) fn cursor_for_row(
    row: &SearchRow,
    sort: SearchSort,
    ascending: bool,
    fold: Option<NameFold>,
) -> Result<SearchCursor> {
    let key = match sort {
        SearchSort::Name => {
            let Some(fold) = fold else {
                bail!("缺少名称折叠方式，无法生成游标");
            };
            CursorKey::Name {
                fold,
                name: row.name_key.clone(),
                path: row.path_key.clone(),
                id: row.id,
            }
        }
        _ => {
            let Some(primary) = row.primary else {
                bail!("缺少排序主键，无法生成游标");
            };
            let Some(fold) = fold else {
                bail!("缺少名称折叠方式，无法生成游标");
            };
            CursorKey::Primary {
                fold,
                primary,
                name: row.name_key.clone(),
                path: row.path_key.clone(),
                id: row.id,
            }
        }
    };
    Ok(SearchCursor {
        sort,
        ascending,
        key,
    })
}
