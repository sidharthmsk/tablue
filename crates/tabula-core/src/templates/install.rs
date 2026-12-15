//! Installing a template: its tables, fields, grants and app in one
//! transaction, so a failure leaves nothing behind (#138).

use sqlx::{PgConnection, PgPool};

use crate::{
    api::{
        apps::{self, AppDetail},
        fields::{self, CreateFieldRequest},
        tables,
    },
    apps::{
        Access, GrantLevel, Lang, TableGrant, access,
        store::{self, NewVersion},
    },
    auth::schema_access::Actor,
    color::TagColor,
    ddl,
    error::{ApiError, ApiResult},
    events::{self, ChangeEvent},
    icon::ItemIcon,
    meta::{self, Choice, FieldOptions, FieldType},
    users::User,
};

use super::FieldKind;

pub async fn run(pool: &PgPool, user: &User, project_id: &str, key: &str) -> ApiResult<AppDetail> {
    let template = super::find(key).ok_or_else(|| ApiError::not_found("No such template"))?;
    let mut tx = ddl::begin(pool).await?;

    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tabula.projects WHERE id = $1)")
            .bind(project_id)
            .fetch_one(&mut *tx)
            .await?;
    if !exists {
        return Err(ApiError::not_found("No such project"));
    }

    // Tables first, in declaration order: a link may only point at a table made before it.
    let mut made: Vec<(&'static str, String)> = Vec::with_capacity(template.tables.len());
    for table in template.tables {
        let name = free_name(&mut tx, project_id, table.name).await?;
        let id = ddl::table::create(&mut tx, project_id, &name, &user.id, false).await?;
        tables::set_icon(
            &mut *tx,
            &id,
            Some(&ItemIcon::Glyph {
                bits: table.glyph.to_owned(),
            }),
        )
        .await?;

        let mut reqs = Vec::with_capacity(table.fields.len());
        for field in table.fields {
            let options = match field.kind {
                FieldKind::Checkbox => (FieldType::Checkbox, FieldOptions::default()),
                FieldKind::Date => (FieldType::Date, FieldOptions::default()),
                FieldKind::LongText => (FieldType::LongText, FieldOptions::default()),
                FieldKind::SingleSelect(choices) => {
                    (FieldType::SingleSelect, choices_options(choices))
                }
                FieldKind::MultiSelect(choices) => {
                    (FieldType::MultiSelect, choices_options(choices))
                }
                FieldKind::Link(target) => {
                    let target_id = made
                        .iter()
                        .find(|(name, _)| name == &target)
                        .map(|(_, id)| id.clone())
                        .ok_or_else(|| {
                            ApiError::invalid_request(
                                "A template link names a table declared after it",
                            )
                        })?;
                    (
                        FieldType::Link,
                        FieldOptions {
                            link_table_id: Some(target_id),
                            single: Some(true),
                            ..FieldOptions::default()
                        },
                    )
                }
            };
            reqs.push(CreateFieldRequest {
                name: field.name.to_owned(),
                field_type: options.0,
                options: Some(options.1),
            });
        }
        fields::add_fields(&mut tx, Actor::Session(user), &id, reqs, false).await?;
        events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
        made.push((table.name, id));
    }

    // Grants: every field of every table the template made.
    let mut access = Access::new();
    for (_, id) in &made {
        let schema = meta::table_schema(&mut tx, id).await?;
        access.insert(
            id.clone(),
            TableGrant {
                level: GrantLevel::Write,
                fields: schema.fields.iter().map(|f| f.id.clone()).collect(),
            },
        );
    }
    let resolved = access::resolve(&mut tx, Some(project_id), access).await?;
    let (report, js) = apps::checked(template.source, Lang::Tsx, &resolved)?;

    let app_id = store::create(
        &mut tx,
        Some(project_id),
        template.name,
        template.description,
        &user.id,
    )
    .await?;
    store::set_grants(&mut tx, &app_id, &resolved.access).await?;
    store::set_icon(
        &mut *tx,
        &app_id,
        Some(&ItemIcon::Emoji {
            value: template.emoji.to_owned(),
        }),
    )
    .await?;
    store::insert_version(
        &mut tx,
        &NewVersion {
            app_id: &app_id,
            version: 1,
            source: template.source,
            lang: Lang::Tsx,
            js: &js,
            report: &report,
            created_by: &user.id,
            restored_from: None,
            token_name: None,
        },
    )
    .await?;
    events::notify(&mut *tx, &ChangeEvent::Workspace).await?;
    let detail = apps::detail(&mut tx, &app_id, None).await?;
    tx.commit().await?;
    Ok(detail)
}

/// The first free display name: `Tasks`, then `Tasks 2`, `Tasks 3`…
async fn free_name(conn: &mut PgConnection, project_id: &str, base: &str) -> ApiResult<String> {
    for n in 1.. {
        let candidate = if n == 1 {
            base.to_owned()
        } else {
            format!("{base} {n}")
        };
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tabula.tables
             WHERE project_id = $1 AND lower(name) = lower($2))",
        )
        .bind(project_id)
        .bind(&candidate)
        .fetch_one(&mut *conn)
        .await?;
        if !taken {
            return Ok(candidate);
        }
    }
    unreachable!("a free name always exists")
}

/// A select's options, in the order the template lists them.
fn choices_options(choices: &[(&'static str, TagColor)]) -> FieldOptions {
    FieldOptions {
        choices: Some(
            choices
                .iter()
                .map(|(name, color)| Choice {
                    id: None,
                    name: (*name).to_owned(),
                    color: *color,
                })
                .collect(),
        ),
        ..FieldOptions::default()
    }
}
