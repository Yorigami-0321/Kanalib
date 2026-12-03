use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Result, bail};
use rusqlite::{Connection, OptionalExtension, params};

use crate::model::{
    TAG_CANDIDATE_MIN_SCORE, TAG_CATEGORIES, TagHit, TagReviewState, TagThresholds, candidate_limit,
};
use crate::path_key;

pub(super) fn manual_tag_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(PathBuf, TagHit)> {
    Ok((
        path_key::decode(&row.get::<_, String>(0)?),
        TagHit {
            tag: row.get(1)?,
            category: row.get(2)?,
            score: row.get::<_, f64>(3)? as f32,
            vocab_index: row.get::<_, Option<i64>>(4)?.map(|value| value as u32),
        },
    ))
}

pub(super) fn threshold_value(value: f32) -> Result<f32> {
    if !value.is_finite() {
        bail!("阈值必须是有限数值");
    }
    Ok(value.clamp(0.0, 1.0))
}

pub(super) fn category_rank(category: &str) -> usize {
    TAG_CATEGORIES
        .iter()
        .position(|known| *known == category)
        .unwrap_or(TAG_CATEGORIES.len())
}

/// 每类按分数取 top-K，并压掉重复标签；未知类别直接丢弃。
pub(super) fn cap_candidates(candidates: &[TagHit]) -> Vec<TagHit> {
    let mut buckets: HashMap<String, Vec<TagHit>> = HashMap::new();
    for candidate in candidates {
        let category = candidate.category.trim().to_ascii_lowercase();
        if candidate.tag.trim().is_empty() || !candidate.score.is_finite() {
            continue;
        }
        if candidate.score < TAG_CANDIDATE_MIN_SCORE || candidate_limit(&category) == 0 {
            continue;
        }
        buckets.entry(category).or_default().push(TagHit {
            tag: candidate.tag.trim().to_string(),
            category: candidate.category.trim().to_ascii_lowercase(),
            score: candidate.score.clamp(0.0, 1.0),
            vocab_index: candidate.vocab_index,
        });
    }
    let mut capped = Vec::new();
    for (category, mut items) in buckets {
        items.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.tag.cmp(&b.tag))
        });
        let mut seen = HashSet::new();
        items.retain(|item| seen.insert(item.tag.to_lowercase()));
        items.truncate(candidate_limit(&category));
        capped.extend(items);
    }
    capped.sort_by(|a, b| {
        category_rank(&a.category)
            .cmp(&category_rank(&b.category))
            .then_with(|| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.tag.cmp(&b.tag))
    });
    capped
}

pub(super) fn candidate_states(
    conn: &Connection,
    asset_id: i64,
) -> Result<HashMap<String, TagReviewState>> {
    let mut statement =
        conn.prepare("SELECT tag, review_state FROM asset_scores WHERE asset_id = ?1")?;
    let rows = statement.query_map([asset_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            TagReviewState::from_db(&row.get::<_, String>(1)?),
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
}

pub(super) fn save_candidates(
    conn: &Connection,
    asset_id: i64,
    candidates: &[TagHit],
    states: &HashMap<String, TagReviewState>,
) -> Result<Vec<TagHit>> {
    let capped = cap_candidates(candidates);
    conn.execute("DELETE FROM asset_scores WHERE asset_id = ?1", [asset_id])?;
    {
        let mut statement = conn.prepare(
            "INSERT INTO asset_scores(
                asset_id, tag, category, score, vocab_index, review_state, reviewed_at
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        )?;
        for candidate in &capped {
            let state = states
                .get(&candidate.tag)
                .copied()
                .unwrap_or(TagReviewState::Pending);
            statement.execute(params![
                asset_id,
                candidate.tag,
                candidate.category,
                candidate.score as f64,
                candidate.vocab_index.map(|value| value as i64),
                state.as_str(),
            ])?;
        }
    }
    Ok(capped)
}

pub(super) fn read_candidates(
    conn: &Connection,
    asset_id: i64,
) -> Result<(Vec<TagHit>, HashMap<String, TagReviewState>)> {
    let mut statement = conn.prepare(
        "SELECT tag, category, score, vocab_index, review_state
         FROM asset_scores WHERE asset_id = ?1
         ORDER BY score DESC, tag",
    )?;
    let rows = statement.query_map([asset_id], |row| {
        Ok((
            TagHit {
                tag: row.get(0)?,
                category: row.get(1)?,
                score: row.get::<_, f64>(2)? as f32,
                vocab_index: row
                    .get::<_, Option<i64>>(3)?
                    .map(|value| value.max(0) as u32),
            },
            TagReviewState::from_db(&row.get::<_, String>(4)?),
        ))
    })?;
    let mut candidates = Vec::new();
    let mut states = HashMap::new();
    for row in rows {
        let (candidate, state) = row?;
        states.insert(candidate.tag.clone(), state);
        candidates.push(candidate);
    }
    Ok((candidates, states))
}

pub(super) fn auto_candidates(
    candidates: &[TagHit],
    states: &HashMap<String, TagReviewState>,
    thresholds: &TagThresholds,
) -> Vec<TagHit> {
    let mut seen = HashSet::new();
    let mut auto = candidates
        .iter()
        .filter(|candidate| {
            let accepted = states
                .get(&candidate.tag)
                .is_some_and(|state| *state == TagReviewState::Accepted);
            accepted || candidate.score >= thresholds.threshold(&candidate.category, &candidate.tag)
        })
        .filter(|candidate| seen.insert(candidate.tag.to_lowercase()))
        .cloned()
        .collect::<Vec<_>>();
    auto.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.tag.cmp(&b.tag))
    });
    auto
}

pub(super) fn choose_copyright(tags: &[&str]) -> Option<String> {
    let mut fallback = None;
    for tag in tags {
        if *tag == "original" {
            continue;
        }
        if fallback.is_none() {
            fallback = Some((*tag).to_string());
        }
        if !tag.ends_with("_(series)") {
            return Some((*tag).to_string());
        }
        let root = tag.split(['_', ':']).next().unwrap_or("");
        for other in tags {
            if other == tag || other.ends_with("_(series)") {
                continue;
            }
            if other.split(['_', ':']).next().unwrap_or("") == root {
                return Some((*other).to_string());
            }
        }
    }
    fallback
}

/// 与 sidecar 的 rating / group 语义对齐；角色换装归并不在 Rust 侧重做。
pub(super) fn derive_rating_group(auto: &[TagHit], thresholds: &TagThresholds) -> (String, String) {
    let mut passing = auto
        .iter()
        .filter(|candidate| {
            candidate.score >= thresholds.threshold(&candidate.category, &candidate.tag)
        })
        .collect::<Vec<_>>();
    passing.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.tag.cmp(&b.tag))
    });
    let rating = passing
        .iter()
        .find(|candidate| candidate.category == "rating")
        .map(|candidate| {
            candidate
                .tag
                .strip_prefix("rating:")
                .unwrap_or(&candidate.tag)
                .to_string()
        })
        .unwrap_or_default();
    let general = passing
        .iter()
        .filter(|candidate| candidate.category == "general")
        .map(|candidate| candidate.tag.as_str())
        .collect::<HashSet<_>>();
    let meta = passing
        .iter()
        .filter(|candidate| candidate.category == "meta")
        .map(|candidate| candidate.tag.as_str())
        .collect::<HashSet<_>>();
    let copyright = passing
        .iter()
        .filter(|candidate| candidate.category == "copyright")
        .map(|candidate| candidate.tag.as_str())
        .collect::<Vec<_>>();
    let group = if general
        .iter()
        .any(|tag| matches!(*tag, "text_focus" | "text-only_page" | "fake_screenshot"))
    {
        "截图/文本".to_string()
    } else if meta
        .iter()
        .any(|tag| matches!(*tag, "photo_(medium)" | "off-topic"))
    {
        "非动漫/实景".to_string()
    } else if let Some(copyright) = choose_copyright(&copyright) {
        format!("作品: {copyright}")
    } else if let Some(character) = passing
        .iter()
        .find(|candidate| candidate.category == "character")
    {
        format!("角色: {}", character.tag)
    } else if !copyright.is_empty() {
        "原创".to_string()
    } else {
        "未分类".to_string()
    };
    (rating, group)
}

pub(super) fn write_auto_tags(
    conn: &Connection,
    asset_id: i64,
    tags: &[TagHit],
    rating: &str,
    group: &str,
    clear_error: bool,
    damage: Option<&str>,
) -> Result<()> {
    conn.execute(
        "DELETE FROM asset_tags WHERE asset_id = ?1 AND origin = 'auto'",
        [asset_id],
    )?;
    for tag in tags {
        let tag_id = upsert_tag(conn, tag)?;
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id, confidence, origin)
             VALUES(?1, ?2, ?3, 'auto')
             ON CONFLICT(asset_id, tag_id, origin) DO UPDATE SET
                confidence = MAX(confidence, excluded.confidence)",
            params![asset_id, tag_id, tag.score as f64],
        )?;
    }
    refresh_auto_tags_json(conn, asset_id)?;
    refresh_tags_text(conn, asset_id)?;
    if clear_error {
        conn.execute(
            "UPDATE assets
             SET group_name = ?1, rating = ?2, tagged = 1, tag_state = 'done',
                 tag_attempts = 0, error = NULL, damage = ?3
             WHERE id = ?4",
            params![group, rating, damage, asset_id],
        )?;
    } else {
        conn.execute(
            "UPDATE assets SET group_name = ?1, rating = ?2 WHERE id = ?3",
            params![group, rating, asset_id],
        )?;
    }
    Ok(())
}

pub(super) fn recompute_asset_tags(
    conn: &Connection,
    asset_id: i64,
    thresholds: &TagThresholds,
) -> Result<bool> {
    let (candidates, states) = read_candidates(conn, asset_id)?;
    if candidates.is_empty() {
        return Ok(false);
    }
    let auto = auto_candidates(&candidates, &states, thresholds);
    let (rating, group) = derive_rating_group(&auto, thresholds);
    write_auto_tags(conn, asset_id, &auto, &rating, &group, false, None)?;
    Ok(true)
}

pub(super) fn refresh_tags_text(conn: &Connection, asset_id: i64) -> Result<()> {
    let mut statement = conn.prepare(
        "SELECT name FROM (
             SELECT DISTINCT t.name
             FROM asset_tags at JOIN tags t ON t.id = at.tag_id
             WHERE at.asset_id = ?1
             UNION
             SELECT DISTINCT alias.name
             FROM asset_tags at
             JOIN tags t ON t.id = at.tag_id
             JOIN tags alias ON alias.alias_of = t.id
             WHERE at.asset_id = ?1
         ) ORDER BY name",
    )?;
    let rows = statement.query_map([asset_id], |row| row.get::<_, String>(0))?;
    let tags_text = rows.collect::<rusqlite::Result<Vec<_>>>()?.join(" ");
    conn.execute(
        "UPDATE assets SET tags_text = ?1 WHERE id = ?2",
        params![tags_text, asset_id],
    )?;
    Ok(())
}

pub(super) fn tag_asset_ids(conn: &Connection, tag_id: i64) -> Result<Vec<i64>> {
    let mut statement = conn
        .prepare("SELECT DISTINCT asset_id FROM asset_tags WHERE tag_id = ?1 ORDER BY asset_id")?;
    let rows = statement.query_map([tag_id], |row| row.get::<_, i64>(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub(super) fn refresh_auto_tags_json(conn: &Connection, asset_id: i64) -> Result<()> {
    let mut statement = conn.prepare(
        "SELECT t.name, t.category, at.confidence, t.vocab_index
         FROM asset_tags at JOIN tags t ON t.id = at.tag_id
         WHERE at.asset_id = ?1 AND at.origin = 'auto'
         ORDER BY at.confidence DESC, t.name",
    )?;
    let rows = statement.query_map([asset_id], |row| {
        Ok(TagHit {
            tag: row.get(0)?,
            category: row.get(1)?,
            score: row.get::<_, f64>(2)? as f32,
            vocab_index: row.get::<_, Option<i64>>(3)?.map(|value| value as u32),
        })
    })?;
    let tags = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    conn.execute(
        "UPDATE assets SET tags_json = ?1 WHERE id = ?2",
        params![serde_json::to_string(&tags)?, asset_id],
    )?;
    Ok(())
}

pub(super) fn upsert_tag(conn: &Connection, tag: &TagHit) -> Result<i64> {
    let existing: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT id, alias_of FROM tags WHERE name = ?1",
            [&tag.tag],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((id, alias_of)) = existing {
        // 旧名/被合并名只作为别名的入口，不再把资产挂到已合并的标签上。
        if let Some(canonical) = alias_of {
            return Ok(canonical);
        }
        conn.execute(
            "UPDATE tags SET category = ?1,
                vocab_index = COALESCE(?2, vocab_index)
             WHERE id = ?3",
            params![tag.category, tag.vocab_index.map(|value| value as i64), id],
        )?;
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO tags(name, category, vocab_index) VALUES(?1, ?2, ?3)",
        params![
            tag.tag,
            tag.category,
            tag.vocab_index.map(|value| value as i64)
        ],
    )?;
    conn.query_row("SELECT id FROM tags WHERE name = ?1", [&tag.tag], |row| {
        row.get(0)
    })
    .map_err(Into::into)
}
