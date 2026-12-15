use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgConnection, PgExecutor};
use ts_rs::TS;

use crate::{
    color::TagColor,
    error::{ApiError, is_unique_violation},
    ids::new_id,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Role {
    Admin,
    Member,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }
}

impl From<String> for Role {
    fn from(s: String) -> Self {
        if s == "admin" {
            Self::Admin
        } else {
            Self::Member
        }
    }
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct User {
    pub id: String,
    pub name: String,
    pub email: String,
    pub role: Role,
    pub active: bool,
    pub initials: String,
    pub color: TagColor,
}

pub const USER_COLUMNS: &str = "id, name, email, role, active, color";

#[derive(sqlx::FromRow)]
pub struct UserRow {
    id: String,
    name: String,
    email: String,
    #[sqlx(try_from = "String")]
    role: Role,
    active: bool,
    #[sqlx(try_from = "String")]
    color: TagColor,
}

impl From<UserRow> for User {
    fn from(row: UserRow) -> Self {
        Self {
            initials: initials(&row.name),
            id: row.id,
            name: row.name,
            email: row.email,
            role: row.role,
            active: row.active,
            color: row.color,
        }
    }
}

pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

pub fn validate_email(email: &str) -> Result<String, ApiError> {
    let email = email.trim();
    if email.len() < 3 || !email.contains('@') || email.contains(char::is_whitespace) {
        return Err(ApiError::invalid_value(
            "email",
            "Enter a valid email address",
        ));
    }
    Ok(email.to_owned())
}

pub fn validate_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid_value("name", "Enter your name"));
    }
    if name.chars().count() > 100 {
        return Err(ApiError::invalid_value(
            "name",
            "Use at most 100 characters",
        ));
    }
    Ok(name.to_owned())
}

pub fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.chars().count() < 8 {
        return Err(ApiError::invalid_value(
            "password",
            "Use at least 8 characters",
        ));
    }
    Ok(())
}

pub struct NewUser<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub role: Role,
    pub password_hash: Option<&'a str>,
}

/// Inserts a user, drawing a fresh ID if the random one is already taken.
pub async fn insert(conn: &mut PgConnection, new: NewUser<'_>) -> Result<User, ApiError> {
    let color = TagColor::random_for_avatar();
    let sql = format!(
        "INSERT INTO tabula.users (id, name, email, role, color, password_hash)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (id) DO NOTHING
         RETURNING {USER_COLUMNS}"
    );
    loop {
        let row: Option<UserRow> = sqlx::query_as(AssertSqlSafe(sql.as_str()))
            .bind(new_id("usr", 6))
            .bind(new.name)
            .bind(new.email)
            .bind(new.role.as_str())
            .bind(color.as_str())
            .bind(new.password_hash)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|err| {
                if is_unique_violation(&err, "users_email_key") {
                    ApiError::name_taken("That email already has an account").at("email")
                } else {
                    err.into()
                }
            })?;
        if let Some(row) = row {
            return Ok(row.into());
        }
    }
}

pub async fn find_by_id(conn: impl PgExecutor<'_>, id: &str) -> sqlx::Result<Option<User>> {
    let row: Option<UserRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {USER_COLUMNS} FROM tabula.users WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(User::from))
}

/// The user with this email (any case) and their password hash, active or not.
pub async fn find_login(
    conn: impl PgExecutor<'_>,
    email: &str,
) -> sqlx::Result<Option<(User, Option<String>)>> {
    #[derive(sqlx::FromRow)]
    struct LoginRow {
        #[sqlx(flatten)]
        user: UserRow,
        password_hash: Option<String>,
    }
    let row: Option<LoginRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {USER_COLUMNS}, password_hash FROM tabula.users WHERE lower(email) = lower($1)"
    )))
    .bind(email)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|r| (r.user.into(), r.password_hash)))
}

pub async fn list(conn: impl PgExecutor<'_>) -> sqlx::Result<Vec<User>> {
    let rows: Vec<UserRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {USER_COLUMNS} FROM tabula.users ORDER BY created_at, id"
    )))
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(User::from).collect())
}
