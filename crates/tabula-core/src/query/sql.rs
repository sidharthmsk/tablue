//! SQL assembled at runtime. Names come from metadata through `ddl::ident`;
//! every value goes in as a bound parameter through [`Sql::bind`].

use std::fmt;

use futures_util::stream::BoxStream;

use sqlx::{
    Arguments, AssertSqlSafe, PgExecutor,
    postgres::{PgArguments, PgRow},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Text(String),
    TextArray(Vec<String>),
    Bool(bool),
    Int(i64),
    OptText(Option<String>),
    OptTextArray(Vec<Option<String>>),
    BoolArray(Vec<bool>),
}

#[derive(Debug, Default)]
pub struct Sql {
    pub text: String,
    pub args: Vec<Arg>,
}

impl Sql {
    pub fn push(&mut self, s: &str) {
        self.text.push_str(s);
    }

    /// Adds a parameter and returns its placeholder, such as `$3`.
    pub fn bind(&mut self, arg: Arg) -> String {
        self.args.push(arg);
        format!("${}", self.args.len())
    }

    fn arguments(&self) -> sqlx::Result<PgArguments> {
        let mut out = PgArguments::default();
        for arg in &self.args {
            match arg {
                Arg::Text(v) => out.add(v),
                Arg::TextArray(v) => out.add(v),
                Arg::Bool(v) => out.add(v),
                Arg::Int(v) => out.add(v),
                Arg::OptText(v) => out.add(v),
                Arg::OptTextArray(v) => out.add(v),
                Arg::BoolArray(v) => out.add(v),
            }
            .map_err(sqlx::Error::Encode)?;
        }
        Ok(out)
    }

    pub async fn fetch_all<'e>(&self, conn: impl PgExecutor<'e>) -> sqlx::Result<Vec<PgRow>> {
        sqlx::query_with(AssertSqlSafe(self.text.clone()), self.arguments()?)
            .fetch_all(conn)
            .await
    }

    pub async fn fetch_one<'e>(&self, conn: impl PgExecutor<'e>) -> sqlx::Result<PgRow> {
        sqlx::query_with(AssertSqlSafe(self.text.clone()), self.arguments()?)
            .fetch_one(conn)
            .await
    }

    /// Streams the rows, for results too big to hold at once.
    pub fn fetch<'e, 'c: 'e, E>(&self, conn: E) -> BoxStream<'e, sqlx::Result<PgRow>>
    where
        E: 'e + PgExecutor<'c>,
    {
        match self.arguments() {
            Ok(args) => sqlx::query_with(AssertSqlSafe(self.text.clone()), args).fetch(conn),
            Err(e) => Box::pin(futures_util::stream::once(async move { Err(e) })),
        }
    }

    /// Runs a write and returns the number of rows it touched.
    pub async fn execute<'e>(&self, conn: impl PgExecutor<'e>) -> sqlx::Result<u64> {
        Ok(
            sqlx::query_with(AssertSqlSafe(self.text.clone()), self.arguments()?)
                .execute(conn)
                .await?
                .rows_affected(),
        )
    }
}

/// The SQL, then one `$n = value` line per parameter. Snapshot tests read this.
impl fmt::Display for Sql {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)?;
        for (i, arg) in self.args.iter().enumerate() {
            write!(f, "\n${} = {arg:?}", i + 1)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;

    #[test]
    fn placeholders_count_up() {
        let mut sql = Sql::default();
        let a = sql.bind(Arg::Text("x".into()));
        let b = sql.bind(Arg::Int(5));
        sql.push(&format!("SELECT {a}, {b}"));
        assert_snapshot!(sql.to_string(), @r#"
        SELECT $1, $2
        $1 = Text("x")
        $2 = Int(5)
        "#);
    }
}
