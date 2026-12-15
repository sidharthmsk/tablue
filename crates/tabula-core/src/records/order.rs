//! Where records sit in the table's manual order, `_order`. New and moved
//! records take the midpoint of their neighbors; when the gap gets too
//! small, the table is renumbered 1..n first.

use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    ddl::{TableMeta, exec},
    error::{ApiError, ApiResult},
};

/// Gaps smaller than this renumber the table first.
pub const MIN_GAP: f64 = 1e-9;

/// Where to put records: at the end, or next to another record.
#[derive(Debug)]
pub enum Anchor {
    End,
    Before(String),
    After(String),
}

impl Anchor {
    pub fn parse(before: Option<&str>, after: Option<&str>) -> ApiResult<Anchor> {
        match (before, after) {
            (Some(_), Some(_)) => {
                Err(ApiError::invalid_request("Send before or after, not both").at("before"))
            }
            (Some(id), None) => Ok(Anchor::Before(id.to_owned())),
            (None, Some(id)) => Ok(Anchor::After(id.to_owned())),
            (None, None) => Ok(Anchor::End),
        }
    }

    /// The request key that named the anchor, for error paths.
    pub fn path(&self) -> &'static str {
        match self {
            Anchor::End => "",
            Anchor::Before(_) => "before",
            Anchor::After(_) => "after",
        }
    }

    pub fn id(&self) -> Option<&str> {
        match self {
            Anchor::End => None,
            Anchor::Before(id) | Anchor::After(id) => Some(id),
        }
    }
}

/// `n` increasing positions strictly between `lo` and `hi`, either of which
/// may be open. None when the steps would be under [`MIN_GAP`], or so close
/// that floats can't tell them apart.
pub fn spread(lo: Option<f64>, hi: Option<f64>, n: usize) -> Option<Vec<f64>> {
    let steps = 1..=n;
    let out: Vec<f64> = match (lo, hi) {
        (None, None) => steps.map(|i| i as f64).collect(),
        (Some(lo), None) => steps.map(|i| lo + i as f64).collect(),
        (None, Some(hi)) => steps.map(|i| hi - (n + 1 - i) as f64).collect(),
        (Some(lo), Some(hi)) => {
            let step = (hi - lo) / (n as f64 + 1.0);
            if !(step >= MIN_GAP) {
                return None;
            }
            steps.map(|i| lo + step * i as f64).collect()
        }
    };
    let increasing = out.windows(2).all(|w| w[0] < w[1]);
    let after_lo = out
        .first()
        .is_none_or(|&first| lo.is_none_or(|lo| first > lo));
    let before_hi = out.last().is_none_or(|&last| hi.is_none_or(|hi| last < hi));
    (increasing && after_lo && before_hi).then_some(out)
}

/// Positions for `n` records at `anchor`. `moving` is a record being moved,
/// which doesn't count as its own neighbor.
pub async fn place(
    conn: &mut PgConnection,
    table: &TableMeta,
    anchor: &Anchor,
    n: usize,
    moving: Option<&str>,
) -> ApiResult<Vec<f64>> {
    let (lo, hi) = bounds(conn, table, anchor, moving).await?;
    if let Some(positions) = spread(lo, hi, n) {
        return Ok(positions);
    }
    renumber(conn, table).await?;
    // Neighbors are now whole numbers apart, which fits 1,000 records.
    let (lo, hi) = bounds(conn, table, anchor, moving).await?;
    spread(lo, hi, n).ok_or_else(ApiError::internal)
}

/// The `_order` values on either side of where records go.
async fn bounds(
    conn: &mut PgConnection,
    table: &TableMeta,
    anchor: &Anchor,
    moving: Option<&str>,
) -> ApiResult<(Option<f64>, Option<f64>)> {
    let q = table.qualified();
    let skip = moving.unwrap_or("");
    let (id, after) = match anchor {
        Anchor::End => {
            let max: Option<f64> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT max(_order) FROM {q} WHERE _id <> $1"
            )))
            .bind(skip)
            .fetch_one(&mut *conn)
            .await?;
            return Ok((max, None));
        }
        Anchor::Before(id) => (id, false),
        Anchor::After(id) => (id, true),
    };
    let at: f64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT _order FROM {q} WHERE _id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::not_found("That record no longer exists").at(anchor.path()))?;
    let (cmp, dir) = if after { (">", "ASC") } else { ("<", "DESC") };
    let next: Option<f64> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT _order FROM {q} WHERE (_order, _id) {cmp} ($1, $2) AND _id <> $3
         ORDER BY _order {dir}, _id {dir} LIMIT 1"
    )))
    .bind(at)
    .bind(id)
    .bind(skip)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(if after {
        (Some(at), next)
    } else {
        (next, Some(at))
    })
}

/// Renumbers the table 1..n in its current order, in the caller's
/// transaction. Only rows whose position changes are written, and
/// `_updated_at` stays put: moving isn't editing.
pub async fn renumber(conn: &mut PgConnection, table: &TableMeta) -> sqlx::Result<()> {
    let q = table.qualified();
    sqlx::query("SELECT set_config('tabula.renumbering', 'on', true)")
        .execute(&mut *conn)
        .await?;
    exec(
        conn,
        format!(
            "UPDATE {q} AS t SET _order = r.n
             FROM (SELECT _id, row_number() OVER (ORDER BY _order, _id)::float8 AS n FROM {q}) AS r
             WHERE t._id = r._id AND t._order <> r.n"
        ),
    )
    .await?;
    sqlx::query("SELECT set_config('tabula.renumbering', 'off', true)")
        .execute(&mut *conn)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_table_starts_at_one() {
        assert_eq!(spread(None, None, 3), Some(vec![1.0, 2.0, 3.0]));
    }

    #[test]
    fn the_end_counts_up_from_the_last_record() {
        assert_eq!(spread(Some(5.0), None, 3), Some(vec![6.0, 7.0, 8.0]));
    }

    #[test]
    fn before_the_first_record_counts_down() {
        assert_eq!(spread(None, Some(1.0), 2), Some(vec![-1.0, 0.0]));
    }

    #[test]
    fn records_split_a_gap_evenly() {
        assert_eq!(spread(Some(1.0), Some(2.0), 3), Some(vec![1.25, 1.5, 1.75]));
        assert_eq!(spread(Some(1.0), Some(2.0), 1), Some(vec![1.5]));
    }

    #[test]
    fn crowded_gaps_need_renumbering() {
        assert_eq!(
            spread(Some(1.0), Some(1.0 + 1e-9), 1),
            None,
            "half of 1e-9 is too small"
        );
        assert_eq!(spread(Some(3.0), Some(3.0), 1), None, "equal neighbors");
        assert_eq!(spread(Some(2.0), Some(1.0), 1), None, "out of order");
        assert!(spread(Some(1.0), Some(1.0 + 4e-9), 1).is_some());
    }

    #[test]
    fn floats_that_cant_be_told_apart_need_renumbering() {
        // At 1e15 neighboring floats are 0.125 apart, so 1,000 records
        // between 1e15 and 1e15 + 0.125 would collide.
        assert_eq!(spread(Some(1e15), Some(1e15 + 0.125), 1_000), None);
    }

    #[test]
    fn nothing_to_place() {
        assert_eq!(spread(Some(1.0), Some(2.0), 0), Some(vec![]));
    }

    #[test]
    fn anchors_take_before_or_after() {
        assert!(matches!(Anchor::parse(None, None), Ok(Anchor::End)));
        assert!(
            matches!(Anchor::parse(Some("rec_1"), None), Ok(Anchor::Before(id)) if id == "rec_1")
        );
        assert!(
            matches!(Anchor::parse(None, Some("rec_1")), Ok(Anchor::After(id)) if id == "rec_1")
        );
        let e = Anchor::parse(Some("rec_1"), Some("rec_2")).unwrap_err();
        assert_eq!(
            (e.code, e.path.as_deref()),
            ("invalid_request", Some("before"))
        );
    }
}
